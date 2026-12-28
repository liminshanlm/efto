//! Official updates: local provenance, explicit downloads and signed release inspection.
//! No network or payload execution happens in setup. All writes to live plugins happen in update_apply.
use std::{collections::{BTreeMap, BTreeSet}, fs, io::{Read, Write}, path::{Component, Path, PathBuf}};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use efto_core::updates::*;

pub const RELEASES_API: &str = "https://api.github.com/repos/liminshanlm/efto/releases?per_page=10";

pub fn availability() -> Value {
    let mut notes: Vec<String> = Vec::new();
    if !cfg!(all(windows, target_arch = "x86_64")) { notes.push("当前平台暂不支持应用更新".into()); }
    if !cfg!(feature = "official-update") { notes.push("此构建未包含更新协调器，不能安装更新".into()); }
    match configured_keys() {
        Ok(k) if k.is_empty() => notes.push("未配置更新签名公钥，更新功能未启用".into()),
        Err(e) => notes.push(e),
        _ => {}
    }
    json!({"supported": notes.is_empty(), "notes": notes})
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginGrant { pub digest: String, pub declared: Vec<String>, pub granted: Vec<String>, #[serde(default)] pub approved_at: u64 }
impl PluginGrant {
    pub fn declared_enums(&self) -> Vec<efto_core::plugins::Permission> {
        self.declared.iter().filter_map(|p| efto_core::plugins::Permission::parse(p).ok()).collect()
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginReceipt {
    pub id: String, pub version: String, pub digest: String,
    pub installed_path: String,
    pub catalog_path: String, pub catalog_digest: String,
    #[serde(default)] pub approved: Option<PluginGrant>,
    #[serde(default)] pub pending_grant: Option<PluginGrant>,
    #[serde(default)] pub owned: Vec<String>,
    /// 官方安装清单中的普通文件；用户数据与运行期缓存不在其中。
    #[serde(default)] pub files: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Offer {
    pub id: String, pub version: String, pub digest: String,
    pub installed_path: PathBuf, pub catalog_path: PathBuf,
    pub managed: bool, pub eligible: bool, pub reason: String,
    pub granted: Vec<String>, pub declared: Vec<String>, pub revoked: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StagedAsset { pub asset: Asset, pub path: String }
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RebootPlan { pub token: String, pub mode: String, pub parent_pid: u32,
    #[serde(default)] pub parent_created: Option<u64>,
    #[serde(default)] pub parent_version: String, #[serde(default)] pub installed_version: String,
    #[serde(default)] pub deferred: bool, pub switched: bool, pub rolled_back: bool,
    #[serde(default)] pub attempted: bool,
    #[serde(default)] pub assets: Vec<String>,
    #[serde(default)] pub items: Vec<AppliedPlugin>, #[serde(default)] pub applications: Vec<AppliedApp> }
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedPlugin { #[serde(default)] pub originals: BTreeMap<String, Option<String>>, pub id: String, pub version: String, #[serde(default)] pub before_version: String, pub target: PathBuf, pub backup: PathBuf,
    #[serde(default)] pub owned: Vec<String>, #[serde(default)] pub created: bool,
    #[serde(default)] pub files: Vec<String>, #[serde(default)] pub before_files: Vec<String>,
    #[serde(default)] pub before_owned: Vec<String>,
    #[serde(default)] pub status: String,
    pub before: Option<PluginGrant>, pub after: Option<PluginGrant> }
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedApp { #[serde(default)] pub originals: BTreeMap<String, Option<String>>, pub kind: String, pub target: PathBuf, pub backup: PathBuf, #[serde(default)] pub owned: Vec<String>, #[serde(default)] pub restored: Vec<String>, #[serde(default)] pub status: String }
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateState {
    #[serde(default)] pub check_enabled: bool,
    #[serde(default)] pub trusted: Vec<TrustedKey>,
    #[serde(default)] pub checked_at: u64,
    #[serde(default)] pub last_error: Option<String>,
    #[serde(default)] pub signed_manifest: String,
    #[serde(default)] pub signatures: String,
    #[serde(default)] pub signing_keys: Vec<TrustedKey>,
    #[serde(default)] pub available: Option<Manifest>,
    #[serde(default)] pub staged: Vec<StagedAsset>,
    #[serde(default)] pub approved_assets: Vec<String>,
    #[serde(default)] pub permissions: BTreeMap<String, PluginGrant>,
    #[serde(default)] pub previous_trees: BTreeMap<String,String>,
    #[serde(default)] pub staged_trees: BTreeMap<String,String>,
    #[serde(default)] pub verified_trees: BTreeMap<String,String>,
    #[serde(default)] pub receipts: Vec<PluginReceipt>,
    #[serde(default)] pub offers: Vec<Offer>,
    #[serde(default)] pub skipped: Vec<String>,
    #[serde(default)] pub last_result: Option<String>,
    #[serde(default)] pub reboot: Option<RebootPlan>,
    #[serde(default)] pub previous_version: Option<String>,
    #[serde(default)] pub backup_complete: bool,
    #[serde(default)] pub installed_mode: String,
    #[serde(default)] pub install_target: String,
    #[serde(default)] pub installed_version: String,
    #[serde(default)] pub rollback_ready: Option<RebootPlan>,
    #[serde(default)] pub last_commit: Option<RebootPlan>,
    #[serde(default)] pub seeded: Vec<String>,
    #[serde(default)] pub onboarded: bool,
}

pub fn root() -> PathBuf { efto_core::fsutil::data_root().join("official-update") }
fn state_file(root: &Path) -> PathBuf { root.join("state.json") }
pub fn read_state(root: &Path) -> Result<UpdateState, String> {
    let p = state_file(root);
    if !p.exists() { return Ok(UpdateState::default()); }
    let text = fs::read_to_string(&p).map_err(|e| format!("读取更新状态失败: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("更新状态损坏，未修改: {e}"))
}
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("状态路径无效")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let tmp = parent.join(format!(".tmp-{}-{}", std::process::id(), path.file_name().and_then(|s| s.to_str()).unwrap_or("update")));
    fs::write(&tmp, data).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide = |p: &Path| p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
        let (from, to) = (wide(&tmp), wide(path));
        // Atomic replacement of the existing state; unlike rename on Windows this never leaves a gap.
        let ok = unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileExW(from.as_ptr(), to.as_ptr(), 0x1 | 0x8) };
        if ok == 0 { let e = std::io::Error::last_os_error(); let _ = fs::remove_file(&tmp); return Err(format!("提交状态失败: {e}")); }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        if let Err(first) = fs::rename(&tmp, path) { let _ = fs::remove_file(&tmp); return Err(format!("提交状态失败: {first}")); }
        Ok(())
    }
}
pub fn save_state(root: &Path, state: &UpdateState) -> Result<(), String> {
    write_atomic(&state_file(root), &serde_json::to_vec_pretty(state).map_err(|e| e.to_string())?)
}
pub fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }
pub fn new_token() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    format!("{}-{}-{}", now(), std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed))
}
pub fn deletion_allowed(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root).ok().is_some_and(|p| {
        p.components().any(|c| matches!(c, Component::Normal(_)))
            && p.components().all(|c| matches!(c, Component::Normal(_)))
            && !fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink())
            && !fs::symlink_metadata(root).is_ok_and(|m| m.is_symlink())
    })
}
fn sorted(mut v: Vec<String>) -> Vec<String> { v.sort(); v.dedup(); v }


/// Verify staged inputs again immediately before the helper switches live files.
pub fn check_approved(state: &UpdateState) -> Result<(), String> {
    let m = state.available.as_ref().ok_or("没有已验证的更新计划")?;
    let verified = verify_manifest(state.signed_manifest.as_bytes(), state.signatures.as_bytes(), &state.signing_keys)?;
    if verified.trusted != keys_for(state)? || verified.manifest.version != m.version ||
        m.assets.iter().any(|a| !verified.manifest.assets.contains(a)) {
        return Err("更新计划与原始签名清单不一致，请重新检查".into());
    }
    let plan = state.reboot.as_ref().ok_or("没有已确认的重启计划")?;
    if plan.mode == "rollback" { return if state.rollback_ready.is_some() { Ok(()) } else { Err("没有完整的程序备份".into()) }; }
    if plan.token.is_empty() || plan.switched { return Err("事务没有有效标识或已提交".into()); }
    if plan.assets.is_empty() { return Err("计划未冻结任何更新资产".into()); }
    if state.staged.len() != plan.assets.len() { return Err("暂存文件集合与冻结计划不一致，请重新确认".into()); }
    let mut any = false;
    for s in &state.staged {
        let a = &s.asset;
        if !plan.assets.contains(&a.name) { return Err(format!("暂存内容不在已确认的计划中: {}", a.name)); }
        if a.kind == "app" && a.format != plan.mode { return Err("暂存产物形态与安装计划不一致".into()); }
        if !state.approved_assets.contains(&a.name) { return Err(format!("{} 尚未确认", a.name)); }
        validate_asset(a, &m.version)?;
        let md = fs::symlink_metadata(&s.path).map_err(|e| format!("暂存文件消失: {e}"))?;
        if !md.is_file() || md.len() != a.size || sha256_file(Path::new(&s.path))? != a.sha256 { return Err("暂存文件被修改或损坏".into()); }
        any = true;
    }
    if any { Ok(()) } else { Err("没有已确认的更新资产".into()) }
}

static UPDATE_SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// Serializes GUI actions and the detached helper across processes. Windows uses an exclusive
/// byte-range lock; the OS releases it when a process exits. No stale-lock deletion or PID guessing.
pub struct UpdateLock { _serial: std::sync::MutexGuard<'static, ()>, _file: fs::File, unlink: Option<PathBuf> }
impl Drop for UpdateLock {
    fn drop(&mut self) {
        #[cfg(not(windows))]
        if let Some(p) = self.unlink.take() { let _ = fs::remove_file(p); }
    }
}
pub fn update_lock(root: &Path) -> Result<UpdateLock, String> {
    let serial = UPDATE_SERIAL.lock().map_err(|_| "更新锁状态异常".to_string())?;
    fs::create_dir_all(root).map_err(|e| format!("无法创建更新状态目录: {e}"))?;
    let path = root.join("update.lock");
    #[cfg(windows)] {
        use std::os::windows::fs::OpenOptionsExt;
        for attempt in 0..100u32 {
            match fs::OpenOptions::new().read(true).write(true).create(true).share_mode(0).open(&path) {
                Ok(file) => return Ok(UpdateLock { _serial: serial, _file: file, unlink: None }),
                Err(e) if e.raw_os_error() == Some(32) && attempt < 99 => std::thread::sleep(std::time::Duration::from_millis(100)),
                Err(e) if e.raw_os_error() == Some(32) => return Err("另一个更新操作仍在进行，请稍后重试".into()),
                Err(e) => return Err(format!("无法取得更新事务锁: {e}")),
            }
        }
        Err("无法取得更新事务锁".into())
    }
    #[cfg(not(windows))]
    {
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => Ok(UpdateLock { _serial: serial, _file: file, unlink: Some(path) }),
            Err(e) => Err(format!("无法取得更新事务锁: {e}")),
        }
    }
}
pub struct Service { pub root: PathBuf, pub current: String }
pub struct Guard(UpdateLock);
impl Service {
    pub fn new(current: &str) -> Self { Self { root: root(), current: current.to_string() } }
    fn enter(&self) -> Result<Guard, String> {
        update_lock(&self.root).map(Guard)
    }
}

fn get_inner(agent: &ureq::Agent, url: &str, cap: u64, depth: usize, out: Option<&mut dyn Write>) -> Result<Vec<u8>, String> {
    if depth > 4 { return Err("重定向过多".into()); }
    let resp = agent.get(url).set("Accept", "application/vnd.github+json, application/octet-stream").call().map_err(|e| format!("网络请求失败: {e}"))?;
    let status = resp.status();
    let allow_redirect = |next: &str| -> bool {
        allowed_download_url(url) && allowed_download_url(next)
    };
    if (300..400).contains(&status) {
        let loc = resp.header("Location").ok_or("重定向缺少 Location")?;
        let next = url::Url::parse(url).and_then(|u| u.join(loc)).map_err(|_| "重定向地址无效")?;
        let next: String = next.into();
        if !allow_redirect(&next) { return Err("更新请求被重定向到未受信地址".into()); }
        return get_inner(agent, &next, cap, depth + 1, out);
    }
    if status != 200 { return Err(format!("HTTP {status}")); }
    if resp.header("Content-Length").and_then(|s| s.trim().parse::<u64>().ok()).is_some_and(|n| n > cap) { return Err("响应超过大小上限".into()); }
    if let Some(w) = out {
        let copied = std::io::copy(&mut resp.into_reader().take(cap + 1), w).map_err(|e| format!("下载中断: {e}"))?;
        if copied > cap { return Err("响应超过大小上限".into()); }
        Ok(Vec::new())
    } else {
        let mut bytes = Vec::new();
        resp.into_reader().take(cap + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > cap { return Err("响应超过大小上限".into()); }
        Ok(bytes)
    }
}
fn agent() -> Result<ureq::Agent, String> {
    let tls = ureq::native_tls::TlsConnector::new().map_err(|e| format!("初始化 TLS 失败: {e}"))?;
    Ok(ureq::AgentBuilder::new().tls_connector(std::sync::Arc::new(tls)).timeout_connect(std::time::Duration::from_secs(8))
        .timeout_read(std::time::Duration::from_secs(30)).redirects(0)
        .user_agent(concat!("efto/", env!("CARGO_PKG_VERSION"))).build())
}
fn get_bytes(url: &str, cap: u64) -> Result<Vec<u8>, String> { get_inner(&agent()?, url, cap, 0, None) }
fn download_to(url: &str, path: &Path, cap: u64) -> Result<(), String> {
    if let Some(p) = path.parent() { fs::create_dir_all(p).map_err(|e| e.to_string())?; }
    let mut f = fs::File::create(path).map_err(|e| e.to_string())?;
    let r = get_inner(&agent()?, url, cap, 0, Some(&mut f));
    if let Err(e) = r { drop(f); let _ = fs::remove_file(path); return Err(e); }
    f.flush().map_err(|e| e.to_string())
}

fn keys_for(st: &UpdateState) -> Result<Vec<TrustedKey>, String> { configured_or_saved(&st.trusted) }

/// Only an explicit check or opt-in startup task enters here. A failed check never reports current.
pub(super) fn select_updates(st: &mut UpdateState, mut m: Manifest, current: &str, mode: &str) {
    m.assets.retain(|a| {
        if a.kind == "app" {
            return a.format == mode && is_newer(&a.version, current) == Some(true);
        }
        st.offers.iter().any(|o| o.id == a.id && o.eligible && !o.revoked
            && is_newer(&a.version, &o.version) == Some(true)
            && st.receipts.iter().any(|r| r.id == o.id && r.digest == o.digest && r.version == o.version))
    });
    st.staged.retain(|s| m.assets.contains(&s.asset) && sha256_file(Path::new(&s.path)).ok().as_ref() == Some(&s.asset.sha256));
    st.approved_assets.retain(|n| st.staged.iter().any(|s| &s.asset.name == n));
    st.permissions.retain(|id,g| st.staged.iter().any(|s| &s.asset.id == id && s.asset.content_sha256 == g.digest));
    st.available = (!m.assets.is_empty()).then_some(m);
}

pub fn check(service: &Service, current: &str, _automatic: bool) -> Result<Value, String> {
    if !cfg!(all(windows, target_arch = "x86_64")) { return Err("当前平台暂不支持应用更新".into()); }
    if !cfg!(feature = "official-update") { return Err("此构建未包含更新协调器，仅正式发布包可更新".into()); }
    let _guard = service.enter()?;
    let mut st = read_state(&service.root)?;
    let keys = keys_for(&st)?;
    if st.reboot.is_some() { return Err("已有待应用或恢复的计划，请先处理".into()); }
    let result = (|| -> Result<bool, String> {
        let list = get_bytes(RELEASES_API, 1024 * 1024)?;
        let releases: Vec<Value> = serde_json::from_slice(&list).map_err(|e| format!("Release 响应无效: {e}"))?;
        let mut selected: Option<String> = None;
        for r in releases {
            if r.get("draft").and_then(Value::as_bool) != Some(false) || r.get("prerelease").and_then(Value::as_bool) != Some(false) { continue; }
            if let Some(v) = r.get("tag_name").and_then(Value::as_str).and_then(|s| s.strip_prefix('v')) {
                if is_stable(v) && selected.as_deref().is_none_or(|old| efto_core::plugins::distribution::parse_version(v) > efto_core::plugins::distribution::parse_version(old)) { selected = Some(v.to_string()); }
            }
        }
        let version = selected.ok_or("官方响应中没有稳定 Release")?;
        let tag = format!("v{version}");
        let raw = get_bytes(&format!("https://github.com/{REPO}/releases/download/{tag}/efto-update.json"), MAX_MANIFEST_BYTES)?;
        let sig = get_bytes(&format!("https://github.com/{REPO}/releases/download/{tag}/efto-update.json.sig"), MAX_SIGNATURES_BYTES)?;
        let verified = verify_manifest(&raw, &sig, &keys)?;
        if verified.manifest.tag != tag { return Err("Release 与签名清单不一致".into()); }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let (mode, _) = crate::update_apply::install_receipt(exe.parent().ok_or("无法定位程序目录")?, current)?;
        let newer = is_newer(&version, current).ok_or("版本无效")?;
        if newer && !verified.manifest.assets.iter().any(|a| a.kind == "app" && a.format == mode) {
            return Err("缺少当前安装形态的应用更新包".into());
        }
        st.signed_manifest = String::from_utf8(raw).map_err(|e| e.to_string())?;
        st.signatures = String::from_utf8(sig).map_err(|e| e.to_string())?;
        st.signing_keys = keys;
        st.trusted = verified.trusted; st.checked_at = now(); st.last_error = None;
        select_updates(&mut st, verified.manifest, current, &mode);
        st.last_result = Some(if st.available.is_none() { "应用和可更新的官方插件均已是最新".into() }
            else if newer { format!("发现新版本 {version}，确认后才下载") }
            else { "发现官方插件更新".into() });
        Ok(st.available.is_some())
    })();
    match &result {
        Ok(_) => {}
        Err(e) => { st.last_error = Some(format!("检查失败: {e}")); }
    }
    save_state(&service.root, &st)?;
    if result.is_ok() { Ok(snapshot(&service.root, current)?) } else { result.map(|_| Value::Null) }
}

fn temp_dir(root: &Path, label: &str) -> Result<PathBuf, String> {
    let p = root.join("inspect").join(format!("{label}-{}-{}", std::process::id(), now()));
    let _ = fs::remove_dir_all(&p); fs::create_dir_all(&p).map_err(|e| e.to_string())?; Ok(p)
}

fn inspect_plugin(path: &Path, a: &Asset, scratch: &Path) -> Result<Value, String> {
    let _ = fs::remove_dir_all(scratch); fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
    let result = (|| -> Result<Value, String> {
        extract_zip(path, scratch, MAX_PLUGIN_BYTES)?;
        let d = efto_core::plugins::load_descriptor(&scratch.to_path_buf()).map_err(|e| format!("包内清单无效: {e}"))?;
        if !d.problems.is_empty() || d.host_incompatible { return Err(format!("包内清单不兼容: {}", d.problems.join("；"))); }
        if d.manifest.name != a.id || d.manifest.version != a.version { return Err("包内插件 ID/版本与签名清单不一致".into()); }
        let mut declared: Vec<String> = d.manifest.permissions.iter().map(|p| p.as_str().to_string()).collect(); declared.sort();
        if declared != sorted(a.permissions.clone()) { return Err("包内权限声明与签名清单不一致".into()); }
        let digest = efto_core::plugins::grants::content_digest(scratch);
        if digest != a.content_sha256 { return Err("插件解包内容摘要与签名清单不一致".into()); }
        Ok(json!({"ok":true,"kind":"plugin","id":a.id,"digest":digest,"declared":declared}))
    })();
    let _ = fs::remove_dir_all(scratch);
    result
}

/// Check signatures, size, type, version and archive metadata without executing payloads.
pub fn inspect_asset(service_root: &Path, path: &Path, a: &Asset, version: &str) -> Result<Value, String> {
    validate_asset(a, version)?;
    let md = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !md.is_file() || md.len() != a.size || sha256_file(path)? != a.sha256 { return Err("大小或摘要不符".into()); }
    if a.kind == "plugin" { return inspect_plugin(path, a, &temp_dir(service_root, "plugin")?); }
    match a.format.as_str() {
        "nsis" => { let mut f = fs::File::open(path).map_err(|e| e.to_string())?; let mut h=[0u8;2]; f.read_exact(&mut h).map_err(|e| e.to_string())?; if &h != b"MZ" { return Err("不是 Windows 安装程序".into()); } }
        "portable-zip" => {
            let t = temp_dir(service_root, "portable")?;
            let result = (|| -> Result<(), String> {
                extract_zip(path, &t, MAX_APP_BYTES)?;
                for n in ["efto.exe", "efto-cli.exe"] { if fs::symlink_metadata(t.join(n)).map(|m| !m.is_file() || m.is_symlink()).unwrap_or(true) { return Err(format!("便携包缺少普通文件 {n}")); } }
                let r: Value = serde_json::from_slice(&fs::read(t.join(".efto-updater-receipt.json")).map_err(|_| "便携包缺少安装凭证".to_string())?).map_err(|_| "便携包安装凭证损坏".to_string())?;
                if r["format"].as_str() != Some("portable-zip") || r["scope"].as_str() != Some("portable") || r["version"].as_str() != Some(a.version.as_str()) || r["sha256"].as_str().map(|s| s.to_ascii_lowercase()) != Some(sha256_file(&t.join("efto.exe"))?) { return Err("便携包安装凭证与内容不符".into()); }
                Ok(())
            })();
            let _ = fs::remove_dir_all(&t); result?;
        }
        _ => return Err("不支持的安装形态".into()),
    }
    Ok(json!({"ok":true,"kind":a.kind}))
}

fn find_asset<'a>(st: &'a UpdateState, name: &str) -> Result<(&'a Manifest, &'a Asset), String> {
    let m = st.available.as_ref().ok_or("没有已验证的更新计划")?;
    let a = m.assets.iter().find(|a| a.name == name).ok_or("该资产不在当前签名清单中")?;
    validate_asset(a, &m.version)?;
    Ok((m, a))
}

/// Only genuinely new declarations get the default. A previously excluded capability
/// stays excluded, even if an intermediate version removed the declaration.
fn upgrade_scope(offer:&Offer, declared:&[String], grants:&efto_core::plugins::GrantsFile)->Result<Vec<String>,String>{
    if offer.revoked || grants.is_revoked(&offer.id){return Err("授权已撤销，保留旧版".into());}
    let record=grants.grants.iter().find(|g|g.plugin==offer.id);
    if record.is_some_and(|g|g.digest!=offer.digest && g.denied.is_none() && !offer.declared.iter().all(|p|g.granted.iter().any(|v|v.as_str()==p))){
        return Err("旧授权范围无法核对，请先复核插件权限".into());
    }
    let mut scope=Vec::new();
    for raw in declared{
        let p=efto_core::plugins::Permission::parse(raw)?;
        let allowed=if let Some(g)=record{
            !g.denied.as_ref().is_some_and(|v|v.contains(&p))
                && (g.denied.is_some()||!offer.declared.contains(raw)||g.granted.contains(&p))
        }else{!offer.declared.contains(raw)||offer.granted.contains(raw)};
        if allowed{scope.push(raw.clone());}
    }
    Ok(sorted(scope))
}

pub fn approve_asset(service: &Service, name: &str, permissions: Option<&[String]>) -> Result<Value, String> {
    let _guard = service.enter()?;
    let mut st = read_state(&service.root)?;
    if st.reboot.is_some() { return Err("已有待应用的更新计划".into()); }
    let a = find_asset(&st, name)?.1.clone();
    if a.kind == "plugin" {
        let rec = st.receipts.iter().find(|r| r.id == a.id).ok_or_else(|| format!("{} 不是已确认的官方受管插件，只可下载核验", a.id))?;
        let offer = st.offers.iter().find(|o| o.id == a.id).ok_or("缺少当前插件来源记录")?;
        if !offer.eligible || Path::new(&rec.installed_path) != offer.installed_path || rec.digest != offer.digest || is_newer(&a.version, &rec.version) != Some(true) { return Err("当前官方插件记录不匹配，请重新打开设置或检查更新".into()); }
        let declared = sorted(a.permissions.clone());
        if permissions.unwrap_or_default().iter().any(|p| !declared.contains(p)) {
            return Err("新版未声明该权限".into());
        }
        let grants=efto_core::plugins::GrantsFile::load_checked(&efto_core::fsutil::data_root().join("plugin-grants.json"))?;
        let final_granted=upgrade_scope(offer,&declared,&grants)?;
        let plugin_id = a.id.clone();
        let digest = a.content_sha256.clone();
        st.permissions.insert(plugin_id, PluginGrant { digest, declared, granted: final_granted, approved_at: now() });
    }
    if !st.approved_assets.contains(&a.name) { st.approved_assets.push(a.name.clone()); }
    save_state(&service.root, &st)?;
    snapshot(&service.root, &service.current)
}

pub(super) fn validate_selection(st: &UpdateState, a: &Asset) -> Result<(), String> {
    if a.kind != "plugin" { return Ok(()); }
    let rec = st.receipts.iter().find(|r| r.id == a.id).ok_or("不是受管官方插件")?;
    let offer = st.offers.iter().find(|o| o.id == a.id).ok_or("当前来源未确认")?;
    if !offer.eligible || rec.digest != offer.digest || Path::new(&rec.installed_path) != offer.installed_path { return Err("安装目录、版本或内容摘要与已确认记录不一致，请重新检查".into()); }
    if is_newer(&a.version, &rec.version) != Some(true) { return Err("更新包版本不高于已安装版本".into()); }
    let approved = st.permissions.get(&a.id).ok_or("尚未确认此插件的授权范围")?;
    if approved.digest != a.content_sha256 { return Err("确认记录与本次验签清单不一致，请重新确认".into()); }
    let grants=efto_core::plugins::GrantsFile::load_checked(&efto_core::fsutil::data_root().join("plugin-grants.json"))?;
    if approved.declared!=sorted(a.permissions.clone()) || approved.granted!=upgrade_scope(offer,&a.permissions,&grants)?{
        return Err("授权范围已变化，请重新检查更新".into());
    }
    Ok(())
}

pub(super) fn merge_staged(st: &mut UpdateState, staged: Vec<StagedAsset>) {
    for item in staged {
        st.staged.retain(|old| old.asset.name != item.asset.name);
        st.staged.push(item);
    }
}

/// Download only assets already approved. Reuse an intact staged file; never redownload on check.
pub fn stage(service: &Service, names: &[String], _existing: &BTreeMap<String, Vec<String>>) -> Result<Value, String> {
    let _guard = service.enter()?;
    let mut st = read_state(&service.root)?;
    let m = st.available.clone().ok_or("没有已验证的更新计划")?;
    if st.reboot.is_some() { return Err("已有待应用的更新计划".into()); }
    let mut staged = Vec::new(); let mut errors = Vec::new();
    for a in m.assets.iter().filter(|a| names.contains(&a.name)) {
        if !st.approved_assets.contains(&a.name) { errors.push(format!("{}: 尚未确认", a.name)); continue; }
        let r = (|| -> Result<StagedAsset, String> {
            validate_asset(a, &m.version)?;
            validate_selection(&st, a)?;
            let dir = service.root.join("downloads");
            let target = dir.join(&a.name);
            if st.staged.iter().find(|s| s.asset.name == a.name && s.asset.sha256 == a.sha256).is_some_and(|s| inspect_asset(&service.root, Path::new(&s.path), a, &m.version).is_ok()) {
                return Ok(StagedAsset { asset: a.clone(), path: target.to_string_lossy().into_owned() });
            }
            download_to(&a.url, &target, a.size)?;
            if let Err(e) = inspect_asset(&service.root, &target, a, &m.version) { let _ = fs::remove_file(&target); return Err(e); }
            Ok(StagedAsset { asset: a.clone(), path: target.to_string_lossy().into_owned() })
        })();
        match r { Ok(s) => staged.push(s), Err(e) => { if a.kind == "plugin" { st.approved_assets.retain(|n| n != &a.name); } errors.push(format!("{}: {e}", a.name)); } }
    }
    if staged.is_empty() { if errors.is_empty() { return Err("没有选中的可下载资产".into()); } st.last_error = Some(errors.join("；")); save_state(&service.root, &st)?; return Err(st.last_error.clone().unwrap()); }
    merge_staged(&mut st, staged);
    st.last_error = if errors.is_empty() { None } else { Some(errors.join("；")) };
    st.last_result = Some(format!("已验证暂存 {} 个文件", st.staged.len()));
    save_state(&service.root, &st)?;
    snapshot(&service.root, &service.current)
}

/// Called before plugin discovery on startup. Move the already-bundled installed set into the
/// managed directory once. Never reinstall an absent plugin or adopt a user copy, import or symlink.
pub fn seed_official_plugins(root: &Path, bundled: Option<&Path>, data_root: &Path) -> Result<(), String> {
    let _guard = update_lock(root)?;
    let Some(catalog) = bundled else { return Ok(()); };
    if fs::symlink_metadata(catalog).map(|m| m.is_symlink() || !m.is_dir()).unwrap_or(true) { return Ok(()); }
    let mut st = read_state(root)?;
    let registry = efto_core::plugins::PluginRegistry::discover(&[catalog.to_path_buf()]);
    if registry.plugins().is_empty() { return Ok(()); }
    let origin = crate::source::load_ledger();
    let user_root = data_root.join("plugins");
    let grants = efto_core::plugins::grants::GrantsFile::load_checked(&data_root.join("plugin-grants.json"))?;
    for p in registry.plugins() {
        let id = p.id();
        // Only the set that was bundled at onboarding can become an installed offer.
        // Packages newly introduced by a later application installer are not installed implicitly.
        if st.onboarded && !st.seeded.iter().any(|s| s == &id) { continue; }
        if st.seeded.iter().any(|s| s == &id) { continue; }
        if origin.find(&id).is_some_and(|r| matches!(r.source, efto_core::plugins::distribution::InstallSource::Local{..}|efto_core::plugins::distribution::InstallSource::Remote{..})) {
            st.seeded.push(id.clone());
            continue;
        }
        let target = user_root.join(&id);
        if target.exists() || fs::symlink_metadata(&target).is_ok() {
            // Never adopt a pre-existing user copy. Record the decision so later starts do not retry it.
            st.seeded.push(id.clone());
            continue;
        }
        let digest = efto_core::plugins::grants::content_digest(&p.root);
        let tmp = root.join("seed").join(&id);
        let _ = fs::remove_dir_all(&tmp); fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let result = (|| -> Result<(), String> {
            for rel in list_files(&p.root)? {
                let src = p.root.join(&rel);
                if fs::symlink_metadata(&src).map(|m| !m.is_file() || m.is_symlink()).unwrap_or(true) { return Err("官方目录包含非普通文件".into()); }
                let dst = tmp.join(&rel); fs::create_dir_all(dst.parent().unwrap()).map_err(|e| e.to_string())?; fs::copy(src, dst).map_err(|e| e.to_string())?;
            }
            if efto_core::plugins::grants::content_digest(&tmp) != digest { return Err("官方目录复制后摘要变化".into()); }
            fs::create_dir_all(&user_root).map_err(|e| e.to_string())?;
            fs::rename(&tmp, &target).map_err(|e| format!("迁入受管目录失败: {e}"))
        })();
        let _ = fs::remove_dir_all(&tmp);
        if let Err(e) = result { st.last_error = Some(format!("{id}: {e}")); continue; }
        st.seeded.push(id.clone());
        let declared = sorted(p.manifest.permissions.iter().map(|x| x.as_str().to_string()).collect());
        let granted = if grants.is_revoked(&id) { vec![] } else { sorted(grants.effective_granted(&id, &digest, &p.manifest.permissions, true).iter().map(|x| x.as_str().to_string()).collect()) };
        st.receipts.retain(|r| r.id != id);
        let installed_files = list_files(&target).unwrap_or_default();
        st.receipts.push(PluginReceipt { id, version: p.manifest.version.clone(), digest: digest.clone(), installed_path: target.to_string_lossy().into(),
            catalog_path: p.root.to_string_lossy().into(), catalog_digest: digest.clone(), approved: Some(PluginGrant { digest, declared, granted, approved_at: 0 }), pending_grant: None, owned: vec![], files: installed_files });
    }
    st.onboarded = true;
    save_state(root, &st)
}

fn list_files(root: &Path) -> Result<Vec<String>, String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), String> {
        for e in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let e = e.map_err(|e| e.to_string())?;
            if e.file_type().map_err(|e| e.to_string())?.is_symlink() { return Err("目录内含符号链接".into()); }
            let p = e.path();
            if p.is_dir() { walk(root, &p, out)?; } else if p.is_file() { out.push(p.strip_prefix(root).map_err(|_| "路径越界")?.to_string_lossy().replace('\\', "/")); } else { return Err("目录内含特殊文件".into()); }
        }
        Ok(())
    }
    let mut out = Vec::new(); walk(root, root, &mut out)?; out.sort(); Ok(out)
}

/// Reclassify actual installed files. File bytes, loaded directory and separate-source ledger all matter.
pub fn refresh_receipts(service: &Service, installed: &[(String, String, PathBuf, Vec<String>)]) -> Result<(), String> {
    let _guard = service.enter()?;
    let mut st = read_state(&service.root)?;
    let catalog = efto_core::config::Settings::bundled_plugin_dir().map(|p| efto_core::plugins::PluginRegistry::discover(&[p]));
    let user_root = efto_core::fsutil::data_root().join("plugins");
    let origin = crate::source::load_ledger();
    let grant_file = efto_core::plugins::grants::GrantsFile::load_checked(&efto_core::fsutil::data_root().join("plugin-grants.json"))?;
    let mut next = Vec::new(); let mut offers = Vec::new();
    for (id, version, path, perms) in installed {
        let official = catalog.as_ref().and_then(|r| r.get(id));
        let prev = st.receipts.iter().find(|r| r.id == *id);
        if official.is_none() && prev.is_none() { continue; }
        if fs::symlink_metadata(path).map(|m| m.is_symlink() || !m.is_dir()).unwrap_or(true) { continue; }
        let digest = efto_core::plugins::grants::content_digest(path);
        // PluginRegistry stores canonical paths (including the Windows verbatim prefix).
        // Keep receipts in the original user-root form so the helper can check each junction.
        let expected = user_root.join(id);
        let under_user = !crate::update_apply::is_link(&user_root) && !crate::update_apply::is_link(&expected)
            && expected.canonicalize().is_ok_and(|dir| dir == *path);
        let path = if under_user { &expected } else { path };
        let path_s = path.to_string_lossy().to_string();
        let separate = origin.find(id).is_some_and(|r| matches!(r.source, efto_core::plugins::distribution::InstallSource::Local{..}|efto_core::plugins::distribution::InstallSource::Remote{..}));
        let exact_prev = prev.is_some_and(|r| Path::new(&r.installed_path) == path && r.digest == digest);
        let pending_after: Option<PluginGrant> = prev.and_then(|r| r.pending_grant.clone()).filter(|g| g.digest == digest);
        let eligible = under_user && !separate && (exact_prev || pending_after.is_some());
        let declared = sorted(perms.clone());
        let revoked = grant_file.is_revoked(id);
        let existing_grant = prev.and_then(|r| r.approved.clone()).filter(|g| g.digest == digest && exact_prev);
        let declared_enums: Vec<efto_core::plugins::Permission> = perms.iter().map_while(|p| efto_core::plugins::Permission::parse(p).ok()).collect();
        let effective = sorted(grant_file.effective_granted(id, &digest, &declared_enums, true).iter().map(|p| p.as_str().to_string()).collect());
        // Use the actual installed declarations, not the updated catalog (catalog may be overwritten by installer).
        let mut active = existing_grant.unwrap_or(PluginGrant { digest: digest.clone(), declared: declared.clone(), granted: if revoked { vec![] } else { effective }, approved_at: 0 });
        if revoked || grant_file.find(id,&digest).is_some(){
            active.granted=sorted(grant_file.effective_granted(id,&digest,&declared_enums,false).iter().map(|p|p.as_str().to_string()).collect());
        }
        let reason = if eligible { String::new() } else if separate { "由用户单独安装；应用更新不接管".into() } else if !under_user { "实际加载的不是受管用户目录中的插件；仅提示".into() } else { "内容或来源与官方记录不一致".into() };
        offers.push(Offer { id: id.clone(), version: version.clone(), digest: digest.clone(), installed_path: path.clone(),
            catalog_path: official.map(|d| d.root.clone()).unwrap_or_else(|| prev.map(|r| PathBuf::from(&r.catalog_path)).unwrap_or_else(|| path.clone())), managed: exact_prev, eligible, reason, granted: active.granted.clone(), declared: declared.clone(), revoked });
        if !eligible { continue; }
        let same_placement = prev.is_some_and(|r| Path::new(&r.installed_path) == path);
        let mut rec = PluginReceipt { id: id.clone(), version: version.clone(), digest: digest.clone(), installed_path: path_s,
            catalog_path: official.map(|d| d.root.to_string_lossy().into()).unwrap_or_else(|| prev.map(|r| r.catalog_path.clone()).unwrap_or_default()),
            catalog_digest: official.map(|d| efto_core::plugins::grants::content_digest(&d.root)).unwrap_or_default(),
            approved: Some(active), pending_grant: None, owned: prev.filter(|r| same_placement).map(|r| r.owned.clone()).unwrap_or_default(),
            files: prev.filter(|r| same_placement).map(|r| r.files.clone()).unwrap_or_default() };
        if let Some(old) = prev.filter(|r| same_placement && r.digest != digest && pending_after.is_some()) {
            // A switched plugin awaiting first startup acknowledgement keeps its previous
            // confirmed receipt separately from the explicitly approved pending grant.
            rec.version = old.version.clone(); rec.digest = old.digest.clone(); rec.approved = old.approved.clone();
            rec.pending_grant = pending_after;
        }
        next.push(rec);
    }
    // Preserve an existing receipt while its plugin is temporarily disabled and not loaded.
    for old in &st.receipts {
        if !installed.iter().any(|(id,..)| id == &old.id) && fs::symlink_metadata(&old.installed_path).map(|m| m.is_dir() && !m.is_symlink()).unwrap_or(false) && efto_core::plugins::grants::content_digest(Path::new(&old.installed_path)) == old.digest {
            next.push(old.clone());
        }
    }
    st.receipts = next; st.offers = offers;
    save_state(&service.root, &st)
}

/// GUI confirms only after its windows, runtime and pump are initialized.
pub fn acknowledge_started(root: &Path, current: &str) -> bool {
    if let Ok(st) = read_state(root) {
        if let Some(plan) = st.reboot.as_ref().filter(|p| p.switched && p.mode != "rollback" && p.installed_version == current) {
            if let Err(e) = write_atomic(&root.join(format!("ack-{}", plan.token)), current.as_bytes()) {
                tracing::warn!("更新启动确认写入失败: {e}");
            } else { return confirm_started(root, current); }
        }
    }
    false
}

/// Commit authorizations and receipts only after the new GUI has initialized. Verify actual
/// installed bytes first, then persist grants (one atomic file), then the journal receipt.
/// If the state write fails, the pending receipt keeps the new capabilities unusable and the
/// next startup can retry without broadening explicit records or restoring revocations.
pub fn confirm_started(root: &Path, current: &str) -> bool {
    let Ok(_guard) = update_lock(root) else { return false; };
    let Ok(mut st) = read_state(root) else { return false; };
    let Some(plan) = st.reboot.clone() else { return false; };
    if !(plan.switched && plan.mode != "rollback" && plan.installed_version == current
        && fs::read(root.join(format!("ack-{}", plan.token))).ok().as_deref() == Some(current.as_bytes())) { return false; }
    let fail = |st: &mut UpdateState, message: String| -> bool {
        st.last_error = Some(message);
        if let Err(e) = save_state(root, st) { tracing::warn!("更新确认错误未能落盘: {e}"); }
        false
    };
    let data_root = efto_core::fsutil::data_root();
    for app in &plan.applications {
        if crate::update_apply::actual_exe_version(&app.target).as_deref() != Some(current)
            {
            return fail(&mut st, "安装后的程序凭证或字节与提交记录不符；未确认，可使用回退".into());
        }
    }
    let mut final_items = plan.items.clone();
    let mut checked = Vec::new();
    for (index, p) in plan.items.iter().enumerate() {
        let (Some(_before), Some(after)) = (&p.before, &p.after) else { return fail(&mut st, format!("{} 缺少确认所需的授权记录", p.id)); };
        let meta = fs::symlink_metadata(&p.target);
        let descriptor = efto_core::plugins::load_descriptor(&p.target).ok();
        let digest = efto_core::plugins::grants::content_digest(&p.target);
        let mut declared: Vec<String> = descriptor.as_ref().map(|d| d.manifest.permissions.iter().map(|p| p.as_str().to_string()).collect()).unwrap_or_default();
        declared.sort(); declared.dedup();
        let tree_matches=st.staged_trees.get(&p.id).is_some_and(|expected|
            crate::plugin_tree::checksum(&p.target).is_ok_and(|actual|&actual==expected));
        let exact = tree_matches && meta.as_ref().map(|m| m.is_dir() && !m.is_symlink()).unwrap_or(false) && digest == after.digest
            && declared == after.declared && p.target == data_root.join("plugins").join(&p.id)
            && descriptor.as_ref().is_some_and(|d| d.problems.is_empty() && !d.host_incompatible && d.manifest.name == p.id && d.manifest.version == p.version);
        if !exact {
            // A confirmation error belongs to that plugin. Runtime permission gates still
            // reject the new bytes; application startup is not rolled into a retry loop.
            if let Some(receipt) = st.receipts.iter_mut().find(|r| r.id == p.id) { receipt.pending_grant = None; }
            st.last_error = Some(format!("{} 的已安装内容与提交版本不一致；未确认该插件，可回退或重新核验", p.id));
            if let Err(e) = save_state(root, &st) { tracing::warn!("更新确认错误未能落盘: {e}"); }
            return false;
        }
        checked.push(index);
    }
    let grant_path = data_root.join("plugin-grants.json");
    let mut grants = match efto_core::plugins::grants::GrantsFile::load_checked(&grant_path) {
        Ok(g) => g, Err(e) => return fail(&mut st, format!("无法确认权限表: {e}")),
    };
    let mut changed_grant = false;
    for index in checked {
        let p = &plan.items[index];
        let (Some(before), Some(after)) = (&p.before, &p.after) else { continue; };
        let mut granted = Vec::new();
        let mut approved_at = after.approved_at;
        if grants.is_revoked(&p.id) {
            if grants.find(&p.id, &after.digest).is_some() { grants.grants.retain(|g| g.plugin != p.id); changed_grant = true; }
        } else if let Some(record) = grants.find(&p.id, &after.digest) {
            // A previous attempt may already have persisted this digest. An explicit record
            // (including an empty/narrow one made by the user) is never broadened here.
            granted = normalize_granted(&after.declared.iter().filter(|d| record.granted.iter().any(|g| g.as_str() == d.as_str())).cloned().collect::<Vec<_>>());
            approved_at = record.approved_at;
        } else {
            let confirmed_new: Vec<efto_core::plugins::Permission> = after.declared.iter()
                .filter(|raw| !before.granted.contains(raw) && after.granted.contains(raw))
                .filter_map(|raw| efto_core::plugins::Permission::parse(raw).ok()).collect();
            let final_perms: Vec<efto_core::plugins::Permission> = if let Some(old) = grants.find(&p.id, &before.digest) {
                match efto_core::plugins::grants::grant_after_update(false, &old.granted, &after.declared_enums(), &confirmed_new) {
                    Ok(perms) => perms, Err(e) => return fail(&mut st, format!("{} 授权范围无效: {e}", p.id)),
                }
            } else {
                after.granted.iter().filter_map(|raw| efto_core::plugins::Permission::parse(raw).ok()).collect()
            };
            granted = normalize_granted(&final_perms.iter().map(|p| p.as_str().to_string()).collect::<Vec<_>>());
            if let Err(e) = grants.approve_scope(&p.id, &after.digest, &after.declared_enums(), &final_perms, approved_at) {
                return fail(&mut st, format!("{} 授权记录无效: {e}", p.id));
            }
            changed_grant = true;
        }
        final_items[index].after = Some(PluginGrant { digest: after.digest.clone(), declared: after.declared.clone(), granted, approved_at });
    }
    if changed_grant {
        let encoded = match serde_json::to_vec_pretty(&grants) { Ok(v) => v, Err(e) => return fail(&mut st, format!("授权记录编码失败: {e}")) };
        if let Err(e) = write_atomic(&grant_path, &encoded) { return fail(&mut st, format!("授权记录保存失败，下次启动重试确认: {e}")); }
    }
    st.previous_trees = st.verified_trees.clone();
    for p in &final_items {
        let (Some(after), Some(before)) = (&p.after, &p.before) else { continue; };
        let Some(receipt) = st.receipts.iter_mut().find(|r| r.id == p.id && Path::new(&r.installed_path) == p.target) else {
            return fail(&mut st, format!("{} 的安装收据缺失，不能确认", p.id));
        };
        if receipt.digest != before.digest && receipt.digest != after.digest {
            return fail(&mut st, format!("{} 的安装收据摘要与事务不一致", p.id));
        }
        if let Some(tree)=st.staged_trees.remove(&p.id) { st.verified_trees.insert(p.id.clone(),tree); }
        receipt.version = p.version.clone(); receipt.digest = after.digest.clone(); receipt.approved = Some(after.clone());
        receipt.pending_grant = None; receipt.owned = p.owned.clone(); receipt.files = p.files.clone();
    }
    let previous = st.last_commit.take();
    let downloads = std::mem::take(&mut st.staged);
    let mut committed = plan.clone(); committed.items = final_items;
    st.last_commit = Some(committed); st.backup_complete = true; st.reboot = None;
    st.installed_mode = plan.mode.clone(); st.installed_version = current.to_string();
    st.approved_assets.clear(); st.permissions.clear(); st.available = None;
    st.signed_manifest.clear(); st.signatures.clear(); st.signing_keys.clear();
    for o in &mut st.offers {
        if let Some(r) = st.receipts.iter().find(|r| r.id == o.id) {
            o.version.clone_from(&r.version); o.digest.clone_from(&r.digest);
            if let Some(g) = &r.approved { o.granted.clone_from(&g.granted); o.declared.clone_from(&g.declared); }
        }
    }
    let updated = plan.items.iter().map(|p| format!("{} {}",p.id,p.version)).collect::<Vec<_>>();
    let mut result = format!("更新已确认，当前应用版本 {current}");
    if !updated.is_empty() { result.push_str(&format!("；插件 {}",updated.join("、"))); }
    if !st.skipped.is_empty() { result.push_str(&format!("；已跳过 {}",st.skipped.join("；"))); }
    st.last_result = Some(result); st.last_error = None;
    if let Err(e) = save_state(root, &st) { tracing::warn!("更新确认尚未落盘，下次启动重试: {e}"); return false; }
    let cache = root.join("downloads");
    for item in downloads {
        let file = cache.join(&item.asset.name);
        if file == Path::new(&item.path) && deletion_allowed(&cache,&file) {
            let _ = fs::remove_file(file);
        }
    }
    if let Some(old) = previous.filter(|old| old.token != plan.token && !old.token.is_empty()
        && old.token.bytes().all(|b| b.is_ascii_digit() || b == b'-')) {
        let pending = root.join("pending");
        let folder = pending.join(old.token);
        if deletion_allowed(&pending,&folder) {
            let _ = fs::remove_dir_all(folder);
        }
    }
    true
}
fn normalize_granted(values: &[String]) -> Vec<String> { let mut out = values.to_vec(); out.sort(); out.dedup(); out }


pub fn active_gates(root: &Path) -> BTreeMap<String, PluginGrant> {
    read_state(root).map(|st| st.receipts.into_iter().filter_map(|r| {
        let g = r.approved?; if g.digest != r.digest { return None; } Some((r.id.to_lowercase(), g))
    }).collect()).unwrap_or_default()
}
pub fn pending_gates(root: &Path) -> BTreeMap<String, PluginGrant> {
    read_state(root).map(|st| st.receipts.into_iter().filter_map(|r| {
        r.pending_grant.filter(|g| g.digest != r.digest).map(|g| (r.id.to_lowercase(), g))
    }).collect()).unwrap_or_default()
}
pub fn plugin_offers(root: &Path) -> Vec<Offer> { read_state(root).map(|s| s.offers).unwrap_or_default() }
pub fn official_tracks(root: &Path, id: &str) -> bool {
    read_state(root).is_ok_and(|s| s.receipts.iter().any(|r| r.id.eq_ignore_ascii_case(id)))
}

pub fn snapshot(root: &Path, current: &str) -> Result<Value, String> {
    let st = read_state(root)?;
    let mut data = serde_json::to_value(&st).map_err(|e| e.to_string())?;
    if let Some(obj) = data.as_object_mut() {
        for key in ["signed_manifest","signatures","signing_keys"] { obj.remove(key); }
    }
    data["current_version"] = json!(current); data["availability"] = availability();
    let active: BTreeSet<String> = active_gates(root).into_keys().collect();
    let preview: Vec<Value> = st.offers.iter().map(|o| {
        let mut added = Vec::new();
        if let Some(a) = st.available.as_ref().and_then(|m| m.assets.iter().find(|a| a.kind == "plugin" && a.id == o.id && is_newer(&a.version, &o.version) == Some(true))) {
            added = a.permissions.iter().filter(|p| !o.declared.contains(p)).cloned().collect();
        }
        let eligible = o.eligible && st.receipts.iter().any(|r| r.id == o.id && r.digest == o.digest && st.available.as_ref().and_then(|m| m.assets.iter().find(|a| a.kind == "plugin" && a.id == o.id)).is_some_and(|a| is_newer(&a.version, &o.version) == Some(true)));
        json!({"id":o.id,"version":o.version,"digest":o.digest,"installed_path":o.installed_path,"eligible":eligible,"reason":o.reason,"receipt_confirmed":active.contains(&o.id.to_lowercase()),"declared":o.declared,"granted":o.granted,"new_permissions":added,"revoked":o.revoked,"source":"official-release"})
    }).collect();
    data["plugins"] = json!(preview);
    data["handoff"] = st.reboot.as_ref().map(|p| json!({"token":p.token,"mode":p.mode,"deferred":p.deferred,"parent_pid":p.parent_pid,"switched":p.switched,"attempted":p.attempted})).unwrap_or(Value::Null);
    data["rollback_available"] = json!(st.backup_complete && st.last_commit.is_some() && st.reboot.is_none());
    data["staged_dir"] = json!(root.join("downloads").to_string_lossy());
    data["grant_file"] = json!(efto_core::fsutil::data_root().join("plugin-grants.json").to_string_lossy());
    Ok(data)
}

pub fn set_schedule(service: &Service, enabled: bool, current: &str) -> Result<Value, String> {
    let _guard = service.enter()?;
    let mut st = read_state(&service.root)?; st.check_enabled = enabled; save_state(&service.root, &st)?;
    snapshot(&service.root, current)
}

pub fn discard_staged(service: &Service, current: &str) -> Result<Value, String> {
    let _guard = service.enter()?;
    let mut st = read_state(&service.root)?;
    if let Some(plan) = &st.reboot {
        let failed_switch = plan.items.is_empty() && plan.applications.is_empty() && !plan.switched && !plan.rolled_back && st.last_error.is_some() && st.rollback_ready.is_none();
        if !failed_switch && !(plan.deferred && !plan.attempted && !plan.switched) { return Err("已提交或正在恢复的计划不能丢弃；请先确认程序或使用恢复".into()); }
    }
    for s in &st.staged {
        let path = Path::new(&s.path);
        if path == service.root.join("downloads").join(&s.asset.name) && deletion_allowed(&service.root.join("downloads"), path) && path.try_exists().map_err(|e| e.to_string())? {
            fs::remove_file(path).map_err(|e| format!("丢弃暂存失败: {e}"))?;
        }
    }
    st.staged.clear(); st.approved_assets.clear(); st.permissions.clear(); st.last_error = None;
    st.reboot = None; st.rollback_ready = None; st.last_result = Some("已丢弃未切换的更新计划；已安装的旧版本未改动".into());
    save_state(&service.root, &st)?;
    snapshot(&service.root, current)
}
