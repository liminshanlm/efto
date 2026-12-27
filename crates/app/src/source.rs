//! 插件来源与手动更新（spec 2026-12-26-plugin-distribution）的宿主侧。
//!
//! 模型与校验在 `efto_core::plugins::distribution`（纯逻辑、可单测）；这里负责：
//! - 源配置与安装记录的落盘（`~/.efto/plugin-sources.json` / `plugin-installs.json`）；
//! - 「检查更新」：**只有用户显式点检查**才会发请求（默认零请求）；HTTPS + 验签 + 摘要；
//! - 「确认更新」：暂存区校验 → 备份旧版 → 切换 → 失败恢复旧版（**不覆盖用户数据**）；
//! - 本地导入也记录来源类型与摘要。
//!
//! **不做后台自动安装**（spec 明确非目标）：没有任何定时器调这里。

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use efto_core::plugins::distribution::{
    base64_decode, check_source_url, evaluate_update, verify_index_signature, IndexEntry,
    InstallLedger, InstallRecord, InstallSource, PendingUpdate, SourceConfig, SourceIndex,
    UpdateError,
};

use crate::state::Shared;

/// 源配置文件路径。
pub fn sources_path() -> PathBuf {
    efto_core::fsutil::data_root().join("plugin-sources.json")
}

/// 安装记录文件路径。
pub fn installs_path() -> PathBuf {
    efto_core::fsutil::data_root().join("plugin-installs.json")
}

/// 载入源配置（缺省 = 没有任何源 → 零请求）。
pub fn load_sources() -> SourceConfig {
    std::fs::read_to_string(sources_path())
        .ok()
        .and_then(|t| serde_json::from_str::<SourceConfig>(&t).ok())
        .unwrap_or_default()
}

/// 保存源配置（校验每个 URL 必须是 https）。
pub fn save_sources(cfg: &SourceConfig) -> Result<(), String> {
    for s in &cfg.sources {
        check_source_url(&s.url).map_err(|e| e.message())?;
    }
    let path = sources_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let text = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text.as_bytes()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

pub fn load_ledger() -> InstallLedger {
    std::fs::read_to_string(installs_path())
        .ok()
        .and_then(|t| serde_json::from_str::<InstallLedger>(&t).ok())
        .unwrap_or_default()
}

pub fn save_ledger(ledger: &InstallLedger) -> Result<(), String> {
    let path = installs_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let text = serde_json::to_string_pretty(ledger).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text.as_bytes()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

/// 记录一次**本地**导入（来源类型 + 摘要），供离线查看与后续更新判定。
pub fn record_local_install(plugin: &str, version: &str, root: &Path, source_path: &str) {
    let digest = efto_core::plugins::grants::content_digest(root);
    let mut ledger = load_ledger();
    let prev = ledger.find(plugin).map(|r| r.version.clone());
    ledger.upsert(InstallRecord {
        plugin: plugin.to_string(),
        version: version.to_string(),
        digest,
        source: InstallSource::Local {
            path: source_path.to_string(),
        },
        previous_version: prev,
        installed_at: unix_now(),
    });
    if let Err(e) = save_ledger(&ledger) {
        tracing::warn!("安装记录落盘失败: {e}");
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// «检查更新» 的结果（给设置页展示：ID / 版本 / 来源 / 变更 / 权限差异）。
pub fn check_updates(data: &Shared) -> Result<Value, String> {
    let cfg = load_sources();
    if !cfg.has_enabled() {
        // 默认关闭远程访问：不发任何请求
        return Err(UpdateError::NoSource.message());
    }
    let mut updates: Vec<PendingUpdate> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    for src in cfg.enabled_sources() {
        match fetch_index(src) {
            Ok(index) => {
                for entry in &index.plugins {
                    let installed = {
                        let reg = data.registry.read();
                        reg.plugins()
                            .iter()
                            .find(|d| d.id().eq_ignore_ascii_case(&entry.id))
                            .map(|d| {
                                (
                                    d.manifest.version.clone(),
                                    d.root.clone(),
                                    d.manifest
                                        .permissions
                                        .iter()
                                        .map(|p| p.as_str().to_string())
                                        .collect::<Vec<String>>(),
                                    d.manifest.accepts.iter().map(|a| a.as_str().to_string()).collect::<Vec<String>>(),
                                )
                            })
                    };
                    let ledger = load_ledger();
                    let known_origin = ledger.find(&entry.id).is_some();
                    let (installed_version, installed_digest, current_perms) = match &installed {
                        Some((v, root, perms, _)) => (
                            Some(v.clone()),
                            Some(efto_core::plugins::grants::content_digest(root)),
                            perms.clone(),
                        ),
                        None => (None, None, Vec::new()),
                    };
                    match evaluate_update(
                        entry,
                        installed_version.as_deref(),
                        installed_digest.as_deref(),
                        &current_perms,
                        known_origin,
                    ) {
                        Ok(Some(p)) => updates.push(p),
                        Ok(None) => {} // 已是最新
                        Err(e) => errors.push(format!("{}: {}", entry.id, e.message())),
                    }
                }
            }
            Err(e) => errors.push(e),
        }
    }
    Ok(json!({
        "updates": updates,
        "errors": errors,
        "sources": cfg.sources.iter().filter(|s| s.enabled).map(|s| s.url.clone()).collect::<Vec<_>>(),
    }))
}

/// 拉取并验签一份索引（HTTPS + Ed25519）。
fn fetch_index(src: &efto_core::plugins::distribution::RemoteSource) -> Result<SourceIndex, String> {
    check_source_url(&src.url).map_err(|e| e.message())?;
    let body = http_get(&src.url)?;
    // 索引与签名同目录：`index.json` + `index.sig`（签名是索引原文的 Ed25519 签名，base64）
    let sig_url = format!("{}.sig", src.url.trim_end_matches(".json"));
    let sig_text = http_get(&sig_url)?;
    verify_index_signature(body.as_bytes(), sig_text.trim(), &src.public_key)
        .map_err(|e: UpdateError| e.message())?;
    serde_json::from_str::<SourceIndex>(&body)
        .map_err(|e| UpdateError::Malformed(format!("索引解析失败: {e}")).message())
}

/// 极简 HTTPS GET（用 ureq；只在用户显式检查更新时调用）。
fn http_get(url: &str) -> Result<String, String> {
    let resp = ureq::get(url)
        .timeout(std::time::Duration::from_secs(20))
        .call()
        .map_err(|e| format!("请求失败 {url}: {e}"))?;
    if resp.status() != 200 {
        return Err(format!("请求失败 {url}: HTTP {}", resp.status()));
    }
    resp.into_string().map_err(|e| format!("读取响应失败: {e}"))
}

/// 执行一次**已确认**的更新：下载 → 校验摘要 → 暂存区检查 → 备份旧版 → 切换。
///
/// 任何一步失败都**不替换**并保留旧版本（失败恢复旧包，不覆盖用户数据）。
pub fn apply_update(data: &Shared, plugin_id: &str) -> Result<Value, String> {
    let cfg = load_sources();
    if !cfg.has_enabled() {
        return Err(UpdateError::NoSource.message());
    }
    let id = plugin_id.trim();
    // 在已启用的源里找这一条最新的版本
    let mut picked: Option<(String, IndexEntry)> = None;
    for src in cfg.enabled_sources() {
        let index = fetch_index(src).map_err(|e| e)?;
        if let Some(entry) = index.plugins.iter().find(|e| e.id == id) {
            picked = Some((src.url.clone(), entry.clone()));
            break;
        }
    }
    let Some((_source_url, entry)) = picked else {
        return Err(format!("源里没有插件 {id}"));
    };
    // 与「检查更新」同一条评估：降级、同版本被替换、来路不明、新增权限未批准都在这里拒绝。
    // 之前 `apply_update` 直接下载切换，绕过了 `evaluate_update` 的四类拒绝（审查缺口）。
    let (installed_version, installed_digest, current_perms) = {
        let reg = data.registry.read();
        match reg
            .plugins()
            .iter()
            .find(|d| d.id().eq_ignore_ascii_case(&entry.id))
        {
            Some(d) => (
                Some(d.manifest.version.clone()),
                Some(efto_core::plugins::grants::content_digest(&d.root)),
                d.manifest
                    .permissions
                    .iter()
                    .map(|p| p.as_str().to_string())
                    .collect::<Vec<String>>(),
            ),
            None => (None, None, Vec::new()),
        }
    };
    let known_origin = load_ledger().find(&entry.id).is_some();
    match evaluate_update(
        &entry,
        installed_version.as_deref(),
        installed_digest.as_deref(),
        &current_perms,
        known_origin,
    ) {
        Ok(Some(_)) => {}
        Ok(None) => {
            return Err(format!("插件 {id} 已是最新版本 {}（未替换）", entry.version));
        }
        Err(e) => return Err(e.message()),
    }
    // 下载包 + 校验摘要
    let bytes = download_bytes(&entry.url)?;
    let got = sha256_hex(&bytes);
    if got != entry.sha256 {
        return Err(UpdateError::DigestMismatch {
            want: entry.sha256.clone(),
            got,
        }
        .message());
    }
    // 暂存目录：解压 + 清单检查（复用 import 的安全解包 —— 路径越界会被拒绝）
    // 目录名用 sanitize_key 兜过：来源索引里的 id / version 不能带路径分隔符拼进路径。
    let safe_id = efto_core::fsutil::sanitize_key(id);
    let safe_ver = efto_core::fsutil::sanitize_key(&entry.version);
    let staging = efto_core::fsutil::data_root()
        .join("plugin-staging")
        .join(format!("{safe_id}-{safe_ver}"));
    if staging.exists() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    std::fs::create_dir_all(&staging).map_err(|e| format!("建暂存目录失败: {e}"))?;
    let zip_path = staging.join("package.zip");
    std::fs::write(&zip_path, &bytes).map_err(|e| format!("写暂存包失败: {e}"))?;
    let staged_root = staging.join("unpacked");
    std::fs::create_dir_all(&staged_root).map_err(|e| format!("建暂存解包目录失败: {e}"))?;
    efto_core::plugins::import_path(&zip_path, &staged_root)
        .map_err(|e| format!("暂存校验失败（未替换）：{e}"))?;
    // 找到解包后的插件根
    let inner = staged_root.join(efto_core::fsutil::sanitize_key(id));
    if !inner.join(efto_core::plugins::NATIVE_MANIFEST).is_file() {
        return Err("暂存区里找不到该插件的清单（未替换）".into());
    }
    let desc = efto_core::plugins::manifest::load_descriptor(&inner)
        .map_err(|e| format!("暂存清单无效（未替换）：{e}"))?;
    if !desc.problems.is_empty() {
        return Err(format!("暂存清单有问题（未替换）：{}", desc.problems.join("；")));
    }
    if desc.manifest.version != entry.version {
        return Err(format!(
            "清单版本 {} 与源声明 {} 不一致（未替换）",
            desc.manifest.version, entry.version
        ));
    }
    // 目标目录与备份
    let target = efto_core::fsutil::data_root()
        .join("plugins")
        .join(&safe_id);
    let backup = efto_core::fsutil::data_root()
        .join("plugin-backup")
        .join(format!("{safe_id}-previous"));
    if backup.exists() {
        let _ = std::fs::remove_dir_all(&backup);
    }
    let had_old = switch_with_backup(&inner, &target, &backup)?;
    // 记录来源与版本
    let digest = efto_core::plugins::grants::content_digest(&target);
    let mut ledger = load_ledger();
    let prev = ledger.find(id).map(|r| r.version.clone());
    ledger.upsert(InstallRecord {
        plugin: id.to_string(),
        version: desc.manifest.version.clone(),
        digest,
        source: InstallSource::Remote {
            url: entry.url.clone(),
        },
        previous_version: prev,
        installed_at: unix_now(),
    });
    if let Err(e) = save_ledger(&ledger) {
        tracing::warn!("安装记录落盘失败: {e}");
    }
    crate::update_apply::drop_managed_receipt(id);
    data.reload_plugins();
    Ok(json!({
        "ok": true,
        "plugin": id,
        "version": desc.manifest.version,
        "backup": if had_old { Some(backup.to_string_lossy().to_string()) } else { None },
    }))
}

fn download_bytes(url: &str) -> Result<Vec<u8>, String> {
    check_source_url(url).map_err(|e| e.message())?;
    let resp = ureq::get(url)
        .timeout(std::time::Duration::from_secs(60))
        .call()
        .map_err(|e| format!("下载失败 {url}: {e}"))?;
    if resp.status() != 200 {
        return Err(format!("下载失败 {url}: HTTP {}", resp.status()));
    }
    let mut buf: Vec<u8> = Vec::new();
    use std::io::Read;
    resp.into_reader()
        .take(64 * 1024 * 1024)
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取下载内容失败: {e}"))?;
    Ok(buf)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    efto_core::plugins::distribution::sha256_hex(bytes)
}

fn copy_dir(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("建目录失败: {e}"))?;
    for entry in std::fs::read_dir(src).map_err(|e| format!("读目录失败: {e}"))?.flatten() {
        let p = entry.path();
        let name = entry.file_name();
        let target = dst.join(&name);
        if p.is_dir() {
            copy_dir(&p, &target)?;
        } else {
            std::fs::copy(&p, &target).map_err(|e| format!("复制失败: {e}"))?;
        }
    }
    Ok(())
}

/// 切换：备份旧版 → 换上新内容；失败恢复旧版（返回「原来是否有旧版」）。
///
/// 抽成纯函数便于单测「切换失败后旧版仍可用」（验收 3）。
pub fn switch_with_backup(staged: &Path, target: &Path, backup: &Path) -> Result<bool, String> {
    let had_old = target.exists();
    if backup.exists() {
        let _ = std::fs::remove_dir_all(backup);
    }
    if had_old {
        std::fs::create_dir_all(backup.parent().unwrap_or(backup))
            .map_err(|e| format!("建备份目录失败: {e}"))?;
        copy_dir(target, backup).map_err(|e| format!("备份旧版失败（未替换）：{e}"))?;
        std::fs::remove_dir_all(target).map_err(|e| format!("移除旧版失败: {e}"))?;
    }
    if let Err(e) = copy_dir(staged, target) {
        if had_old {
            let _ = std::fs::remove_dir_all(target);
            let _ = copy_dir(backup, target);
        }
        return Err(format!("切换失败，已恢复旧版：{e}"));
    }
    Ok(had_old)
}

/// 已安装来源（离线也能看）：把安装记录与当前插件对照，标出"记录已失效"的项。
pub fn installed_sources(data: &Shared) -> Value {
    let ledger = load_ledger();
    let reg = data.registry.read();
    let mut rows: Vec<Value> = Vec::new();
    for p in reg.plugins().iter() {
        let id = p.id();
        let rec = ledger.find(&id);
        let digest_now = efto_core::plugins::grants::content_digest(&p.root);
        rows.push(json!({
            "plugin": id,
            "version": p.manifest.version,
            "source": rec.map(|r| serde_json::to_value(&r.source).unwrap_or(Value::Null)).unwrap_or(Value::Null),
            "source_label": rec.map(|r| r.source.label()).unwrap_or("未记录"),
            "installed_at": rec.map(|r| r.installed_at).unwrap_or(0),
            "previous_version": rec.and_then(|r| r.previous_version.clone()),
            "digest_matches": rec.map(|r| r.digest == digest_now).unwrap_or(false),
        }));
    }
    rows.sort_by(|a, b| a["plugin"].as_str().unwrap_or("").cmp(b["plugin"].as_str().unwrap_or("")));
    json!({ "plugins": rows, "sources": load_sources().sources })
}

/// 让 `base64_decode` 的可达性测试用得上（避免 dead_code 警告）。
#[allow(dead_code)]
pub fn decode_sig(raw: &str) -> Result<Vec<u8>, String> {
    base64_decode(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    struct NullHost;
    impl efto_jsrt::Host for NullHost {
        fn call(&self, _: &str, _: &str, _: &str, _: &[Value]) -> Result<Value, String> {
            Ok(Value::Null)
        }
        fn call_async(&self, _: &str, _: &str, _: &str, _: &[Value], _: efto_jsrt::ReplyTo, _: u64) {}
        fn send_to_ui(&self, _: &str, _: &str, _: &Value) {}
    }

    fn shared() -> Arc<crate::state::AppData> {
        Arc::new(crate::state::AppData::new(Arc::new(NullHost)))
    }

    /// 验收 1：默认零目录请求。
    #[test]
    fn default_has_no_sources_and_check_refuses_without_any_request() {
        // 备份/还原真实的源配置文件
        let path = sources_path();
        let backup = std::fs::read(&path).ok();
        let _ = std::fs::remove_file(&path);
        let data = shared();
        let e = check_updates(&data).unwrap_err();
        assert!(e.contains("没有启用的插件源"), "{e}");
        // 没有启用的源时，apply_update 也直接拒绝（不尝试下载）
        let e2 = apply_update(&data, "anything").unwrap_err();
        assert!(e2.contains("没有启用的插件源"), "{e2}");
        // 还原
        match backup {
            Some(b) => {
                let _ = std::fs::write(&path, b);
            }
            None => {
                let _ = std::fs::remove_file(&path);
            }
        }
    }

    /// 源配置：http 源被拒绝保存；https 源可保存（默认 enabled=false）。
    #[test]
    fn sources_must_be_https_and_default_disabled() {
        let path = sources_path();
        let backup = std::fs::read(&path).ok();
        let cfg = SourceConfig {
            sources: vec![efto_core::plugins::distribution::RemoteSource {
                url: "http://example.com/i.json".into(),
                public_key: "k".into(),
                enabled: true,
            }],
        };
        let e = save_sources(&cfg).unwrap_err();
        assert!(e.contains("https"), "{e}");
        let ok = SourceConfig {
            sources: vec![efto_core::plugins::distribution::RemoteSource {
                url: "https://example.com/i.json".into(),
                public_key: "k".into(),
                enabled: false,
            }],
        };
        save_sources(&ok).unwrap();
        let loaded = load_sources();
        assert_eq!(loaded.sources.len(), 1);
        assert!(!loaded.sources[0].enabled, "默认不启用");
        assert!(!loaded.has_enabled());
        let _ = std::fs::remove_file(&path);
        if let Some(b) = backup {
            let _ = std::fs::write(&path, b);
        }
    }

    /// 验收 3：安装记录落盘后离线可查看已安装来源。
    #[test]
    fn local_install_is_recorded_and_listed_offline() {
        let path = installs_path();
        let backup = std::fs::read(&path).ok();
        let _ = std::fs::remove_file(&path);
        let data = shared();
        record_local_install("demo", "1.0.0", Path::new("C:/nonexistent"), "C:/nonexistent");
        let rows = installed_sources(&data);
        assert!(rows["plugins"].is_array());
        let ledger = load_ledger();
        let rec = ledger.find("demo").expect("本地导入应记录来源");
        assert_eq!(rec.version, "1.0.0");
        assert_eq!(rec.source.label(), "本地");
        // 还原
        let _ = std::fs::remove_file(&path);
        if let Some(b) = backup {
            let _ = std::fs::write(&path, b);
        }
    }

    #[test]
    fn digest_helper_matches_known_value() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    /// 验收 3：切换失败后旧版仍可运行（恢复旧包），成功时旧版进备份。
    #[test]
    fn switch_failure_restores_the_old_version() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("plugins").join("demo");
        let backup = dir.path().join("backup").join("demo-previous");
        let staged = dir.path().join("staged");
        // 旧版
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("main.js"), b"old-version").unwrap();
        std::fs::write(target.join("efto-plugin.json"), b"{\"name\":\"demo\"}").unwrap();
        // 正常切换
        std::fs::create_dir_all(&staged).unwrap();
        std::fs::write(staged.join("main.js"), b"new-version").unwrap();
        std::fs::write(staged.join("efto-plugin.json"), b"{\"name\":\"demo\"}").unwrap();
        let had_old = switch_with_backup(&staged, &target, &backup).unwrap();
        assert!(had_old);
        assert_eq!(std::fs::read(target.join("main.js")).unwrap(), b"new-version");
        assert_eq!(
            std::fs::read(backup.join("main.js")).unwrap(),
            b"old-version",
            "上一版本应保留在备份里"
        );
        // 失败的切换（暂存源不存在 → copy_dir 失败）：旧版（当前版本）必须恢复
        let missing = dir.path().join("does-not-exist");
        let e = switch_with_backup(&missing, &target, &backup).unwrap_err();
        assert!(e.contains("恢复旧版"), "{e}");
        assert_eq!(
            std::fs::read(target.join("main.js")).unwrap(),
            b"new-version",
            "切换失败后旧版必须仍可用"
        );
        assert_eq!(
            std::fs::read(target.join("efto-plugin.json")).unwrap(),
            b"{\"name\":\"demo\"}",
            "清单也在"
        );
    }

    /// 全新安装（没有旧版）也能走 switch。
    #[test]
    fn switch_without_previous_version_creates_target() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("plugins").join("fresh");
        let backup = dir.path().join("backup").join("fresh-previous");
        let staged = dir.path().join("staged");
        std::fs::create_dir_all(&staged).unwrap();
        std::fs::write(staged.join("main.js"), b"fresh").unwrap();
        let had_old = switch_with_backup(&staged, &target, &backup).unwrap();
        assert!(!had_old);
        assert_eq!(std::fs::read(target.join("main.js")).unwrap(), b"fresh");
        assert!(!backup.exists(), "没有旧版就不产生备份目录");
    }
}
