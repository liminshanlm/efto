//! 插件来源、签名索引与更新切换（spec 2026-12-26-plugin-distribution）。
//!
//! 目标：**可选**目录源 + **手动**检查更新。不建公开市场、不做后台自动安装。
//!
//! 行为约定（与 spec 一致）：
//! 1. **默认关闭远程访问** —— 没配置源就一个请求都不发；用户显式配置 HTTPS 源并点「检查」时，
//!    才展示 ID / 版本 / 来源 / 变更 / 权限差异。本地导入也记录内容摘要与来源类型。
//! 2. 源提供带**签名**的索引：用**预置的信任公钥**验证（Ed25519）。包摘要与版本用成熟库核验
//!    （sha256 已在用），复用安全解包（`import.rs` 的 zip 路径越界检查），在**暂存区**检查
//!    清单与兼容性，**用户确认后**才切换，并保留上一版本。
//!
//! 边界（任一不满足就**不替换**）：
//! - 签名失败 / 索引格式错 → 拒绝
//! - 版本降级 → 拒绝
//! - 路径逃逸 → 拒绝（复用 import 的解包检查）
//! - 来源切换未确认 → 拒绝
//! - 新增权限未批准 → 拒绝
//! 失败时恢复旧包，且**不覆盖用户数据**（插件数据另存 `plugin-data/`）。

use serde::{Deserialize, Serialize};

/// 插件安装来源类型。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InstallSource {
    /// 本地目录 / 本地 zip
    Local {
        /// 原始路径（仅展示用）
        path: String,
    },
    /// 远程源
    Remote {
        /// 源 URL
        url: String,
    },
}

impl InstallSource {
    /// 给设置页显示的来源标签。
    pub fn label(&self) -> &'static str {
        match self {
            InstallSource::Local { .. } => "本地",
            InstallSource::Remote { .. } => "远程源",
        }
    }
}

/// 已安装记录（落盘 `~/.efto/plugin-installs.json`）。
///
/// 记录来源类型、内容摘要、版本与上一版本号 —— 离线也能查看"它来自哪里"。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallRecord {
    pub plugin: String,
    pub version: String,
    /// 内容摘要（sha256 十六进制，和权限授权用的同一个）
    pub digest: String,
    pub source: InstallSource,
    /// 上一版本号（切换前的那一份，用于回滚与展示）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_version: Option<String>,
    /// 安装 / 更新时刻（Unix 秒）
    #[serde(default)]
    pub installed_at: u64,
}

/// 安装记录表。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallLedger {
    #[serde(default)]
    pub records: Vec<InstallRecord>,
}

impl InstallLedger {
    pub fn find(&self, plugin: &str) -> Option<&InstallRecord> {
        self.records.iter().find(|r| r.plugin == plugin)
    }

    pub fn upsert(&mut self, rec: InstallRecord) {
        self.records.retain(|r| r.plugin != rec.plugin);
        self.records.push(rec);
        self.records.sort_by(|a, b| a.plugin.cmp(&b.plugin));
    }

    pub fn remove(&mut self, plugin: &str) -> bool {
        let before = self.records.len();
        self.records.retain(|r| r.plugin != plugin);
        self.records.len() != before
    }
}

/// 远端源配置（默认**没有**：必须用户显式配置才启用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteSource {
    /// 索引地址（必须 https）
    pub url: String,
    /// 信任的 Ed25519 公钥（base64 或 hex；由维护者离线管理）
    pub public_key: String,
    /// 是否启用（默认 false：用户显式打开才会检查）
    #[serde(default)]
    pub enabled: bool,
}

/// 源配置：默认空 = 不发任何请求。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceConfig {
    #[serde(default)]
    pub sources: Vec<RemoteSource>,
}

impl SourceConfig {
    /// 是否有启用的远端源。**默认没有 → 零目录请求**（验收 1）。
    pub fn has_enabled(&self) -> bool {
        self.sources.iter().any(|s| s.enabled)
    }

    pub fn enabled_sources(&self) -> Vec<&RemoteSource> {
        self.sources.iter().filter(|s| s.enabled).collect()
    }
}

/// 索引里的一条（源方声明）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexEntry {
    pub id: String,
    pub version: String,
    /// 包（zip）的 sha256（小写十六进制）
    pub sha256: String,
    /// 包的下载地址（必须 https）
    pub url: String,
    #[serde(default)]
    pub description: String,
    /// 该版本声明的权限（用于「权限差异」展示）
    #[serde(default)]
    pub permissions: Vec<String>,
}

/// 索引文件（明文 + 分离签名）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceIndex {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub updated_at: u64,
    pub plugins: Vec<IndexEntry>,
}

/// 校验失败原因（每一类都明确报错，且**不替换**现有版本）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    /// 没有启用的源（不联网）
    NoSource,
    /// 源地址不是 https
    InsecureUrl(String),
    /// 签名校验失败
    BadSignature,
    /// 索引 / 签名格式错
    Malformed(String),
    /// 包摘要不符
    DigestMismatch { want: String, got: String },
    /// 降级（远端版本更低）
    Downgrade { have: String, want: String },
    /// 同类版本但摘要变了（同版本被替换 → 不自动更新）
    SameVersionChanged { version: String },
    /// 权限新增未批准
    NewPermissions(Vec<String>),
    /// 路径逃逸（复用 import 的检查）
    PathEscape(String),
    /// 清单与源声明不一致
    ManifestMismatch(String),
    /// 目标插件当前没有安装记录（来路不明）
    UnknownOrigin(String),
    /// 未确认（用户没点确认）
    NotConfirmed,
}

impl UpdateError {
    pub fn message(&self) -> String {
        match self {
            UpdateError::NoSource => "没有启用的插件源（默认关闭远程访问）".into(),
            UpdateError::InsecureUrl(u) => format!("插件源地址必须是 https: {u}"),
            UpdateError::BadSignature => "索引签名校验失败，拒绝使用该源".into(),
            UpdateError::Malformed(w) => format!("索引格式错误: {w}"),
            UpdateError::DigestMismatch { want, got } => {
                format!("包摘要不符：期望 {want}，实际 {got}（可能被篡改）")
            }
            UpdateError::Downgrade { have, want } => {
                format!("拒绝降级：已安装 {have}，源上只有 {want}")
            }
            UpdateError::SameVersionChanged { version } => {
                format!("版本 {version} 的内容与已安装不同（同版本被替换），拒绝自动更新")
            }
            UpdateError::NewPermissions(p) => {
                format!("该版本新增了权限 {}，需先批准", p.join(", "))
            }
            UpdateError::PathEscape(p) => format!("包内路径越界: {p}"),
            UpdateError::ManifestMismatch(w) => format!("清单与源声明不一致: {w}"),
            UpdateError::UnknownOrigin(id) => {
                format!("插件 {id} 不是通过本地 / 源安装的（来路不明），不自动更新")
            }
            UpdateError::NotConfirmed => "更新必须由用户确认后才执行".into(),
        }
    }
}

/// 解析版本号 `x.y.z`（缺省段按 0；预发布不支持 —— 直接判为不合法）。
pub fn parse_version(raw: &str) -> Option<(u64, u64, u64)> {
    let parts: Vec<&str> = raw.trim().split('.').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let mut nums = [0u64; 3];
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        nums[i] = part.parse().ok()?;
    }
    Some((nums[0], nums[1], nums[2]))
}

/// 比较两个版本：`Some(Ordering)`。
pub fn compare_version(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    Some(parse_version(a)?.cmp(&parse_version(b)?))
}

/// 计算字节内容的 sha256（小写十六进制）—— 包摘要校验用。
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

/// 源地址必须是 https（本地回环 http 也不放行 —— 源地址由用户一次性配置，事后被改就是风险）。
pub fn check_source_url(url: &str) -> Result<(), UpdateError> {
    let u = url.trim();
    if u.starts_with("https://") && u.len() > "https://".len() {
        Ok(())
    } else {
        Err(UpdateError::InsecureUrl(u.to_string()))
    }
}

/// 验签（Ed25519）：`payload` 是索引 JSON 原文，`signature` 是 base64，`public_key` 是 base64 或 hex。
///
/// 用 `ring`（成熟库）而非自己实现。任何格式问题都返回 `Malformed` / `BadSignature`。
pub fn verify_index_signature(
    payload: &[u8],
    signature_b64: &str,
    public_key: &str,
) -> Result<(), UpdateError> {
    let pk_bytes = decode_key(public_key)
        .map_err(|e| UpdateError::Malformed(format!("公钥格式: {e}")))?;
    let sig_bytes =
        base64_decode(signature_b64).map_err(|e| UpdateError::Malformed(format!("签名格式: {e}")))?;
    if sig_bytes.len() != 64 {
        return Err(UpdateError::Malformed(format!(
            "签名长度应为 64 字节，收到 {}",
            sig_bytes.len()
        )));
    }
    let pk = ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &pk_bytes);
    pk.verify(payload, &sig_bytes)
        .map_err(|_| UpdateError::BadSignature)
}

/// 解公钥：先按 hex，再按 base64（两种写法都接受 —— 便于维护者贴）。
fn decode_key(raw: &str) -> Result<Vec<u8>, String> {
    let t = raw.trim();
    if t.len() == 64 && t.chars().all(|c| c.is_ascii_hexdigit()) {
        let mut out = Vec::with_capacity(32);
        let bytes: Vec<char> = t.chars().collect();
        for i in (0..bytes.len()).step_by(2) {
            let hi = bytes[i].to_digit(16).ok_or("hex 无效")? as u8;
            let lo = bytes[i + 1].to_digit(16).ok_or("hex 无效")? as u8;
            out.push((hi << 4) | lo);
        }
        return Ok(out);
    }
    base64_decode(t)
}

/// 最小 base64 解码（标准字母表，忽略空白；不引入额外依赖）。
pub fn base64_decode(raw: &str) -> Result<Vec<u8>, String> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let cleaned: Vec<u8> = raw
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    let mut out: Vec<u8> = Vec::with_capacity(cleaned.len() * 3 / 4 + 3);
    let mut buf: u32 = 0;
    let mut bits = 0u8;
    for b in cleaned {
        if b == b'=' {
            break;
        }
        let v = val(b).ok_or_else(|| format!("非法 base64 字符: {}", b as char))?;
        buf = (buf << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

/// base64 编码（测试与示例用）。
pub fn base64_encode(bytes: &[u8]) -> String {
    const ALPHA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len() * 4 / 3 + 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(ALPHA[((n >> 18) & 63) as usize] as char);
        out.push(ALPHA[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHA[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHA[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// 一条待确认的更新（给用户展示"ID / 版本 / 来源 / 变更 / 权限差异"）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingUpdate {
    pub id: String,
    /// 当前版本（未安装时为空）
    pub installed_version: String,
    pub available_version: String,
    pub source_url: String,
    /// 新增的权限（用户在确认前必须看到）
    pub new_permissions: Vec<String>,
    pub sha256: String,
    pub description: String,
}

/// 评估一条源条目是否可以更新（**不执行任何 I/O**）。
///
/// 拒绝：降级、同版本但摘要变化、来源不明、权限新增。
/// `installed_digest` 是当前已安装内容摘要（用于判断"同版本被替换"）。
pub fn evaluate_update(
    entry: &IndexEntry,
    installed_version: Option<&str>,
    installed_digest: Option<&str>,
    current_permissions: &[String],
    known_origin: bool,
) -> Result<Option<PendingUpdate>, UpdateError> {
    check_source_url(&entry.url)?;
    // 来路不明（没安装过但也没本地记录）：本地全新安装是另一条路径；这里只评估"更新"
    if installed_version.is_some() && !known_origin {
        return Err(UpdateError::UnknownOrigin(entry.id.clone()));
    }
    let new_perms: Vec<String> = entry
        .permissions
        .iter()
        .filter(|p| !current_permissions.iter().any(|c| c == *p))
        .cloned()
        .collect();
    // 已有安装：比较版本
    if let Some(have) = installed_version {
        let ord = compare_version(&entry.version, have)
            .ok_or_else(|| UpdateError::Malformed(format!("版本号无法解析: {have} / {}", entry.version)))?;
        match ord {
            std::cmp::Ordering::Less => {
                return Err(UpdateError::Downgrade {
                    have: have.to_string(),
                    want: entry.version.clone(),
                })
            }
            std::cmp::Ordering::Equal => {
                // 同版本：只有摘要相同才算「无需更新」；不同 = 被替换 → 拒绝
                if installed_digest.map(|d| d == entry.sha256).unwrap_or(false) {
                    return Ok(None);
                }
                return Err(UpdateError::SameVersionChanged {
                    version: entry.version.clone(),
                });
            }
            std::cmp::Ordering::Greater => {}
        }
    }
    // 已有安装且有**新增**权限 → 必须先批准（拒绝自动更新）；
    // 全新安装（没有已装版本）只是把声明范围列进待确认项，由用户确认时一并批准。
    if installed_version.is_some() && !new_perms.is_empty() {
        return Err(UpdateError::NewPermissions(new_perms));
    }
    Ok(Some(PendingUpdate {
        id: entry.id.clone(),
        installed_version: installed_version.unwrap_or("").to_string(),
        available_version: entry.version.clone(),
        source_url: entry.url.clone(),
        new_permissions: new_perms,
        sha256: entry.sha256.clone(),
        description: entry.description.clone(),
    }))
}

/// 用 `ring` 生成一对 Ed25519 密钥（测试与工具用）。
pub fn generate_keypair() -> (Vec<u8>, Vec<u8>) {
    use ring::signature::KeyPair;
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).expect("生成密钥失败");
    let kp = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("解析密钥失败");
    let pk = kp.public_key().as_ref().to_vec();
    let sk = pkcs8.as_ref().to_vec();
    (sk, pk)
}

/// 用 Ed25519 私钥（PKCS#8）签名（测试与源构建工具用）。
pub fn sign_bytes(pkcs8: &[u8], payload: &[u8]) -> Vec<u8> {
    let kp = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8).expect("私钥无效");
    kp.sign(payload).as_ref().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, version: &str, sha: &str, perms: &[&str]) -> IndexEntry {
        IndexEntry {
            id: id.to_string(),
            version: version.to_string(),
            sha256: sha.to_string(),
            url: format!("https://example.com/{id}-{version}.zip"),
            description: String::new(),
            permissions: perms.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn source_config_is_off_by_default() {
        let cfg = SourceConfig::default();
        assert!(!cfg.has_enabled(), "默认必须零目录请求");
        assert!(cfg.enabled_sources().is_empty());
        let cfg = SourceConfig {
            sources: vec![RemoteSource {
                url: "https://example.com/index.json".into(),
                public_key: "k".into(),
                enabled: false,
            }],
        };
        assert!(!cfg.has_enabled(), "配置了但没启用也不发请求");
        let cfg = SourceConfig {
            sources: vec![RemoteSource {
                url: "https://example.com/index.json".into(),
                public_key: "k".into(),
                enabled: true,
            }],
        };
        assert!(cfg.has_enabled());
        assert_eq!(cfg.enabled_sources().len(), 1);
    }

    #[test]
    fn source_url_must_be_https() {
        assert!(check_source_url("https://example.com/i.json").is_ok());
        assert!(matches!(
            check_source_url("http://example.com/i.json").unwrap_err(),
            UpdateError::InsecureUrl(_)
        ));
        assert!(check_source_url("https://").is_err(), "空主机拒绝");
        assert!(check_source_url("file:///x").is_err());
        let e = check_source_url("http://x").unwrap_err();
        assert!(e.message().contains("https"), "{}", e.message());
    }

    #[test]
    fn signature_verifies_and_tampering_is_rejected() {
        let (sk, pk) = generate_keypair();
        let payload = br#"{"plugins":[]}"#;
        let sig = sign_bytes(&sk, payload);
        let sig_b64 = base64_encode(&sig);
        let pk_b64 = base64_encode(&pk);
        // 正常验签
        assert!(verify_index_signature(payload, &sig_b64, &pk_b64).is_ok());
        // hex 公钥也接受
        let pk_hex: String = pk.iter().map(|b| format!("{b:02x}")).collect();
        assert!(verify_index_signature(payload, &sig_b64, &pk_hex).is_ok());
        // 篡改 payload → 签名失败
        let e = verify_index_signature(br#"{"plugins":[{"id":"x"}]}"#, &sig_b64, &pk_b64).unwrap_err();
        assert!(matches!(e, UpdateError::BadSignature), "{e:?}");
        // 篡改签名 → 签名失败
        let mut bad = sig.clone();
        bad[0] ^= 0xFF;
        let e = verify_index_signature(payload, &base64_encode(&bad), &pk_b64).unwrap_err();
        assert!(matches!(e, UpdateError::BadSignature), "{e:?}");
        // 换公钥 → 签名失败
        let (_sk2, pk2) = generate_keypair();
        let e = verify_index_signature(payload, &sig_b64, &base64_encode(&pk2)).unwrap_err();
        assert!(matches!(e, UpdateError::BadSignature), "{e:?}");
        // 格式问题 → Malformed
        assert!(matches!(
            verify_index_signature(payload, "not-base64!!", &pk_b64).unwrap_err(),
            UpdateError::Malformed(_)
        ));
        assert!(matches!(
            verify_index_signature(payload, &base64_encode(b"short"), &pk_b64).unwrap_err(),
            UpdateError::Malformed(_)
        ));
    }

    #[test]
    fn downgrade_and_same_version_change_are_rejected() {
        // 已安装 1.2.0，源上是 1.1.0 → 降级拒绝
        let e = evaluate_update(&entry("p", "1.1.0", "aaa", &[]), Some("1.2.0"), Some("old"), &[], true)
            .unwrap_err();
        assert!(matches!(e, UpdateError::Downgrade { .. }), "{e:?}");
        assert!(e.message().contains("降级"), "{}", e.message());
        // 同版本但摘要不同 → 拒绝（同版本被替换）
        let e = evaluate_update(&entry("p", "1.2.0", "new", &[]), Some("1.2.0"), Some("old"), &[], true)
            .unwrap_err();
        assert!(matches!(e, UpdateError::SameVersionChanged { .. }), "{e:?}");
        // 同版本且摘要相同 → None（无需更新）
        let none = evaluate_update(&entry("p", "1.2.0", "same", &[]), Some("1.2.0"), Some("same"), &[], true)
            .unwrap();
        assert!(none.is_none(), "同版本同摘要 = 无需更新");
        // 升级 → 给出待确认项
        let up = evaluate_update(&entry("p", "1.3.0", "new", &[]), Some("1.2.0"), Some("old"), &[], true)
            .unwrap()
            .unwrap();
        assert_eq!(up.available_version, "1.3.0");
        assert_eq!(up.installed_version, "1.2.0");
        // 全新安装（没有已安装版本）→ 也给待确认项
        let fresh = evaluate_update(&entry("p", "1.0.0", "s", &["clipboard"]), None, None, &[], true)
            .unwrap()
            .unwrap();
        assert_eq!(fresh.new_permissions, vec!["clipboard".to_string()]);
    }

    #[test]
    fn new_permissions_must_be_approved_first() {
        let e = evaluate_update(
            &entry("p", "2.0.0", "s", &["clipboard", "exec"]),
            Some("1.0.0"),
            Some("old"),
            &["clipboard".to_string()],
            true,
        )
        .unwrap_err();
        match e {
            UpdateError::NewPermissions(p) => assert_eq!(p, vec!["exec".to_string()]),
            other => panic!("{other:?}"),
        }
        // 权限没新增（相同集合或更少）→ 允许
        let ok = evaluate_update(
            &entry("p", "2.0.0", "s", &["clipboard"]),
            Some("1.0.0"),
            Some("old"),
            &["clipboard".to_string()],
            true,
        )
        .unwrap();
        assert!(ok.is_some());
    }

    #[test]
    fn unknown_origin_is_not_auto_updated() {
        // 已安装但来路不明 → 拒绝自动更新
        let e = evaluate_update(&entry("p", "2.0.0", "s", &[]), Some("1.0.0"), Some("d"), &[], false)
            .unwrap_err();
        assert!(matches!(e, UpdateError::UnknownOrigin(_)), "{e:?}");
    }

    #[test]
    fn version_parse_and_compare() {
        assert_eq!(parse_version("1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("1"), Some((1, 0, 0)));
        assert!(parse_version("1.2.3-beta").is_none(), "预发布不支持");
        assert!(parse_version("v1.2.3").is_none());
        assert!(parse_version("").is_none());
        use std::cmp::Ordering;
        assert_eq!(compare_version("1.2.0", "1.10.0"), Some(Ordering::Less));
        assert_eq!(compare_version("2.0.0", "1.9.9"), Some(Ordering::Greater));
        assert_eq!(compare_version("1.2", "1.2.0"), Some(Ordering::Equal));
    }

    #[test]
    fn ledger_tracks_source_and_previous_version() {
        let mut l = InstallLedger::default();
        l.upsert(InstallRecord {
            plugin: "p".into(),
            version: "1.0.0".into(),
            digest: "d1".into(),
            source: InstallSource::Local {
                path: "C:/x".into(),
            },
            previous_version: None,
            installed_at: 1,
        });
        assert_eq!(l.find("p").unwrap().source.label(), "本地");
        l.upsert(InstallRecord {
            plugin: "p".into(),
            version: "1.1.0".into(),
            digest: "d2".into(),
            source: InstallSource::Remote {
                url: "https://example.com/i.json".into(),
            },
            previous_version: Some("1.0.0".into()),
            installed_at: 2,
        });
        let r = l.find("p").unwrap();
        assert_eq!(r.version, "1.1.0");
        assert_eq!(r.previous_version.as_deref(), Some("1.0.0"));
        assert_eq!(r.source.label(), "远程源");
        assert_eq!(l.records.len(), 1, "同 id 覆盖");
        assert!(l.remove("p"));
        assert!(!l.remove("p"));
        // 序列化往返（离线也能查看来源）
        let mut l2 = InstallLedger::default();
        l2.upsert(InstallRecord {
            plugin: "q".into(),
            version: "1.0.0".into(),
            digest: "d".into(),
            source: InstallSource::Local {
                path: "C:/y".into(),
            },
            previous_version: None,
            installed_at: 0,
        });
        let text = serde_json::to_string(&l2).unwrap();
        let back: InstallLedger = serde_json::from_str(&text).unwrap();
        assert_eq!(back, l2);
    }

    #[test]
    fn base64_roundtrips() {
        for case in [&b""[..], &b"a"[..], &b"ab"[..], &b"abc"[..], &b"abcd"[..], &[0u8, 1, 255, 128][..]] {
            let enc = base64_encode(case);
            let dec = base64_decode(&enc).unwrap();
            assert_eq!(dec, case, "roundtrip {enc}");
        }
        assert!(base64_decode("!!!").is_err());
    }
}
