//! 官方更新的纯逻辑：稳定版本、固定官方地址、Ed25519 共签轮换和清单约束。
//! 不读用户数据，不发请求；调用者注入公钥、平台与安装形态。
use std::collections::BTreeSet;
use std::io::Read;
use ring::signature::KeyPair;
use serde::{Deserialize, Serialize};
use crate::plugins::distribution::{base64_decode, base64_encode, parse_version};

pub const REPO: &str = "liminshanlm/efto";
pub const MANIFEST_URL: &str = "https://github.com/liminshanlm/efto/releases/latest/download/efto-update.json";
pub const MAX_MANIFEST_BYTES: u64 = 512 * 1024;
pub const MAX_SIGNATURES_BYTES: u64 = 32 * 1024;
pub const MAX_PLUGIN_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_APP_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustedKey { pub id: String, pub public_key: String }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signature { pub key_id: String, pub signature: String }
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignatureSet { pub signatures: Vec<Signature> }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    /// app | plugin
    pub kind: String,
    /// nsis | portable-zip | zip
    pub format: String,
    /// windows-x64；为以后扩展保留，不是首发承诺。
    pub platform: String,
    pub version: String,
    #[serde(default)] pub id: String,
    pub name: String,
    pub size: u64,
    pub sha256: String,
    /// SHA-256 of the unpacked plugin tree; empty for application artifacts.
    #[serde(default)] pub content_sha256: String,
    pub url: String,
    #[serde(default)] pub permissions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: u32,
    pub channel: String,
    pub tag: String,
    pub version: String,
    #[serde(default)] pub notes: String,
    pub assets: Vec<Asset>,
    #[serde(default)] pub next_keys: Vec<TrustedKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified {
    pub manifest: Manifest,
    /// 验证此次清单后应信任的键；仅在验签与版本连续性均成立时调用者才能写回。
    pub trusted: Vec<TrustedKey>,
}

fn key_bytes(raw: &str) -> Result<[u8; 32], String> {
    let b = base64_decode(raw).map_err(|_| "公钥不是有效的 Ed25519 Base64".to_string())?;
    b.try_into().map_err(|_| "Ed25519 公钥必须为 32 字节".into())
}

pub fn new_keypair(id: &str) -> Result<(TrustedKey, String), String> {
    let rng = ring::rand::SystemRandom::new();
    let doc = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| "生成密钥失败".to_string())?;
    let pair = ring::signature::Ed25519KeyPair::from_pkcs8(doc.as_ref()).map_err(|_| "读取密钥失败".to_string())?;
    if id.trim().is_empty() { return Err("key id 不能为空".into()); }
    Ok((TrustedKey { id: id.to_string(), public_key: base64_encode(pair.public_key().as_ref()) }, base64_encode(doc.as_ref())))
}

pub fn sign(pkcs8_b64: &str, payload: &[u8]) -> Result<String, String> {
    let doc = base64_decode(pkcs8_b64)?;
    let pair = ring::signature::Ed25519KeyPair::from_pkcs8(&doc).map_err(|_| "私钥格式错误".to_string())?;
    Ok(base64_encode(pair.sign(payload).as_ref()))
}

fn verify_sig(key: &TrustedKey, sig: &str, bytes: &[u8]) -> Result<(), String> {
    let pk = key_bytes(&key.public_key)?;
    let sig = base64_decode(sig)?;
    if sig.len() != 64 { return Err("Ed25519 签名必须为 64 字节".into()); }
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, pk)
        .verify(bytes, &sig).map_err(|_| "签名不匹配".into())
}

fn check_keys(keys: &[TrustedKey]) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    if keys.is_empty() { return Err("没有受信更新公钥；官方更新未启用".into()); }
    for k in keys {
        if k.id.is_empty() || !k.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err("非法 key id".into());
        }
        key_bytes(&k.public_key)?;
        if !ids.insert(k.id.as_str()) { return Err("key id 重复".into()); }
    }
    Ok(())
}

/// 解析构建期注入的初始公钥：`id:base64,id2:base64`。未配置时返回空（fail closed）。
pub fn configured_keys() -> Result<Vec<TrustedKey>, String> {
    let raw = option_env!("EFTO_UPDATE_PUBLIC_KEYS").unwrap_or("");
    if raw.trim().is_empty() { return Ok(Vec::new()); }
    let keys: Vec<TrustedKey> = raw.split(',').map(|part| {
        let (id, key) = part.trim().split_once(':').ok_or("EFTO_UPDATE_PUBLIC_KEYS 格式应为 id:base64")?;
        Ok(TrustedKey { id: id.into(), public_key: key.into() })
    }).collect::<Result<_, String>>()?;
    check_keys(&keys)?;
    Ok(keys)
}

/// Download guard shared by actual transfers and Windows tests. Only the official GitHub
/// repository release path and GitHub-owned asset redirects are accepted; no caller-chosen URL.
pub fn allowed_download_url(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else { return false; };
    if u.scheme() != "https" || u.port().is_some() || !u.username().is_empty() || !u.password().is_none() { return false; }
    let Some(h) = u.host_str() else { return false; };
    let base = format!("https://github.com/{REPO}/releases/download/");
    if url.starts_with(&base) {
        return !url.contains(['?', '#', '\\']) && u.path().starts_with(&format!("/{REPO}/releases/download/"));
    }
    h == "objects.githubusercontent.com" && u.path().starts_with("/github-production-release-asset-") ||
        h == "release-assets.githubusercontent.com" && u.path().starts_with("/github-production-release-asset-") ||
        h == "github-releases.githubusercontent.com" && u.path().starts_with("/github-production-release-asset-")
}

pub fn is_stable(v: &str) -> bool { parse_version(v).is_some() && !v.trim().starts_with('v') }

pub fn is_newer(candidate: &str, current: &str) -> Option<bool> {
    if !is_stable(candidate) { return None; }
    let (a, b) = (parse_version(candidate)?, parse_version(current)?);
    Some(a > b)
}

pub fn hex64(s: &str) -> bool { s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) }

pub fn asset_limit(kind: &str) -> Option<u64> {
    match kind { "app" => Some(MAX_APP_BYTES), "plugin" => Some(MAX_PLUGIN_BYTES), _ => None }
}

/// 资产必须在清单 Tag 对应的固定官方下载路径下，且格式与用途一致。
/// 插件版本独立于应用版本；参数是本清单对应的应用 Tag（不带 v）。
pub fn validate_asset(a: &Asset, manifest_version: &str) -> Result<(), String> {
    let limit = asset_limit(&a.kind).ok_or("未知资产类型")?;
    if a.sha256.len() != 64 || !hex64(&a.sha256) { return Err(format!("{}: sha256 无效", a.name)); }
    if a.size == 0 || a.size > limit { return Err(format!("{}: 大小无效或超过上限", a.name)); }
    if !is_stable(&a.version) { return Err(format!("{}: 资产版本不是稳定版本", a.name)); }
    if matches!(a.name.as_str(), "." | "..") || a.name.is_empty() || a.name.len() > 180 || !a.name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) {
        return Err("资产文件名含非法字符".into());
    }
    if a.platform != "windows-x64" { return Err(format!("{}: 此构建仅支持 Windows x64", a.name)); }
    let prefix = format!("https://github.com/{REPO}/releases/download/v{manifest_version}/");
    if !a.url.starts_with(&prefix) || a.url != format!("{prefix}{}", a.name) { return Err(format!("{}: 不是固定官方发布地址", a.name)); }
    match (a.kind.as_str(), a.format.as_str()) {
        ("app", "nsis") | ("app", "portable-zip") => {
            if a.version != manifest_version { return Err("应用版本与发布版本不一致".into()); }
            if !a.id.is_empty() || !a.permissions.is_empty() || !a.content_sha256.is_empty() { return Err("应用资产不能带插件字段".into()); }
        }
        ("plugin", "zip") => {
            if !hex64(&a.content_sha256) { return Err("插件资产缺少有效的解包内容摘要".into()); }
            if matches!(a.id.as_str(), "." | "..") || a.id.is_empty() || a.id.len() > 80 || !a.id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_. ".contains(&b)) || a.id.trim() != a.id {
                return Err("插件 id 无效".into());
            }
            let mut seen = BTreeSet::new();
            for p in &a.permissions {
                if !matches!(p.as_str(), "network"|"exec"|"file"|"clipboard"|"context"|"ui") || !seen.insert(p.as_str()) {
                    return Err(format!("{}: 权限声明无效或重复", a.name));
                }
            }
        }
        _ => return Err(format!("{}: 不支持的产物格式", a.name)),
    }
    Ok(())
}

/// 验证原始清单字节及分离签名。轮换必须所有当前受信键 + 所有新键共同签署；普通发布至少一个当前键。
pub fn verify_manifest(raw: &[u8], sig_bytes: &[u8], trusted: &[TrustedKey]) -> Result<Verified, String> {
    if raw.is_empty() || raw.len() as u64 > MAX_MANIFEST_BYTES || sig_bytes.is_empty() || sig_bytes.len() as u64 > MAX_SIGNATURES_BYTES {
        return Err("清单或签名大小非法".into());
    }
    let m: Manifest = serde_json::from_slice(raw).map_err(|e| format!("更新清单格式错误: {e}"))?;
    if m.schema != 1 || m.channel != "stable" || !is_stable(&m.version) || m.tag != format!("v{}", m.version) {
        return Err("只接受 schema=1 的稳定官方清单，版本与 Tag 必须一致".into());
    }
    if m.notes.len() > 100_000 || m.assets.is_empty() { return Err("清单过空或说明过长".into()); }
    let sigs: SignatureSet = serde_json::from_slice(sig_bytes).map_err(|e| format!("签名清单格式错误: {e}"))?;
    check_keys(trusted)?;
    let mut signed: BTreeSet<&str> = BTreeSet::new();
    for s in &sigs.signatures {
        if !signed.insert(s.key_id.as_str()) { return Err("同一 key id 出现多次签名".into()); }
    }
    let check_signer = |k: &TrustedKey| -> Result<(), String> {
        let s = sigs.signatures.iter().find(|s| s.key_id == k.id).ok_or_else(|| format!("缺少 {} 的签名", k.id))?;
        verify_sig(k, &s.signature, raw).map_err(|e| format!("{} 验签失败: {e}", k.id))
    };
    if m.next_keys.is_empty() {
        let mut ok = false;
        for k in trusted { if check_signer(k).is_ok() { ok = true; break; } }
        if !ok { return Err("没有受信密钥的有效签名".into()); }
        return finish(m, trusted.to_vec(), sig_bytes);
    }
    check_keys(&m.next_keys)?;
    for k in trusted { check_signer(k)?; }
    for k in &m.next_keys { check_signer(k)?; }
    // 新键不能被多个 id 混用，也不允许通过轮换把旧键无痕换回来。
    let old: BTreeSet<&str> = trusted.iter().map(|k| k.id.as_str()).collect();
    if m.next_keys.iter().any(|k| old.contains(k.id.as_str())) { return Err("轮换后的 key id 必须与现有受信键不同".into()); }
    let mut seen_names = BTreeSet::new();
    let mut seen_assets = BTreeSet::new();
    for k in &m.next_keys { if !seen_names.insert(k.public_key.as_str()) { return Err("轮换公钥重复".into()); } }
    for a in &m.assets {
        validate_asset(a, &m.version)?;
        if !seen_assets.insert((a.kind.as_str(), a.id.as_str(), a.name.as_str())) { return Err("清单资产重复".into()); }
    }
    let next = m.next_keys.clone();
    finish(m, next, sig_bytes)
}

fn finish(m: Manifest, trusted: Vec<TrustedKey>, _sig: &[u8]) -> Result<Verified, String> {
    let mut seen = BTreeSet::new();
    let mut filenames = BTreeSet::new();
    for a in &m.assets {
        validate_asset(a, &m.version)?;
        if !filenames.insert(a.name.to_ascii_lowercase()) || !seen.insert((a.kind.as_str(), a.id.to_ascii_lowercase(), a.format.as_str())) { return Err("清单资产重复".into()); }
    }
    Ok(Verified { manifest: m, trusted })
}

pub fn configured_or_saved(saved: &[TrustedKey]) -> Result<Vec<TrustedKey>, String> {
    let initial = configured_keys()?;
    let keys = if saved.is_empty() { initial } else { saved.to_vec() };
    if keys.is_empty() { return Err("未配置官方更新公钥，更新功能未启用".into()); }
    check_keys(&keys)?;
    Ok(keys)
}

pub fn sha256_file(path: &std::path::Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(path).map_err(|e| format!("无法打开 {}: {e}", path.display()))?;
    let mut h = Sha256::new(); let mut b = [0u8; 65536];
    loop {
        let n = f.read(&mut b).map_err(|e| e.to_string())?;
        if n == 0 { break; }
        h.update(&b[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// 更新暂存归档有独立于插件导入的上限；不使用系统的解压器/shell。
pub fn extract_zip_from(bytes: &[u8], dst: &std::path::Path, max_bytes: u64) -> Result<(), String> {
    use std::io::Read;
    let eocd = bytes.windows(4).rposition(|w| w == [0x50, 0x4b, 0x05, 0x06]).ok_or("不是有效 ZIP")?;
    if eocd + 22 > bytes.len() { return Err("ZIP 结束标记损坏".into()); }
    let rd16 = |o: usize| u16::from_le_bytes([bytes[eocd+o], bytes[eocd+o+1]]) as usize;
    let rd32 = |o: usize| u32::from_le_bytes([bytes[eocd+o], bytes[eocd+o+1], bytes[eocd+o+2], bytes[eocd+o+3]]) as usize;
    let (mut off, n) = (rd32(16), rd16(10));
    if n == 0 || n > 10_000 { return Err("ZIP 条目数非法".into()); }
    let mut total = 0u64;
    for _ in 0..n {
        if off + 46 > bytes.len() || bytes[off..off+4] != [0x50,0x4b,0x01,0x02] { return Err("ZIP 中央目录损坏".into()); }
        let le16 = |o: usize| u16::from_le_bytes([bytes[off+o], bytes[off+o+1]]) as usize;
        let le32 = |o: usize| u32::from_le_bytes([bytes[off+o], bytes[off+o+1], bytes[off+o+2], bytes[off+o+3]]) as usize;
        let (method, comp, plain, nl, xl, cl, lo) = (le16(10), le32(20), le32(24), le16(28), le16(30), le16(32), le32(42));
        // General purpose flags are at +8. +10 is the compression method (8 = Deflate).
        let flags = le16(8);
        if flags & !0x080e != 0 || le16(34) != 0 {
            return Err("不支持加密 ZIP 或分卷归档".into());
        }
        let name = String::from_utf8_lossy(bytes.get(off+46..off+46+nl).ok_or("ZIP 文件名越界")?).replace('\\', "/");
        off += 46 + nl + xl + cl;
        if name.ends_with('/') { continue; }
        if name.starts_with('/') || name.contains(':') || name.contains('\0') || name.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
            return Err(format!("ZIP 内路径越界: {name}"));
        }
        total = total.checked_add(plain as u64).ok_or("ZIP 解压大小溢出")?;
        if total > max_bytes { return Err("ZIP 解压后超过大小上限".into()); }
        if lo.checked_add(30).is_none_or(|e| e > bytes.len()) || bytes[lo..lo+4] != [0x50,0x4b,0x03,0x04] { return Err("ZIP 本地文件头损坏".into()); }
        let l16 = |o: usize| u16::from_le_bytes([bytes[lo+o],bytes[lo+o+1]]) as usize;
        if l16(6) != flags || l16(8) != method { return Err("ZIP 本地头与中央目录不一致".into()); }
        let start = lo + 30 + l16(26) + l16(28);
        let raw = bytes.get(start..start.checked_add(comp).ok_or("ZIP 数据越界")?).ok_or("ZIP 数据越界")?;
        let out = dst.join(&name);
        if let Some(parent) = out.parent() { std::fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
        let mut writer = std::fs::File::create_new(&out).map_err(|e| format!("写暂存文件失败: {e}"))?;
        let mut reader: Box<dyn Read> = match method {
            0 => Box::new(raw),
            8 => Box::new(flate2::read::DeflateDecoder::new(raw)),
            _ => return Err(format!("ZIP 压缩方式不支持: {method}")),
        };
        let copied = std::io::copy(&mut (&mut reader).take(plain as u64 + 1), &mut writer).map_err(|e| format!("解压失败: {e}"))?;
        if copied != plain as u64 { return Err(format!("解压大小与目录不一致: {name}")); }
        // 解压流必须恰好在目录声明长度处结束，避免重叠条目超限输出。
        if reader.read(&mut [0]).map_err(|e| format!("解压流异常: {e}"))? != 0 { return Err("压缩条目输出超限".into()); }
    }
    Ok(())
}
pub fn extract_zip(src: &std::path::Path, dst: &std::path::Path, max_bytes: u64) -> Result<(), String> {
    extract_zip_from(&std::fs::read(src).map_err(|e| format!("读取归档失败: {e}"))?, dst, max_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(id: &str) -> (TrustedKey, String) { new_keypair(id).unwrap() }
    fn asset(version: &str) -> Asset {
        Asset { kind: "app".into(), format: "portable-zip".into(), platform: "windows-x64".into(), version: version.into(),
            id: String::new(), name: format!("efto-{version}-windows-x64-portable.zip"), size: 123,
            sha256: "a".repeat(64), url: format!("https://github.com/{REPO}/releases/download/v{version}/efto-{version}-windows-x64-portable.zip"),
            permissions: vec![], content_sha256: String::new() }
    }
    fn manifest(version: &str, next: Vec<TrustedKey>) -> Manifest {
        Manifest { schema: 1, channel: "stable".into(), tag: format!("v{version}"), version: version.into(), notes: "修复\n更新".into(), assets: vec![asset(version)], next_keys: next }
    }
    fn sign_raw(raw: &[u8], keys: &[(TrustedKey, String)]) -> Vec<u8> {
        serde_json::to_vec(&SignatureSet { signatures: keys.iter().map(|(k, sk)| Signature { key_id: k.id.clone(), signature: sign(sk, raw).unwrap() }).collect() }).unwrap()
    }
    #[test] fn strict_version_comparison_rejects_prerelease_and_downgrades() {
        assert_eq!(is_newer("0.1.6", "0.1.5"), Some(true));
        assert_eq!(is_newer("0.1.5", "0.1.5"), Some(false));
        assert_eq!(is_newer("0.1.5", "0.1.6"), Some(false));
        assert_eq!(is_newer("0.1.6-beta.1", "0.1.5"), None);
        assert_eq!(is_newer("v0.1.6", "0.1.5"), None);
    }
    #[test] fn accepts_signed_original_and_rejects_any_tamper() {
        let (k, sk) = fixture("release-2026"); let raw = serde_json::to_vec(&manifest("0.1.6", vec![])).unwrap();
        let sig = sign_raw(&raw, &[(k.clone(), sk)]);
        assert_eq!(verify_manifest(&raw, &sig, &[k.clone()]).unwrap().manifest.version, "0.1.6");
        let mut changed = raw.clone(); let needle = b"\"version\":\"0.1.6\""; let i = changed.windows(needle.len()).position(|w| w == needle).unwrap() + 11; changed[i] = b'7';
        assert!(verify_manifest(&changed, &sig, &[k.clone()]).is_err());
        let v = base64_decode(&serde_json::from_slice::<SignatureSet>(&sig).unwrap().signatures[0].signature).unwrap();
        let mut raw_sig = v; raw_sig[0] ^= 1;
        let invalid = serde_json::to_vec(&SignatureSet { signatures: vec![Signature { key_id: k.id.clone(), signature: base64_encode(&raw_sig) }] }).unwrap();
        assert!(verify_manifest(&raw, &invalid, &[k.clone()]).is_err());
        assert!(verify_manifest(&raw, &sig, &[]).is_err());
        let (other, _) = fixture("other"); assert!(verify_manifest(&raw, &sig, &[other]).is_err());
    }
    #[test] fn rotation_requires_both_key_groups_and_rejects_unproven_next() {
        let old = fixture("release-2026"); let new = fixture("release-2027"); let next = vec![new.0.clone()];
        let raw = serde_json::to_vec(&manifest("0.1.7", next.clone())).unwrap();
        let both = sign_raw(&raw, &[old.clone(), new.clone()]);
        let ok = verify_manifest(&raw, &both, &[old.0.clone()]).unwrap(); assert_eq!(ok.trusted, next);
        let only_new = sign_raw(&raw, &[new.clone()]); assert!(verify_manifest(&raw, &only_new, &[old.0.clone()]).is_err());
        let only_old = sign_raw(&raw, &[old.clone()]); assert!(verify_manifest(&raw, &only_old, &[old.0.clone()]).is_err());
        let forged = manifest("0.1.7", vec![fixture("attacker").0]); let fraw = serde_json::to_vec(&forged).unwrap();
        assert!(verify_manifest(&fraw, &sign_raw(&fraw, &[old.clone()]), &[old.0.clone()]).is_err());
        // 已轮换后，普通发布由新键单独签；旧键不能绕过当前信任集。
        let normal = manifest("0.1.8", vec![]); let nraw = serde_json::to_vec(&normal).unwrap();
        assert!(verify_manifest(&nraw, &sign_raw(&nraw, &[new]), &ok.trusted).is_ok());
        assert!(verify_manifest(&nraw, &sign_raw(&nraw, &[old]), &ok.trusted).is_err());
    }
    #[test] fn rejects_wrong_source_format_size_hash_and_duplicates() {
        let (k, sk) = fixture("release-2026");
        let rejects = |m: Manifest| { let raw = serde_json::to_vec(&m).unwrap(); let signed_sig = sign_raw(&raw, &[(k.clone(), sk.clone())]); assert!(verify_manifest(&raw, &signed_sig, &[k.clone()]).is_err()); };
        let mut m = manifest("0.1.6", vec![]); m.channel = "beta".into(); rejects(m);
        let mut m = manifest("0.1.6", vec![]); m.assets.push(m.assets[0].clone()); rejects(m);
        let mut m = manifest("0.1.6", vec![]); m.assets[0].url = m.assets[0].url.replace("https://github.com/", "https://evil.example/"); rejects(m);
        let mut m = manifest("0.1.6", vec![]); m.assets[0].platform = "linux-x64".into(); rejects(m);
        let mut m = manifest("0.1.6", vec![]); m.assets[0].size = MAX_APP_BYTES + 1; rejects(m);
        let mut m = manifest("0.1.6", vec![]); m.assets[0].sha256 = "A".repeat(64); rejects(m);
        let a: Asset = serde_json::from_str(r#"{"kind":"plugin","format":"zip","platform":"windows-x64","version":"0.1.6","id":"demo","name":"demo.zip","size":10,"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","content_sha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","url":"https://github.com/liminshanlm/efto/releases/download/v0.1.6/demo.zip","permissions":["root"]}"#).unwrap();
        let mut a = a;
        assert!(validate_asset(&a, "0.1.6").is_err());
        a.permissions = vec!["context".into()];
        a.version = "3.0.1".into();
        assert!(validate_asset(&a, "0.1.6").is_ok());
    }
    #[test] fn zip_extraction_stops_escape_and_oversize() {
        let t = tempfile::tempdir().unwrap();
        // 本地文件头 + 中央目录 + EOCD：一条 store 记录，名称由参数提供。
        fn zip(name: &str, data: &[u8]) -> Vec<u8> {
            let mut v = vec![0u8; 30]; let mut c = vec![0u8; 46]; let n = name.as_bytes(); let len = data.len() as u32;
            v[..4].copy_from_slice(&[0x50,0x4b,3,4]); v[8..10].copy_from_slice(&[0,0]); v[18..22].copy_from_slice(&len.to_le_bytes()); v[22..26].copy_from_slice(&len.to_le_bytes()); v[26..28].copy_from_slice(&(n.len() as u16).to_le_bytes()); v.extend_from_slice(n); v.extend_from_slice(data);
            let co = v.len() as u32;
            c[..4].copy_from_slice(&[0x50,0x4b,1,2]); c[10..12].copy_from_slice(&[0,0]); c[20..24].copy_from_slice(&len.to_le_bytes()); c[24..28].copy_from_slice(&len.to_le_bytes()); c[28..30].copy_from_slice(&(n.len() as u16).to_le_bytes()); c.extend_from_slice(n); c.extend_from_slice(&co.to_le_bytes());
            let start = v.len() as u32; v.extend_from_slice(&c);
            v.extend_from_slice(&[0x50,0x4b,5,6,0,0,0,0,1,0,1,0]); v.extend_from_slice(&(c.len() as u32).to_le_bytes()); v.extend_from_slice(&start.to_le_bytes()); v.extend_from_slice(&[0,0]);
            v
        }
        for (i, (name, data, limit)) in [("../escape", b"x".as_slice(), 100u64), ("/root", b"x", 100), ("ok.txt", b"hello", 2)].iter().enumerate() {
            let z = t.path().join(format!("z{i}.zip")); std::fs::write(&z, zip(name, data)).unwrap();
            assert!(extract_zip(&z, &t.path().join(format!("out{i}")), *limit).is_err());
        }
        let mut deflated = zip("test", &[0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x07, 0x00]);
        let central = 30 + 4 + 7;
        deflated[8] = 8; deflated[central + 10] = 8;
        deflated[22] = 5; deflated[central + 24] = 5;
        extract_zip_from(&deflated, &t.path().join("deflated"), 5).unwrap();
        assert_eq!(std::fs::read(t.path().join("deflated/test")).unwrap(), b"hello");
        deflated[central + 8] = 1;
        assert!(extract_zip_from(&deflated, &t.path().join("encrypted"), 5).is_err());
        assert!(validate_asset(&asset("1.0.1"), "1.0.2").is_err());
        let z = t.path().join("good.zip"); std::fs::write(&z, zip("a/ok.txt", b"hello")).unwrap();
        extract_zip(&z, &t.path().join("good"), 5).unwrap();
        assert_eq!(std::fs::read(t.path().join("good/a/ok.txt")).unwrap(), b"hello");
    }
}
