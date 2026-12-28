//! 插件权限（capability grants）：清单声明 + 按内容摘要保存的授权。
//!
//! 这不是完整 OS 沙箱（spec 明确非目标）。它做的事只有一件：**宿主能力的授权边界** ——
//! 插件没声明、用户没授权、或授权被撤销的能力，执行端统一拒绝。
//!
//! 能力清单（`Permission`）按"用户能看懂的范围"划分，覆盖 spec 要求的六类：
//! - `network`      网络：`efto.ai.chat` / `efto.ai.ocr` / `efto.ai.models`
//! - `exec`         外部执行：`efto.exec` / `efto.node` / `efto.python` / `efto.hosts.save`
//! - `file`         文件读写：`efto.file.*`（UI 侧）与插件目录外的路径放行
//! - `clipboard`    剪贴板读写：`efto.copyText` / `pasteText` / `pasteImage` / `sendToFocusWindow`
//! - `context`      上下文接收：`efto.onPluginEnter` 的 `info`（来自默认输出 / 选区的上下文）
//! - `ui`           声明式视图：`efto.ui.showList` / `showForm`（弹窗口让用户操作）
//!
//! 未知条目在解析清单时**明确拒绝**（不静默忽略）。

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// 一个插件可申请的权限。字符串形式就是清单里写的名字。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// 网络访问（AI 调用 / OCR 上传）
    Network,
    /// 外部程序 / 脚本执行与提权写入
    Exec,
    /// 插件目录之外的文件读写
    File,
    /// 剪贴板读写与向前台窗口发送文本
    Clipboard,
    /// 从宿主接收上下文（选区 / 默认输出）
    Context,
    /// 声明式 UI（弹出宿主共享视图窗口）
    Ui,
}

impl Permission {
    /// 清单里的字符串名。
    pub fn as_str(&self) -> &'static str {
        match self {
            Permission::Network => "network",
            Permission::Exec => "exec",
            Permission::File => "file",
            Permission::Clipboard => "clipboard",
            Permission::Context => "context",
            Permission::Ui => "ui",
        }
    }

    /// 全部能力（固定顺序，用于日志、设置页与测试）。
    pub fn all() -> &'static [Permission] {
        &[
            Permission::Network,
            Permission::Exec,
            Permission::File,
            Permission::Clipboard,
            Permission::Context,
            Permission::Ui,
        ]
    }

    /// 从清单字符串解析；未知项返回明确错误（带允许值列表）。
    pub fn parse(raw: &str) -> Result<Self, String> {
        let key = raw.trim().to_ascii_lowercase();
        let all: Vec<&str> = Permission::all().iter().map(|p| p.as_str()).collect();
        match key.as_str() {
            "network" | "net" => Ok(Permission::Network),
            "exec" | "execution" => Ok(Permission::Exec),
            "file" | "files" | "fs" => Ok(Permission::File),
            "clipboard" | "clip" => Ok(Permission::Clipboard),
            "context" | "ctx" => Ok(Permission::Context),
            "ui" => Ok(Permission::Ui),
            other => Err(format!(
                "未知权限: {other}（允许的取值: {}）",
                all.join(" / ")
            )),
        }
    }

    /// 给用户看的说明（安装 / 授权页面展示「请求范围」）。
    pub fn describe(&self) -> &'static str {
        match self {
            Permission::Network => "访问网络（AI 对话 / OCR 上传）",
            Permission::Exec => "运行外部程序或脚本（含提权写 hosts）",
            Permission::File => "读写插件目录之外的文件（仅用户挑选或拖入的路径）",
            Permission::Clipboard => "读写剪贴板、向前台窗口发送文本",
            Permission::Context => "接收宿主传入的选中内容 / 默认输出上下文",
            Permission::Ui => "弹出宿主共享视图窗口（列表 / 表单）",
        }
    }
}

/// 宿主能力 → 所需权限的映射。
///
/// 这是**唯一的**能力归属表：`host.rs` 的同步与异步分发、UI IPC 命令以及测试都查它。
/// 返回 `None` = 该能力不需要额外授权（读自身数据、只读本地状态、纯 UI 通知等）。
pub fn permission_for(module: &str, method: &str) -> Option<Permission> {
    match (module, method) {
        ("ai", "chat") | ("ai", "ocr") | ("ai", "models") => Some(Permission::Network),
        ("efto", "exec")
        | ("runtime", "run")
        | ("hosts", "save") => Some(Permission::Exec),
        ("system", "copyText")
        | ("system", "pasteText")
        | ("system", "pasteImage")
        | ("system", "sendToFocusWindow") => Some(Permission::Clipboard),
        // 本地图片预览会按调用方给的路径读盘（任意路径）→ 文件读取能力
        ("system", "imagePreview") => Some(Permission::File),
        // 文件读写走 UI IPC 命令（plugin_file_*）
        ("file", "read") | ("file", "write") | ("file", "saveAs") => Some(Permission::File),
        ("shell", "openPath")
        | ("shell", "showItemInFolder")
        | ("shell", "openExternal")
        // 跳转：打开外部 url 或内置页面（与 openExternal 同一类外部打开）
        | ("redirect", "to") => Some(Permission::File),
        // 原生 hosts 读取：与 hosts.save 同属系统文件能力（save 另需提权，归 exec）
        ("hosts", "path") | ("hosts", "read") => Some(Permission::Exec),
        ("ui", "showList") | ("ui", "showForm") => Some(Permission::Ui),
        // 跨插件显式传递：提交与领取都算「上下文接收/提供」
        ("pipeline", "offer") | ("pipeline", "take") => Some(Permission::Context),
        // 轻量串行工作流：编排与执行都算「上下文处理」
        ("workflow", "state")
        | ("workflow", "save")
        | ("workflow", "replace")
        | ("workflow", "remove")
        | ("workflow", "run")
        | ("workflow", "cancel") => Some(Permission::Context),
        _ => None,
    }
}

/// 上下文接收权限对应的入口（`onPluginEnter` 拿到 `info`，以及默认输出上下文）。
pub fn requires_context_permission(has_context: bool) -> Option<Permission> {
    if has_context {
        Some(Permission::Context)
    } else {
        None
    }
}

/// 一次授权：插件 id + 内容摘要 + 已批准的能力集合。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    /// 插件 id（清单 `name` 归一化后的值）
    pub plugin: String,
    /// 授权时的内容摘要（sha256 十六进制，见 [`content_digest`]）
    pub digest: String,
    /// 已批准的能力
    pub granted: Vec<Permission>,
    /// Explicit exclusions survive trusted upgrades. None denotes a legacy decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub denied: Option<Vec<Permission>>,
    /// 最近一次确认时间（Unix 秒，仅供展示；不参与判定）
    #[serde(default)]
    pub approved_at: u64,
}

/// 授权表：按插件 id 存一条；内容摘要变化即失效。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantsFile {
    #[serde(default)]
    pub grants: Vec<Grant>,
    /// 用户显式撤销过的插件 id（跨内容摘要保持，直到重新确认；`approve` 会清掉）。
    ///
    /// 单独存一份的原因：撤销必须压过「随附插件默认开放」（spec
    /// 2026-12-26-bundled-plugin-default-grants 行为约定 4）—— 只删记录的话，
    /// 默认开放会在下一次判定里把权限又打开。
    #[serde(default)]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub revoked: Vec<String>,
}

/// 授权判定结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// 已授权，可执行
    Allowed,
    /// 清单没声明这个能力
    Undeclared(Permission),
    /// 声明了但用户没批准
    NotGranted(Permission),
    /// 有授权记录但内容摘要已变（插件被替换 / 升级），需要重新确认
    DigestChanged(Permission),
}

/// 权限页 / CLI 的待审分类；与 [`GrantsFile::verdict_with_default`] 使用同一套记录规则。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantReview {
    /// 按当前记录或随附默认开放直接生效，不需要确认。
    None,
    /// 清单没写 `permissions`。
    Undeclared,
    /// 用户显式撤销过。
    Revoked,
    /// 只有旧摘要的授权记录，当前内容必须重新确认。
    DigestChanged,
    /// 第三方插件已声明但尚未确认。
    NotGranted,
}

impl Verdict {
    pub fn is_allowed(&self) -> bool {
        matches!(self, Verdict::Allowed)
    }

    /// 给插件 / 用户看的拒绝原因（执行端统一用这个字符串）。
    pub fn message(&self, perm: Permission) -> String {
        match self {
            Verdict::Allowed => String::new(),
            Verdict::Undeclared(_) => format!(
                "插件未在清单 permissions 里声明权限 {}（{}），请求已拒绝",
                perm.as_str(),
                perm.describe()
            ),
            Verdict::NotGranted(_) => format!(
                "权限 {}（{}）尚未授权：请在 设置 → 插件 里确认该插件的请求范围",
                perm.as_str(),
                perm.describe()
            ),
            Verdict::DigestChanged(_) => format!(
                "插件内容已变化，权限 {} 需要重新确认：请在 设置 → 插件 里重新授权",
                perm.as_str()
            ),
        }
    }
}

/// 清单声明的权限集合（缺失 = 未声明任何权限 → 旧插件 → 待审）。
pub fn parse_declared(raw: &[String]) -> Result<Vec<Permission>, CoreError> {
    let mut out: Vec<Permission> = Vec::new();
    for item in raw {
        let p = Permission::parse(item)
            .map_err(|e| CoreError::InvalidManifest(format!("permissions: {e}")))?;
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out.sort();
    Ok(out)
}

/// 在保留既有服务范围的前提下提交新版授权；仅显式确认的新增项可以放开。
/// 已撤销的插件不会因更新恢复；返回空集合时调用方不得写入默认开放记录。
pub fn grant_after_update(revoked: bool, previous: &[Permission], declared: &[Permission], confirmed: &[Permission]) -> Result<Vec<Permission>, String> {
    if revoked { return if confirmed.is_empty() { Ok(Vec::new()) } else { Err("已撤销的插件不能经更新恢复授权".into()) }; }
    let kept = previous.iter().copied().filter(|p| declared.contains(p)).collect::<Vec<_>>();
    let missing = declared.iter().copied().filter(|p| !kept.contains(p)).collect::<Vec<_>>();
    let mut approvals = confirmed.to_vec(); approvals.sort(); approvals.dedup();
    if approvals.iter().any(|p| !missing.contains(p)) { return Err("只能确认新版新增且未获授权的范围".into()); }
    let mut out = kept; out.extend(approvals); out.sort(); out.dedup();
    Ok(out)
}

/// 计算插件的「内容摘要」：清单 + 所有源文件的路径与内容，按路径排序后哈希。
///
/// 用途：同 id 但内容变了（升级 / 被替换）就**不继承旧授权**。跳过隐藏文件与
/// `node_modules`，避免无关噪声；读不到的文件按路径占位（不静默忽略）。
pub fn content_digest(root: &std::path::Path) -> String {
    use sha2::{Digest, Sha256};
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > 6 {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for de in rd.flatten() {
            let p = de.path();
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            let Ok(meta) = de.metadata() else { continue };
            if meta.is_dir() {
                stack.push((p, depth + 1));
                continue;
            }
            let rel = p
                .strip_prefix(root)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| p.to_string_lossy().to_string());
            let bytes = std::fs::read(&p).unwrap_or_default();
            files.push((rel, bytes));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut h = Sha256::new();
    for (rel, bytes) in &files {
        h.update(rel.as_bytes());
        h.update([0u8]);
        h.update(&(bytes.len() as u64).to_le_bytes());
        h.update(bytes);
    }
    format!("{:x}", h.finalize())
}

impl GrantsFile {
    /// 载入授权表；文件不存在或解析失败都退化成空表（不阻断启动）。
    pub fn load(path: &std::path::Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str::<GrantsFile>(&t).ok())
            .unwrap_or_default()
    }

    /// Read-modify-write paths must not mistake a damaged authorization file for an empty
    /// one: doing so would erase revocations and other users' decisions on the next save.
    pub fn load_checked(path: &std::path::Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| format!("授权记录损坏，未修改: {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("无法读取授权记录: {e}")),
        }
    }

    /// 落盘（原子替换）。
    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text.as_bytes()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    /// 查某个插件的授权记录（摘要不匹配时视为没有有效授权）。
    pub fn find(&self, plugin: &str, digest: &str) -> Option<&Grant> {
        self.grants
            .iter()
            .find(|g| g.plugin == plugin && g.digest == digest)
    }

    /// 是否存在**摘要过期**的记录（用于区分「从来没授权」与「内容变了要重新确认」）。
    pub fn has_stale(&self, plugin: &str, digest: &str) -> bool {
        self.grants
            .iter()
            .any(|g| g.plugin == plugin && g.digest != digest)
    }

    /// 该插件是否被用户显式撤销过（跨内容摘要保持）。
    pub fn is_revoked(&self, plugin: &str) -> bool {
        self.revoked.iter().any(|p| p == plugin)
    }

    /// 该插件此刻是否正按「随附默认开放」放行，而不只是具有随附身份。
    ///
    /// 仅当随附插件从未留下任何授权/撤销记录时生效；已有记录（含旧摘要）后回到
    /// 按摘要确认的原有规则。撤销、待重新确认或用户确认过的随附插件都不算默认开放。
    pub fn uses_default_grant(&self, plugin: &str, default_open: bool) -> bool {
        default_open
            && !self.is_revoked(plugin)
            && !self.grants.iter().any(|g| g.plugin == plugin)
    }

    /// 展示与判定共用的待审分类。撤销优先于摘要变化；随附插件只有在从未留下记录时免确认。
    pub fn review(
        &self,
        plugin: &str,
        digest: &str,
        declared_present: bool,
        declared: &[Permission],
        default_open: bool,
    ) -> GrantReview {
        if !declared_present {
            GrantReview::Undeclared
        } else if self.is_revoked(plugin) {
            GrantReview::Revoked
        } else if self.uses_default_grant(plugin, default_open) || self.find(plugin, digest).is_some() {
            GrantReview::None
        } else if self.has_stale(plugin, digest) {
            GrantReview::DigestChanged
        } else if !declared.is_empty() {
            GrantReview::NotGranted
        } else {
            GrantReview::None
        }
    }

    /// 判定某个权限是否可用。
    pub fn verdict(
        &self,
        plugin: &str,
        digest: &str,
        declared: &[Permission],
        perm: Permission,
    ) -> Verdict {
        self.verdict_with_default(plugin, digest, declared, perm, false)
    }

    /// 判定某个权限是否可用，`default_open=true` 表示该插件随 efto 附带、默认开放其声明范围。
    ///
    /// 默认开放只补「该 id 从未留下授权记录」那一种情形。用户确认或撤销过（`revoked`）
    /// 后回到原有规则：当前摘要下有记录时按记录（可以只开放子集），
    /// 只有旧摘要的记录时要求重新确认（`DigestChanged`），不能回退到默认开放。
    pub fn verdict_with_default(
        &self,
        plugin: &str,
        digest: &str,
        declared: &[Permission],
        perm: Permission,
        default_open: bool,
    ) -> Verdict {
        if !declared.contains(&perm) {
            return Verdict::Undeclared(perm);
        }
        match self.find(plugin, digest) {
            Some(g) => {
                if g.granted.contains(&perm) {
                    Verdict::Allowed
                } else {
                    Verdict::NotGranted(perm)
                }
            }
            None => {
                if self.uses_default_grant(plugin, default_open) {
                    Verdict::Allowed
                } else if self.has_stale(plugin, digest) {
                    Verdict::DigestChanged(perm)
                } else {
                    Verdict::NotGranted(perm)
                }
            }
        }
    }
    /// Gate an official-managed installed copy. Receipt authorization is only a migration
    /// baseline when no user record exists; an explicit narrower approval or revocation always
    /// wins. A pending new digest is not usable until the new binary confirms its startup.
    pub fn verdict_for_official(
        &self,
        plugin: &str,
        digest: &str,
        declared: &[Permission],
        perm: Permission,
        pending: Option<(&str, &[Permission])>,
        confirmed: Option<(&str, &[Permission], &[Permission])>,
        default_open: bool,
    ) -> Verdict {
        if self.is_revoked(plugin) { return Verdict::NotGranted(perm); }
        if let Some((new_digest, new_declared)) = pending {
            if digest == new_digest {
                return if !new_declared.contains(&perm) { Verdict::Undeclared(perm) } else { Verdict::DigestChanged(perm) };
            }
        }
        if !declared.contains(&perm) { return Verdict::Undeclared(perm); }
        // An explicit record for these bytes is a user decision. An explicitly empty or
        // narrower approval must not fall back to a broader migration baseline.
        if let Some(record) = self.find(plugin, digest) {
            return if record.granted.contains(&perm) { Verdict::Allowed } else { Verdict::NotGranted(perm) };
        }
        let Some((old_digest, old_declared, old_receipt)) = confirmed else {
            return Verdict::DigestChanged(perm);
        };
        if digest != old_digest { return Verdict::DigestChanged(perm); }
        if !old_declared.contains(&perm) { return Verdict::Undeclared(perm); }
        // A record for the transaction's pending new digest may exist after an interrupted
        // confirmation. It must not disable the old version before startup is confirmed.
        // Any other explicit digest, or any stale record without a pending digest, wins.
        let pending_record = pending.is_some_and(|(new_digest, _)| new_digest != digest
            && self.find(plugin, new_digest).is_some());
        if self.has_stale(plugin, digest) && !pending_record { return Verdict::DigestChanged(perm); }
        // Only the confirmed old receipt may supply the migration baseline. This does not
        // bypass default_open=false or an explicit user record, and pending grants never apply.
        if old_receipt.contains(&perm) { Verdict::Allowed }
        else if default_open && self.uses_default_grant(plugin, true) { Verdict::Allowed }
        else { Verdict::NotGranted(perm) }
    }

    /// 记录一次授权（覆盖同 id 的旧记录：换内容就换摘要，旧授权自动失效）。
    pub fn approve(
        &mut self,
        plugin: &str,
        digest: &str,
        granted: &[Permission],
        now: u64,
    ) -> Result<(), String> {
        let mut list = granted.to_vec();
        list.sort();
        list.dedup();
        self.grants.retain(|g| g.plugin != plugin);
        // 重新确认即恢复：清掉撤销标记
        self.revoked.retain(|p| p != plugin);
        self.grants.push(Grant {
            plugin: plugin.to_string(),
            digest: digest.to_string(),
            granted: list,
            denied: None,
            approved_at: now,
        });
        Ok(())
    }

    pub fn approve_scope(&mut self, plugin: &str, digest: &str, declared: &[Permission],
                         granted: &[Permission], now: u64) -> Result<(), String> {
        let mut denied = self.grants.iter().find(|g| g.plugin == plugin)
            .and_then(|g| g.denied.clone()).unwrap_or_default();
        denied.extend(declared.iter().copied().filter(|p| !granted.contains(p)));
        denied.retain(|p| !granted.contains(p));
        denied.sort();
        denied.dedup();
        self.approve(plugin, digest, granted, now)?;
        self.grants.last_mut().unwrap().denied = Some(denied);
        Ok(())
    }

    /// 撤销某个插件的授权（删授权记录 + 留下撤销标记）。返回是否发生变化。
    ///
    /// 撤销标记让「随附插件默认开放」也压不过用户决定：重启、换内容都保持撤销，
    /// 直到用户重新确认（`approve`）。
    pub fn revoke(&mut self, plugin: &str) -> bool {
        let had_record = self.grants.iter().any(|g| g.plugin == plugin);
        self.grants.retain(|g| g.plugin != plugin);
        let newly_revoked = !self.is_revoked(plugin);
        if newly_revoked {
            self.revoked.push(plugin.to_string());
        }
        had_record || newly_revoked
    }

    /// 撤销单个能力（保留其它能力的授权）。返回是否变化。
    pub fn revoke_permission(&mut self, plugin: &str, perm: Permission) -> bool {
        let mut changed = false;
        for g in self.grants.iter_mut() {
            if g.plugin == plugin && g.granted.contains(&perm) {
                if let Some(denied) = &mut g.denied { denied.push(perm); }
                g.granted.retain(|p| *p != perm);
                changed = true;
            }
        }
        changed
    }

    /// 某插件当前有效的授权能力集合（摘要匹配时）。
    pub fn granted_of(&self, plugin: &str, digest: &str) -> Vec<Permission> {
        self.find(plugin, digest)
            .map(|g| g.granted.clone())
            .unwrap_or_default()
    }

    /// 展示与判定用的有效范围：有匹配记录按记录；无任何记录且未被撤销的随附插件
    /// 默认开放声明范围；被撤销、需要重新确认或第三方插件无有效记录时为空。
    pub fn effective_granted(
        &self,
        plugin: &str,
        digest: &str,
        declared: &[Permission],
        default_open: bool,
    ) -> Vec<Permission> {
        self.find(plugin, digest)
            .map(|g| g.granted.clone())
            .unwrap_or_else(|| {
                if self.uses_default_grant(plugin, default_open) {
                    declared.to_vec()
                } else {
                    Vec::new()
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn perms(list: &[&str]) -> Vec<Permission> {
        list.iter().map(|s| Permission::parse(s).unwrap()).collect()
    }

    #[test]
    fn permission_roundtrip_and_unknown_rejected() {
        for p in Permission::all() {
            assert_eq!(Permission::parse(p.as_str()).unwrap(), *p);
        }
        let e = Permission::parse("camera").unwrap_err();
        assert!(e.contains("未知权限"), "{e}");
        assert!(e.contains("network"), "错误应列出允许值: {e}");
        // 清单空数组是合法的（= 不声明任何权限）
        assert!(parse_declared(&[]).unwrap().is_empty());
        let decl = parse_declared(&["network".into(), "NETWORK".into(), "clipboard".into()]).unwrap();
        // 去重且顺序稳定（按枚举声明顺序，不是字母序）
        assert_eq!(decl.len(), 2);
        assert!(decl.contains(&Permission::Network) && decl.contains(&Permission::Clipboard));
    }

    #[test]
    fn capability_map_covers_declared_areas() {
        assert_eq!(permission_for("ai", "chat"), Some(Permission::Network));
        assert_eq!(permission_for("ai", "ocr"), Some(Permission::Network));
        assert_eq!(permission_for("efto", "exec"), Some(Permission::Exec));
        assert_eq!(permission_for("runtime", "run"), Some(Permission::Exec));
        assert_eq!(permission_for("hosts", "save"), Some(Permission::Exec));
        assert_eq!(permission_for("system", "copyText"), Some(Permission::Clipboard));
        assert_eq!(permission_for("system", "pasteText"), Some(Permission::Clipboard));
        assert_eq!(permission_for("shell", "openPath"), Some(Permission::File));
        assert_eq!(permission_for("ui", "showList"), Some(Permission::Ui));
        assert_eq!(permission_for("pipeline", "offer"), Some(Permission::Context));
        assert_eq!(permission_for("pipeline", "take"), Some(Permission::Context));
        // 不需要授权的：自身数据读写、通知
        assert_eq!(permission_for("db", "get"), None);
        assert_eq!(permission_for("notify", "show"), None);
    }

    #[test]
    fn verdict_distinguishes_undeclared_not_granted_and_digest_change() {
        let mut g = GrantsFile::default();
        let digest = "d1";
        let decl = perms(&["network", "clipboard"]);
        // 未声明 → Undeclared
        assert_eq!(
            g.verdict("p", digest, &decl, Permission::Exec),
            Verdict::Undeclared(Permission::Exec)
        );
        // 声明了但没批准 → NotGranted
        assert_eq!(
            g.verdict("p", digest, &decl, Permission::Network),
            Verdict::NotGranted(Permission::Network)
        );
        // 批准 network
        g.approve("p", digest, &perms(&["network"]), 1).unwrap();
        assert!(g.verdict("p", digest, &decl, Permission::Network).is_allowed());
        // clipboard 仍未批准
        assert_eq!(
            g.verdict("p", digest, &decl, Permission::Clipboard),
            Verdict::NotGranted(Permission::Clipboard)
        );
        // 内容变了（摘要不同）→ 不继承旧授权
        assert_eq!(
            g.verdict("p", "d2", &decl, Permission::Network),
            Verdict::DigestChanged(Permission::Network)
        );
        // 撤销后 → NotGranted（记录删了，摘要也不同了）
        assert!(g.revoke("p"));
        assert!(!g.revoke("p"));
        assert_eq!(
            g.verdict("p", digest, &decl, Permission::Network),
            Verdict::NotGranted(Permission::Network)
        );
    }

    #[test]
    fn messages_are_distinct_and_actionable() {
        let a = Verdict::Undeclared(Permission::Network).message(Permission::Network);
        let b = Verdict::NotGranted(Permission::Network).message(Permission::Network);
        let c = Verdict::DigestChanged(Permission::Network).message(Permission::Network);
        assert!(a.contains("未在清单"), "{a}");
        assert!(b.contains("尚未授权"), "{b}");
        assert!(c.contains("重新确认"), "{c}");
        assert_ne!(a, b);
        assert_ne!(b, c);
    }

    #[test]
    fn approve_replaces_old_record_and_revoke_permission_is_narrow() {
        let mut g = GrantsFile::default();
        g.approve("p", "d1", &perms(&["network", "clipboard"]), 10).unwrap();
        assert_eq!(
            g.granted_of("p", "d1"),
            vec![Permission::Network, Permission::Clipboard]
        );
        // 换内容重新批准：旧记录被替换，旧摘要查不到
        g.approve("p", "d2", &perms(&["network"]), 20).unwrap();
        assert!(g.find("p", "d1").is_none());
        assert_eq!(g.granted_of("p", "d2"), vec![Permission::Network]);
        assert!(g.has_stale("p", "d1"), "旧摘要应被识别为过期");
        // 撤销单个能力：保留其它
        assert!(g.revoke_permission("p", Permission::Network));
        assert!(g.granted_of("p", "d2").is_empty());
        assert!(!g.revoke_permission("p", Permission::Network));
    }

    #[test]
    fn digest_changes_with_content_and_ignores_hidden_and_node_modules() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("efto-plugin.json"), b"{\"name\":\"p\"}").unwrap();
        std::fs::write(root.join("main.ts"), b"const a = 1;").unwrap();
        let d1 = content_digest(root);
        assert_eq!(d1, content_digest(root), "内容不变时摘要稳定");
        assert_eq!(d1.len(), 64, "sha256 十六进制");
        // 内容变化 → 摘要变化（同 id 不继承旧授权）
        std::fs::write(root.join("main.ts"), b"const a = 2;").unwrap();
        let d2 = content_digest(root);
        assert_ne!(d1, d2);
        // 新增源文件 → 变化
        std::fs::write(root.join("util.ts"), b"export const x = 1;").unwrap();
        let d3 = content_digest(root);
        assert_ne!(d2, d3);
        // 隐藏文件 / node_modules 不参与
        std::fs::write(root.join(".DS_Store"), b"noise").unwrap();
        std::fs::create_dir_all(root.join("node_modules")).unwrap();
        std::fs::write(root.join("node_modules/x.js"), b"noise").unwrap();
        assert_eq!(d3, content_digest(root));
    }

    #[test]
    fn grants_file_roundtrips_through_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("grants.json");
        let mut g = GrantsFile::default();
        g.approve("p", "d1", &perms(&["exec", "network"]), 123).unwrap();
        g.save(&path).unwrap();
        let loaded = GrantsFile::load(&path);
        assert_eq!(loaded, g);
        // 解析失败退化成空表（不阻断启动）
        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(GrantsFile::load(&path), GrantsFile::default());
        // 文件不存在同样是空表
        assert_eq!(
            GrantsFile::load(&dir.path().join("nope.json")),
            GrantsFile::default()
        );
    }

    /// 随附插件默认开放（spec 2026-12-26-bundled-plugin-default-grants）：
    /// 无记录时声明范围直接放行；未声明仍 Undeclared；撤销保持撤销；重新确认后恢复。
    #[test]
    fn bundled_default_open_yields_to_revoke_and_stays_off_after_content_change() {
        let decl = perms(&["clipboard", "file"]);
        let mut g = GrantsFile::default();
        // 1) 没有记录 → 随附默认开放声明范围
        assert_eq!(
            g.verdict_with_default("markdown", "d1", &decl, Permission::File, true),
            Verdict::Allowed
        );
        // 2) 未声明能力仍然 Undeclared（默认开放只覆盖声明过的范围）
        assert_eq!(
            g.verdict_with_default("markdown", "d1", &decl, Permission::Exec, true),
            Verdict::Undeclared(Permission::Exec)
        );
        // 3) 第三方插件（default_open=false）没有默认开放
        assert_eq!(
            g.verdict_with_default("third", "d1", &decl, Permission::File, false),
            Verdict::NotGranted(Permission::File)
        );
        // 4) 撤销：即使默认开放也拒绝，且换内容后仍保持撤销
        assert!(g.revoke("markdown"));
        assert_eq!(
            g.verdict_with_default("markdown", "d1", &decl, Permission::File, true),
            Verdict::NotGranted(Permission::File)
        );
        assert_eq!(
            g.verdict_with_default("markdown", "d2", &decl, Permission::File, true),
            Verdict::NotGranted(Permission::File)
        );
        assert!(g.revoked.contains(&"markdown".to_string()));
        // 5) 重新确认后恢复，撤销标记被清掉
        g.approve("markdown", "d2", &perms(&["clipboard"]), 1).unwrap();
        assert!(!g.is_revoked("markdown"));
        assert!(g
            .verdict_with_default("markdown", "d2", &decl, Permission::Clipboard, true)
            .is_allowed());
        // 用户只确认了子集：没确认的 file 仍然拒绝（记录优先于默认开放）
        assert_eq!(
            g.verdict_with_default("markdown", "d2", &decl, Permission::File, true),
            Verdict::NotGranted(Permission::File)
        );
        // 6) 展示口径：无记录时随附默认开放声明范围，撤销后为空
        let empty = GrantsFile::default();
        assert_eq!(
            empty.effective_granted("markdown", "d1", &decl, true),
            decl
        );
        assert!(empty.effective_granted("third", "d1", &decl, false).is_empty());
        assert!(g.effective_granted("markdown", "d2", &decl, true) == perms(&["clipboard"]));
    }

    #[test]
    fn bundled_plugin_stale_user_grant_requires_reconfirmation_instead_of_default_open() {
        let decl = perms(&["clipboard", "file"]);
        let mut g = GrantsFile::default();
        // 用户确认过的随附插件：升级后旧摘要不再生效，也不能回退到默认开放。
        g.approve("markdown", "d1", &decl, 1).unwrap();
        for perm in &decl {
            assert_eq!(
                g.verdict_with_default("markdown", "d2", &decl, *perm, true),
                Verdict::DigestChanged(*perm)
            );
        }
        assert!(g.effective_granted("markdown", "d2", &decl, true).is_empty());
        // 第三方插件保持原有规则。
        assert_eq!(
            g.verdict_with_default("markdown", "d2", &decl, Permission::File, false),
            Verdict::DigestChanged(Permission::File)
        );
        // 用户以新摘要重新确认后，仍按确认的子集执行，不由默认开放补齐。
        g.approve("markdown", "d2", &perms(&["clipboard"]), 2).unwrap();
        assert_eq!(
            g.verdict_with_default("markdown", "d2", &decl, Permission::Clipboard, true),
            Verdict::Allowed
        );
        assert_eq!(
            g.verdict_with_default("markdown", "d2", &decl, Permission::File, true),
            Verdict::NotGranted(Permission::File)
        );
        // 撤销后换内容也保持拒绝，不能借默认开放重新放行。
        g.revoke("markdown");
        assert_eq!(
            g.verdict_with_default("markdown", "d3", &decl, Permission::Clipboard, true),
            Verdict::NotGranted(Permission::Clipboard)
        );
        assert!(g.effective_granted("markdown", "d3", &decl, true).is_empty());
        // 从未留下记录的随附插件仍直接开放。
        assert_eq!(
            GrantsFile::default().verdict_with_default("markdown", "d1", &decl, Permission::File, true),
            Verdict::Allowed
        );
    }
    #[test]
    fn pending_switch_is_bound_to_both_exact_digests() {
        let old = perms(&["clipboard", "file"]);
        let new = perms(&["clipboard", "network"]);
        let mut g = GrantsFile::default();
        g.approve("p", "new-digest", &perms(&["clipboard"]), 2).unwrap();
        let gate = |file: &GrantsFile, d: &str, decl: &[Permission], perm, pending, confirmed| file.verdict_for_official("p", d, decl, perm, pending, confirmed, false);
        let pd = Some(("new-digest", new.as_slice()));
        let old_receipt = Some(("old-digest", old.as_slice(), old.as_slice()));
        assert_eq!(gate(&g, "new-digest", &new, Permission::Clipboard, pd, old_receipt), Verdict::DigestChanged(Permission::Clipboard));
        assert_eq!(gate(&g, "new-digest", &new, Permission::Exec, pd, old_receipt), Verdict::Undeclared(Permission::Exec));
        // 新版确认前，磁盘上的旧版摘要仍可使用既有范围。
        assert!(gate(&g, "old-digest", &old, Permission::File, pd, old_receipt).is_allowed());
        assert_eq!(gate(&g, "old-digest", &old, Permission::Context, pd, old_receipt), Verdict::Undeclared(Permission::Context));
        // 既不是待确认的新版也不是确认的旧版：不借用默认或其它摘要的授权。
        assert_eq!(gate(&g, "edited", &new, Permission::Clipboard, pd, old_receipt), Verdict::DigestChanged(Permission::Clipboard));
        // 确认之后旧版不能继续用已经不再授予的 file。
        let new_receipt = Some(("new-digest", new.as_slice(), &[Permission::Clipboard][..]));
        assert_eq!(gate(&g, "old-digest", &old, Permission::File, None, new_receipt), Verdict::DigestChanged(Permission::File));
        // 收据仅是迁移基线：明确的空记录不能被它扩大；撤销后也不能。
        g.approve("p", "old-digest", &[], 3).unwrap();
        assert_eq!(gate(&g, "old-digest", &old, Permission::File, None, old_receipt), Verdict::NotGranted(Permission::File));
        g.revoke("p");
        assert_eq!(gate(&g, "old-digest", &old, Permission::File, None, old_receipt), Verdict::NotGranted(Permission::File));
    }
    #[test] fn update_grant_preserved_subset_and_new_capability_confirmation() {
        let old = perms(&["clipboard", "file"]);
        let new = perms(&["clipboard", "network"]);
        assert_eq!(grant_after_update(false, &old, &new, &[]).unwrap(), perms(&["clipboard"]));
        assert_eq!(grant_after_update(false, &old, &new, &perms(&["network"])).unwrap(), perms(&["network", "clipboard"]));
        assert!(grant_after_update(false, &old, &new, &perms(&["file"])).is_err());
        assert!(grant_after_update(true, &old, &new, &perms(&["network"])).is_err());
        assert!(grant_after_update(true, &old, &new, &[]).unwrap().is_empty());
    }
}
