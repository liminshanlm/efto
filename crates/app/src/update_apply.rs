//! Restart-only official updates. The helper never elevates itself; only a verified NSIS
//! installer may request elevation. All live-file switches use the durable journal in state.json.
use std::{collections::BTreeSet, fs, path::{Component, Path, PathBuf}, process::Command};
use efto_core::updates::*;
use crate::official_update as store;

pub const APPLY_ARG: &str = "--official-update-apply";
pub const ROLLBACK_ARG: &str = "--official-update-rollback";
pub const LAUNCH_ARG: &str = "--launch";
pub const RECOVER_ARG: &str = "--official-update-recover";

fn child_env() -> Option<(String, String)> {
    let root = std::env::var("EFTO_UPDATE_TEST_DATA_ROOT").ok()?;
    debug_assert!(cfg!(debug_assertions));
    if root.is_empty() { return None; }
    Some(("EFTO_UPDATE_TEST_DATA_ROOT".into(), root))
}
fn safe_rel(rel: &str) -> bool {
    !rel.is_empty() && !rel.contains(':') && !rel.contains('\0')
        && Path::new(rel).components().all(|c| matches!(c, Component::Normal(_)))
}
pub(super) fn is_link(path: &Path) -> bool {
    let Ok(md) = fs::symlink_metadata(path) else { return false; };
    if md.is_symlink() { return true; }
    #[cfg(windows)]
    { use std::os::windows::fs::MetadataExt; (md.file_attributes() & 0x400) != 0 }
    #[cfg(not(windows))]
    { false }
}
fn has_links(root: &Path, path: &Path) -> bool {
    let Ok(rel) = path.strip_prefix(root) else { return true; };
    let mut cur = root.to_path_buf();
    for c in rel.components() { cur.push(c); if is_link(&cur) { return true; } }
    false
}
fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide = |p: &Path| p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
        let (from, to) = (wide(from), wide(to));
        let ok = unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileExW(from.as_ptr(), to.as_ptr(), 0x1 | 0x8) };
        if ok != 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
    }
    #[cfg(not(windows))]
    { fs::rename(from, to) }
}
fn copy_safe(src: &Path, dst: &Path) -> Result<(), String> {
    if fs::symlink_metadata(src).map(|m| m.is_symlink() || !m.is_file()).unwrap_or(true) { return Err("不是普通文件".into()); }
    if is_link(dst) { return Err("目标路径包含联接".into()); }
    if let Some(p) = dst.parent() { fs::create_dir_all(p).map_err(|e| e.to_string())?; }
    let tmp = dst.with_file_name(format!(".efto-copy-{}", std::process::id()));
    if let Err(e) = fs::copy(src, &tmp) { let _ = fs::remove_file(&tmp); return Err(format!("复制失败: {e}")); }
    if let Err(e) = replace_file(&tmp, dst) { let _ = fs::remove_file(&tmp); return Err(format!("提交文件失败: {e}")); }
    Ok(())
}
fn backup_file(target: &Path, backup: &Path, rel: &str) -> Result<bool, String> {
    if !safe_rel(rel) || has_links(target, &target.join(rel)) { return Err(format!("不受管的路径: {rel}")); }
    let s = target.join(rel); let d = backup.join(rel);
    let md = match fs::symlink_metadata(&s) { Ok(m) => m, Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false), Err(e) => return Err(e.to_string()) };
    if md.is_symlink() || !md.is_file() { return Err(format!("目标不是普通文件: {rel}")); }
    copy_safe(&s, &d)?;
    if sha256_file(&s)? != sha256_file(&d)? { return Err(format!("备份校验失败: {rel}")); }
    Ok(true)
}
type Originals = std::collections::BTreeMap<String, Option<String>>;

fn validate_backup(backup: &Path, target: &Path, owned: &[String], originals: &Originals) -> Result<(), String> {
    if owned.is_empty() || backup == target || backup.starts_with(target) || is_link(backup) || is_link(target) {
        return Err("恢复范围无效".into());
    }
    for rel in owned {
        let b = backup.join(rel);
        if !safe_rel(rel) || has_links(target, &target.join(rel)) || has_links(backup, &b) {
            return Err("恢复路径越界或包含联接".into());
        }
        match originals.get(rel) {
            Some(Some(hash)) if b.is_file() && sha256_file(&b)? == *hash => {}
            Some(None) if !b.try_exists().map_err(|e| e.to_string())? => {}
            _ => return Err(format!("备份记录缺失或内容已变化，停止恢复: {rel}")),
        }
    }
    Ok(())
}

fn restore_owned(backup: &Path, target: &Path, owned: &[String], originals: &Originals) -> Result<(), String> {
    validate_backup(backup, target, owned, originals)?;
    for rel in owned {
        let t = target.join(rel);
        if let Some(hash) = &originals[rel] {
            if t.is_file() && sha256_file(&t)? == *hash { continue; }
            copy_safe(&backup.join(rel), &t)?;
        } else if t.try_exists().map_err(|e| e.to_string())? {
            fs::remove_file(&t).map_err(|e| format!("移除新增文件 {rel} 失败: {e}"))?;
        }
    }
    Ok(())
}

fn list_files(root: &Path) -> Result<Vec<String>, String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), String> {
        for e in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let e = e.map_err(|e| e.to_string())?;
            let p = e.path();
            if is_link(&p) { return Err("目录内含符号链接或联接".into()); }
            if p.is_dir() { walk(root, &p, out)?; }
            else if p.is_file() { out.push(p.strip_prefix(root).map_err(|_| "路径越界")?.to_string_lossy().replace('\\', "/")); }
            else { return Err("目录内含特殊文件".into()); }
        }
        Ok(())
    }
    let mut out = Vec::new(); walk(root, root, &mut out)?; out.sort(); Ok(out)
}
fn actual_version(path: &Path) -> Option<String> {
    fs::read_to_string(path.join("efto-plugin.json")).ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v["version"].as_str().map(str::to_string))
}
fn unpack_plugin(archive: &Path, dst: &Path, a: &Asset) -> Result<Vec<String>, String> {
    let _ = fs::remove_dir_all(dst); fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    extract_zip(archive, dst, MAX_PLUGIN_BYTES)?;
    let d = efto_core::plugins::load_descriptor(&dst.to_path_buf()).map_err(|e| e.to_string())?;
    if !d.problems.is_empty() || d.host_incompatible || d.manifest.name != a.id || d.manifest.version != a.version { return Err("更新包实际元数据与清单不一致".into()); }
    let mut declared: Vec<String> = d.manifest.permissions.iter().map(|p| p.as_str().to_string()).collect(); declared.sort(); declared.dedup();
    if declared != a.permissions.iter().cloned().collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>() { return Err(format!("{} 新版本声明与确认时不一致，需重新检查", a.id)); }
    if efto_core::plugins::grants::content_digest(dst) != a.content_sha256 { return Err("插件内容摘要与签名清单不一致".into()); }
    list_files(dst)
}
fn save_journal(root: &Path, state: &mut store::UpdateState, journal: &store::RebootPlan) -> Result<(), String> {
    state.reboot = Some(journal.clone());
    store::save_state(root, state)
}
fn now_filetime() -> Option<u64> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let mut creation = windows_sys::Win32::Foundation::FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut exit = creation; let mut kernel = creation; let mut user = creation;
        let ok = unsafe { GetProcessTimes(GetCurrentProcess(), &mut creation, &mut exit, &mut kernel, &mut user) };
        if ok == 0 { None } else { Some(((creation.dwHighDateTime as u64) << 32) | creation.dwLowDateTime as u64) }
    }
    #[cfg(not(windows))]
    { None }
}

/// Receipt written by release packaging and the NSIS hook. This is local provenance, not a
/// signature. Unknown placement, changed bytes or mismatched version fail closed.
pub fn install_receipt(exe: &Path, current: &str) -> Result<(String, String), String> {
    let path = exe.join(".efto-updater-receipt.json");
    let value: serde_json::Value = serde_json::from_slice(&fs::read(&path).map_err(|_| "无法确认当前安装来源；未自动替换".to_string())?)
        .map_err(|_| "当前安装凭证损坏".to_string())?;
    let format = value.get("format").and_then(serde_json::Value::as_str).unwrap_or("");
    let version = value.get("version").and_then(serde_json::Value::as_str).unwrap_or("");
    let recorded = value.get("sha256").and_then(serde_json::Value::as_str).unwrap_or("");
    if !matches!(format, "portable-zip" | "nsis") || version != current || !hex64(recorded) { return Err("当前安装凭证与版本不符".into()); }
    if sha256_file(&exe.join("efto.exe"))? != recorded.to_ascii_lowercase() { return Err("程序字节已变化；不自动覆盖".into()); }
    let scope = value.get("scope").and_then(serde_json::Value::as_str).unwrap_or(if format == "portable-zip" { "portable" } else { "currentUser" });
    if !matches!(scope, "portable" | "currentUser" | "perMachine") || (format == "portable-zip") != (scope == "portable") { return Err("安装凭证范围无效".into()); }
    Ok((format.to_string(), scope.to_string()))
}
pub fn actual_exe_version(dir: &Path) -> Option<String> {
    let raw: serde_json::Value = serde_json::from_slice(&fs::read(dir.join(".efto-updater-receipt.json")).ok()?).ok()?;
    let version = raw["version"].as_str()?.to_string();
    install_receipt(dir, &version).ok()?;
    Some(version)
}

/// Replace one plugin. Backups are complete and persisted before any live byte changes.
fn switch_plugin(root: &Path, data_root: &Path, state: &mut store::UpdateState,
    journal: &mut store::RebootPlan, dir: &Path, s: &store::StagedAsset) -> Result<store::AppliedPlugin, String> {
    let a = &s.asset;
    let rec = state.receipts.iter().find(|r| r.id == a.id).cloned().ok_or("未确认的官方来源；保留旧版")?;
    let offer = state.offers.iter().find(|o| o.id == a.id).cloned().ok_or("缺少当前实际加载插件的记录")?;
    if !offer.eligible || offer.installed_path != PathBuf::from(&rec.installed_path) || offer.digest != rec.digest { return Err("来源或内容已变化；保留旧版".into()); }
    let target = PathBuf::from(&rec.installed_path);
    let plugins_root = data_root.join("plugins");
    if target != plugins_root.join(&rec.id) || has_links(data_root, &target) || is_link(&plugins_root) { return Err("不在受管目录或包含联接；保留旧版".into()); }
    if actual_version(&target).as_deref() != Some(rec.version.as_str()) || efto_core::plugins::grants::content_digest(&target) != rec.digest { return Err("实际版本或内容已变化；保留旧版".into()); }
    if is_newer(&a.version, &rec.version) != Some(true) { return Err("新版版本不高于已安装版本；保留旧版".into()); }
    let grants = efto_core::plugins::grants::GrantsFile::load_checked(&data_root.join("plugin-grants.json"))?;
    if grants.is_revoked(&a.id) { return Err("插件授权已撤销；保留旧版".into()); }
    let old = rec.approved.as_ref().ok_or("旧版没有已确认授权；保留旧版")?.granted.clone();
    let declared: Vec<String> = a.permissions.iter().cloned().collect::<BTreeSet<_>>().into_iter().collect();
    let approved = state.permissions.get(&a.id).ok_or("权限差异尚未确认；保留旧版")?;
    if approved.digest != a.content_sha256 { return Err("授权确认与当前清单不一致；保留旧版".into()); }
    let parse_all = |v: &[String]| -> Result<Vec<efto_core::plugins::Permission>, String> { v.iter().map(|p| efto_core::plugins::Permission::parse(p)).collect() };
    let old_perms = parse_all(&old)?; let new_perms = parse_all(&a.permissions)?; let mut approved_perms = parse_all(&approved.granted)?;
    approved_perms.sort();
    let added: Vec<_> = approved_perms.iter().copied().filter(|p| !old_perms.contains(p)).collect();
    let final_perms = efto_core::plugins::grants::grant_after_update(offer.revoked, &old_perms, &new_perms, &added)?;
    let final_granted: Vec<String> = final_perms.iter().map(|p| p.as_str().to_string()).collect();
    if final_perms != approved_perms || !new_perms.iter().all(|p| final_perms.contains(p)) { return Err("确认范围和差异不符；保留旧版".into()); }
    let unpack = dir.join("unpack").join(&a.id);
    let files = unpack_plugin(Path::new(&s.path), &unpack, a)?;
    let known_inventory = !rec.files.is_empty();
    let old_files = if known_inventory { rec.files.clone() } else { list_files(&target)? };
    let changed: Vec<String> = files.iter().filter(|rel| {
        let n = unpack.join(rel); let o = target.join(rel);
        !o.is_file() || sha256_file(&n).ok() != sha256_file(&o).ok()
    }).cloned().collect();
    let retired: Vec<String> = if known_inventory { old_files.iter().filter(|f| !files.contains(f)).cloned().collect() } else { Vec::new() };
    let mut owned: Vec<String> = changed.iter().chain(retired.iter()).cloned().collect(); owned.sort(); owned.dedup();
    if owned.is_empty() { return Err("新版没有可安全切换的文件变化；保留旧版".into()); }
    let backup = dir.join("plugins").join(&a.id);
    let mut originals = Originals::new();
    for rel in &owned {
        if !safe_rel(rel) || has_links(&target, &target.join(rel)) { return Err(format!("目标路径越界或包含联接: {rel}")); }
        let exists = fs::symlink_metadata(target.join(rel)).is_ok();
        let saved = backup_file(&target, &backup, rel)?;
        originals.insert(rel.clone(), if saved { Some(sha256_file(&backup.join(rel))?) } else { None });
        if exists && !saved { return Err(format!("无法备份旧文件: {rel}")); }
    }
    let before = rec.approved.clone().ok_or("旧授权缺失")?;
    let after = store::PluginGrant { digest: a.content_sha256.clone(), declared, granted: final_granted, approved_at: store::now() };
    let item = store::AppliedPlugin { originals, id: a.id.clone(), version: a.version.clone(), before_version: rec.version.clone(),
        target: target.clone(), backup: backup.clone(), owned, created: false, files: files.clone(), before_files: rec.files.clone(),
        before_owned: rec.owned.clone(), status: "backing_up".into(), before: Some(before), after: Some(after.clone()) };
    let index = journal.items.len(); journal.items.push(item.clone());
    if let Err(e) = save_journal(root, state, journal) { journal.items.pop(); return Err(format!("无法记录备份事务；未修改程序: {e}")); }
    let mut live = false;
    let result = (|| -> Result<(), String> {
        for rel in &changed { live = true; copy_safe(&unpack.join(rel), &target.join(rel)).map_err(|e| format!("切换 {rel} 失败: {e}"))?; }
        for rel in &retired { live = true; fs::remove_file(target.join(rel)).map_err(|e| format!("移除旧版文件 {rel} 失败: {e}"))?; }
        Ok(())
    })();
    if let Err(e) = result {
        let restored = restore_owned(&backup, &target, &item.owned, &item.originals);
        if restored.is_ok() { journal.items.remove(index); } else { journal.items[index].status = "restore_failed".into(); }
        let _ = save_journal(root, state, journal);
        return Err(match restored { Ok(()) => format!("{e}；已恢复该插件旧版"), Err(restore) => format!("{e}；旧文件恢复失败: {restore}") });
    }
    if live {
        journal.items[index].status = "switched".into();
        if let Some(receipt) = state.receipts.iter_mut().find(|r| r.id == a.id && r.installed_path == rec.installed_path) { receipt.pending_grant = Some(after); }
        if let Err(e) = save_journal(root, state, journal) { return Err(format!("切换已写入但日志保存失败；下次启动恢复: {e}")); }
        Ok(journal.items[index].clone())
    } else { Err("没有执行切换".into()) }
}

fn app_backup(exe: &Path, backup: &Path, names: &[&str]) -> Result<Originals, String> {
    let mut originals = Originals::new();
    for rel in names {
        let hash = if backup_file(exe, backup, rel)? { Some(sha256_file(&backup.join(rel))?) } else { None };
        originals.insert(rel.to_string(), hash);
    }
    Ok(originals)
}

/// Portable archive is first unpacked and validated. Backups are journaled before replacing
/// only the program files. App files are always last: any unrecoverable failure restores plugins.
fn switch_app(root: &Path, state: &mut store::UpdateState, journal: &mut store::RebootPlan, dir: &Path, s: &store::StagedAsset) -> Result<store::AppliedApp, String> {
    let plan = journal.clone(); let a = &s.asset;
    let exe = PathBuf::from(&state.install_target);
    if a.kind != "app" || is_newer(&a.version, &plan.parent_version) != Some(true)
        || install_receipt(&exe, &plan.parent_version)?.0 != plan.mode {
        return Err("安装凭证或目标版本已变化".into());
    }
    if plan.mode == "portable-zip" {
        if a.format != "portable-zip" { return Err("安装形态不匹配；保留旧版".into()); }
        let unpack = dir.join("app-unpack");
        let _ = fs::remove_dir_all(&unpack); fs::create_dir_all(&unpack).map_err(|e| e.to_string())?;
        extract_zip(Path::new(&s.path), &unpack, MAX_APP_BYTES)?;
        for n in ["efto.exe", "efto-cli.exe", ".efto-updater-receipt.json"] {
            if fs::symlink_metadata(unpack.join(n)).map(|m| m.is_symlink() || !m.is_file()).unwrap_or(true) { return Err(format!("新版便携包缺少普通文件 {n}")); }
        }
        let receipt: serde_json::Value = serde_json::from_slice(&fs::read(unpack.join(".efto-updater-receipt.json")).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        if receipt["format"].as_str() != Some("portable-zip") || receipt["scope"].as_str() != Some("portable") || receipt["version"].as_str() != Some(a.version.as_str())
            || receipt["sha256"].as_str().map(|x| x.to_ascii_lowercase()) != Some(sha256_file(&unpack.join("efto.exe"))?) { return Err("新版便携凭证与程序不符".into()); }
        let mut names: Vec<String> = ["efto.exe", "efto-cli.exe", ".efto-updater-receipt.json"].iter().map(|x| x.to_string()).collect();
        for optional in ["LICENSE", "THIRD_PARTY_LICENSES.md"] { if unpack.join(optional).is_file() { names.push(optional.to_string()); } }
        let backup = dir.join("app");
        let originals = app_backup(&exe, &backup, &names.iter().map(String::as_str).collect::<Vec<_>>())?;
        let mut app = store::AppliedApp { originals, kind: "portable".into(), target: exe.clone(), backup: backup.clone(), owned: names.clone(), restored: vec![], status: "backing_up".into() };
        let index = journal.applications.len(); journal.applications.push(app.clone());
        if let Err(e) = save_journal(root, state, journal) { journal.applications.pop(); return Err(format!("无法记录程序备份事务；未修改程序: {e}")); }
        let result = (|| -> Result<(), String> {
            for rel in &names { copy_safe(&unpack.join(rel), &exe.join(rel)).map_err(|e| format!("切换程序文件 {rel} 失败: {e}"))?; }
            Ok(())
        })();
        let _ = fs::remove_dir_all(&unpack);
        if let Err(e) = result {
            let restored = restore_owned(&backup, &exe, &app.owned, &app.originals);
            if restored.is_ok() { journal.applications.remove(index); } else { journal.applications[index].status = "restore_failed".into(); }
            let _ = save_journal(root, state, journal);
            return Err(match restored { Ok(()) => format!("{e}；已恢复旧程序"), Err(restore) => format!("{e}；程序恢复失败: {restore}") });
        }
        app.status = "switched".into(); journal.applications[index] = app.clone();
        if let Err(e) = save_journal(root, state, journal) { return Err(format!("程序已写入但日志保存失败，需恢复: {e}")); }
        Ok(app)
    } else if plan.mode == "nsis" {
        if a.format != "nsis" { return Err("安装形态不匹配；保留旧版".into()); }
        let (_, scope) = install_receipt(&exe, &plan.parent_version)?;
        let backup = dir.join("app");
        let names = ["efto.exe", "efto-cli.exe", "LICENSE", "THIRD_PARTY_LICENSES.md", ".efto-updater-receipt.json"];
        let originals = app_backup(&exe, &backup, &names)?;
        if !matches!(originals.get("efto.exe"), Some(Some(_))) { return Err("没有可恢复的旧程序".into()); }
        let mut app = store::AppliedApp { originals, kind: "nsis".into(), target: exe.clone(), backup: backup.clone(), owned: names.iter().map(|s| s.to_string()).collect(), restored: vec![], status: "backing_up".into() };
        let index = journal.applications.len(); journal.applications.push(app.clone());
        if let Err(e) = save_journal(root, state, journal) { journal.applications.pop(); return Err(format!("无法记录安装程序计划: {e}")); }
        let result = (|| -> Result<(), String> {
            if scope != "currentUser" { return Err("此安装包只支持当前用户安装".into()); }
            run_nsis(Path::new(&s.path), &exe)?;
            match actual_exe_version(&exe) { Some(v) if v == a.version => Ok(()), _ => Err("安装程序已结束，但新程序版本/凭证未能确认".into()) }
        })();
        if let Err(e) = result {
            let restored = restore_owned(&backup, &exe, &app.owned, &app.originals);
            if restored.is_ok() { journal.applications.remove(index); } else { journal.applications[index].status = "restore_failed".into(); }
            let _ = save_journal(root, state, journal);
            return Err(match restored { Ok(()) => format!("{e}；已恢复旧程序"), Err(restore) => format!("{e}；程序恢复失败: {restore}") });
        }
        app.status = "switched".into(); journal.applications[index] = app.clone();
        if let Err(e) = save_journal(root, state, journal) { return Err(format!("安装程序已完成但日志保存失败: {e}")); }
        Ok(app)
    } else { Err("未识别的安装形态".into()) }
}

#[cfg(windows)]
fn run_nsis(installer: &Path, dir: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // NSIS consumes the entire unquoted remainder following /D=, including spaces.
    let path = dir.to_str().ok_or("安装路径编码无效")?;
    if !dir.is_absolute() || path.contains(['"', '\r', '\n']) { return Err("安装路径无效".into()); }
    let status = Command::new(installer).args(["/S", "/UPDATE"]).raw_arg(format!("/D={path}"))
        .status().map_err(|e| format!("启动安装程序失败: {e}"))?;
    if status.success() { Ok(()) } else { Err("安装程序未成功或已被取消".into()) }
}
#[cfg(not(windows))]
fn run_nsis(_: &Path, _: &Path) -> Result<(), String> { Err("当前平台暂不支持应用更新".into()) }

fn restore_grant(id: &str, before: Option<&store::PluginGrant>, after: Option<&store::PluginGrant>) -> Result<(), String> {
    let path = efto_core::fsutil::data_root().join("plugin-grants.json");
    let mut g = efto_core::plugins::grants::GrantsFile::load_checked(&path)?;
    if g.is_revoked(id) { return Ok(()); }
    let Some(after) = after else { return Ok(()); };
    let unchanged = g.find(id, &after.digest).is_some_and(|r| {
        let mut got: Vec<String> = r.granted.iter().map(|p| p.as_str().to_string()).collect(); got.sort(); got.dedup();
        let mut want = after.granted.clone(); want.sort(); want.dedup(); got == want
    });
    // A later explicit user decision belongs to the user, not to this transaction.
    if !unchanged { return Ok(()); }
    g.grants.retain(|x| x.plugin != id);
    if let Some(b) = before.filter(|b| !b.granted.is_empty()) {
        let perms = b.granted.iter().map(|s| efto_core::plugins::Permission::parse(s)).collect::<Result<Vec<_>,_>>()?;
        g.grants.push(efto_core::plugins::grants::Grant { plugin: id.to_string(), digest: b.digest.clone(), granted: perms, approved_at: b.approved_at });
    }
    store::write_atomic(&path, &serde_json::to_vec_pretty(&g).map_err(|e| e.to_string())?)
}
/// A user-directed import/source swap ends app-managed eligibility without deleting data.
pub fn drop_managed_receipt(id: &str) {
    let root = store::root();
    let Ok(_guard) = store::update_lock(&root) else { return; };
    let Ok(mut st) = store::read_state(&root) else { return; };
    st.receipts.retain(|r| !r.id.eq_ignore_ascii_case(id));
    st.offers.retain(|o| !o.id.eq_ignore_ascii_case(id));
    st.permissions.remove(id);
    let _ = store::save_state(&root, &st);
}
fn rollback_files(items: &[store::AppliedPlugin], apps: &[store::AppliedApp]) -> Result<(), String> {
    let mut errs = Vec::new();
    for p in items.iter().rev().filter(|p| matches!(p.status.as_str(), "backing_up" | "switched" | "restore_failed")) {
        if p.created { errs.push(format!("{}: 新增插件需单独处理", p.id)); continue; }
        if let Err(e) = restore_owned(&p.backup, &p.target, &p.owned, &p.originals) { errs.push(format!("{} 回退: {e}", p.id)); }
    }
    for a in apps.iter().rev().filter(|a| matches!(a.status.as_str(), "backing_up" | "switched" | "restore_failed")) {
        if let Err(e) = restore_owned(&a.backup, &a.target, &a.owned, &a.originals) { errs.push(format!("程序回退: {e}")); }
    }
    if errs.is_empty() { Ok(()) } else { Err(errs.join("；")) }
}
fn rollback_after_failure(root: &Path, token: &str, items: &[store::AppliedPlugin], apps: &[store::AppliedApp]) -> Result<(), String> {
    for p in items { validate_backup(&p.backup,&p.target,&p.owned,&p.originals)?; }
    for a in apps { validate_backup(&a.backup,&a.target,&a.owned,&a.originals)?; }
    let mut errs = Vec::new();
    for p in items.iter().rev() {
        let r = if p.created { let t=root.join("rolled-back").join(token).join(&p.id); fs::create_dir_all(t.parent().unwrap()).and_then(|_| fs::rename(&p.target, &t)).map_err(|e| e.to_string()) } else { restore_owned(&p.backup, &p.target, &p.owned, &p.originals) };
        if let Err(e) = r { errs.push(format!("{} 回退: {e}", p.id)); }
        if let Err(e) = restore_grant(&p.id, p.before.as_ref(), p.after.as_ref()) { errs.push(format!("{} 授权: {e}", p.id)); }
    }
    for a in apps.iter().rev() { if let Err(e) = restore_owned(&a.backup, &a.target, &a.owned, &a.originals) { errs.push(format!("程序回退: {e}")); } }
    if errs.is_empty() { Ok(()) } else { Err(errs.join("；")) }
}

/// Validate exact staged files and installed official bytes, then freeze the only transaction.
pub fn prepare_plan(root: &Path, exe: &Path, current: &str, defer: bool) -> Result<String, String> {
    if !cfg!(feature = "official-update") { return Err("此构建未包含更新协调器，仅正式发布包可更新".into()); }
    if !cfg!(all(windows, target_arch = "x86_64")) { return Err("当前平台暂不支持应用更新".into()); }
    let _guard = store::update_lock(root)?;
    let mut st = store::read_state(root)?;
    if st.reboot.is_some() { return Err("已有待执行的更新或恢复计划，请先处理".into()); }
    let m = st.available.clone().ok_or("没有已验证的更新候选；请先检查")?;
    let (mode, _) = install_receipt(exe, current)?;
    if defer { st.last_result = Some("已安排下次启动时更新，可在启动前丢弃暂存".into()); }
    let chosen: Vec<_> = st.staged.iter().filter(|s| st.approved_assets.contains(&s.asset.name)).cloned().collect();
    if chosen.is_empty() { return Err("请先确认下载更新产物".into()); }
    let mut count = 0; let mut app_count = 0;
    for s in &chosen {
        let a = &s.asset;
        if !m.assets.iter().any(|x| x == a) { return Err("暂存资产不在当前验签清单中".into()); }
        store::inspect_asset(root, Path::new(&s.path), a, &m.version)?;
        if a.kind == "app" {
            if is_newer(&a.version, current) != Some(true) { return Err("应用版本不高于当前版本".into()); }
            if a.format != mode { return Err("更新包与当前安装形态不匹配".into()); }
            app_count += 1; if app_count > 1 { return Err("一次事务只能选择一个应用产物".into()); }
        }
        if a.kind == "plugin" {
            let rec = st.receipts.iter().find(|r| r.id == a.id).ok_or("未确认的官方来源，不能替换")?;
            if !st.offers.iter().any(|o| o.id == a.id && o.eligible && o.digest == rec.digest) { return Err(format!("{} 来源已变化，请重新检查", a.id)); }
            if !a.permissions.iter().all(|p| st.permissions.get(&a.id).is_some_and(|g| g.digest == a.content_sha256 && g.granted.contains(p))) { return Err(format!("{} 的权限范围尚未确认", a.id)); }
        }
        count += 1;
    }
    if count == 0 || app_count > 1 { return Err("没有选中的已确认资产".into()); }
    st.last_error = None;
    st.install_target = exe.to_string_lossy().into(); st.installed_mode = mode.clone();
    st.installed_version = current.to_string(); st.previous_version = Some(current.to_string());
    st.reboot = Some(store::RebootPlan { token: store::new_token(), mode, parent_pid: std::process::id(), parent_created: now_filetime(),
        parent_version: current.to_string(), installed_version: String::new(), deferred: defer, switched: false, rolled_back: false,
        attempted: false, assets: chosen.iter().map(|s| s.asset.name.clone()).collect(), items: vec![], applications: vec![] });
    store::check_approved(&st)?;
    store::save_state(root, &st)?;
    Ok("prepared".into())
}

/// Explicit rollback of the last confirmed program/plugin commit, never of a pending new one.
pub fn prepare_rollback(root: &Path, exe: &Path, current: &str, _runtime: Option<&str>) -> Result<(), String> {
    if !cfg!(feature = "official-update") { return Err("此构建未包含更新协调器".into()); }
    if !cfg!(all(windows, target_arch = "x86_64")) { return Err("当前平台暂不支持应用更新".into()); }
    let _guard = store::update_lock(root)?;
    let mut st = store::read_state(root)?;
    if !st.backup_complete || st.reboot.is_some() { return Err("没有已确认的备份，或存在未处理的计划".into()); }
    let original = st.last_commit.clone().ok_or("没有上一事务的备份")?;
    let (mode, _) = install_receipt(exe, current)?;
    if mode != original.mode || original.rolled_back { return Err("当前安装与备份形态不一致或已回退".into()); }
    if !original.applications.is_empty() && original.installed_version != current { return Err("当前版本不是该事务安装的新版".into()); }
    if original.applications.iter().any(|a| a.target != exe) { return Err("安装位置与原事务不同".into()); }
    for a in &original.applications {
        validate_backup(&a.backup, &a.target, &a.owned, &a.originals)?;
    }
    for p in &original.items {
        if p.created || p.owned.is_empty() { return Err(format!("{} 没有完整可恢复的文件清单", p.id)); }
        if efto_core::plugins::grants::content_digest(&p.target) != p.after.as_ref().map(|a| a.digest.clone()).unwrap_or_default() { return Err(format!("{} 在新版安装后发生变化，不自动回退", p.id)); }
        validate_backup(&p.backup, &p.target, &p.owned, &p.originals)?;
    }
    if original.applications.is_empty() && original.installed_version != current { return Err("当前程序版本与事务记录不一致".into()); }
    let mut ready = original.clone(); ready.token = store::new_token(); ready.switched = false; ready.attempted = false;
    st.rollback_ready = Some(ready.clone());
    st.reboot = Some(store::RebootPlan { token: ready.token, mode: "rollback".into(), parent_pid: std::process::id(), parent_created: now_filetime(),
        parent_version: current.to_string(), installed_version: String::new(), deferred: false, switched: false, rolled_back: false,
        attempted: false, assets: Vec::new(), items: Vec::new(), applications: Vec::new() });
    store::save_state(root, &st)
}

/// Durable CreateNew marker. It is deliberately never deleted: a restarted helper may only
/// recover an interrupted transaction, never attempt the forward switch a second time.
struct Attempt { fresh: bool }
impl Attempt {
    fn acquire(root: &Path, token: &str) -> Result<Self, String> {
        if token.is_empty() || !token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') { return Err("事务标识无效".into()); }
        let p = root.join(format!("attempt-{token}"));
        match fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(_) => Ok(Self { fresh: true }),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(Self { fresh: false }),
            Err(e) => Err(format!("无法取得事务标记: {e}")),
        }
    }
}
fn wait_parent(plan: &store::RebootPlan) -> Result<(), String> {
    if plan.parent_pid == 0 { return Ok(()); }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, GetProcessTimes};
        use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, WAIT_OBJECT_0};
        const SYNCHRONIZE: u32 = 0x0010_0000;
        const QUERY: u32 = 0x1000;
        let h = unsafe { OpenProcess(SYNCHRONIZE, 0, plan.parent_pid) };
        if h.is_null() {
            let err = unsafe { GetLastError() };
            if err == 87 { return Ok(()); }
            return Err(format!("无法确认旧程序已退出（{err}）；未替换文件"));
        }
        if let Some(expected) = plan.parent_created {
            let q = unsafe { OpenProcess(QUERY, 0, plan.parent_pid) };
            if q.is_null() { let err = unsafe { GetLastError() }; unsafe { CloseHandle(h) }; return Err(format!("无法核对旧程序身份（{err}）；未替换文件")); }
            let mut c = windows_sys::Win32::Foundation::FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
            let mut e = c; let mut k = c; let mut u = c;
            let ok = unsafe { GetProcessTimes(q, &mut c, &mut e, &mut k, &mut u) };
            unsafe { CloseHandle(q) };
            let created = ((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64;
            if ok == 0 || created != expected { unsafe { CloseHandle(h) }; return Ok(()); }
        }
        let r = unsafe { WaitForSingleObject(h, 30_000) }; unsafe { CloseHandle(h) };
        return if r == WAIT_OBJECT_0 { Ok(()) } else { Err("旧程序未在限定时间内完全退出；未替换文件".into()) };
    }
    #[cfg(not(windows))]
    { let _ = plan; Err("当前平台暂不支持应用更新".into()) }
}
/// The only live-file transaction executor. Caller holds the update lock. Partial failures are
/// recorded per plugin; an application failure rolls back every item already changed.
pub fn execute_transaction(root: &Path, state: &mut store::UpdateState, plan: &store::RebootPlan) -> Result<Vec<serde_json::Value>, String> {
    if plan.token.is_empty() || plan.switched || plan.rolled_back || plan.mode == "rollback" { return Err("事务无效、已提交或不是切换计划".into()); }
    if store::read_state(root)?.reboot.as_ref() != Some(plan) { return Err("计划已变化，不再与磁盘事务一致".into()); }
    store::check_approved(state)?;
    let m = state.available.as_ref().ok_or("缺少已验签的更新清单")?.clone();
    let mut chosen: Vec<store::StagedAsset> = Vec::new();
    for name in &plan.assets {
        let s = state.staged.iter().find(|s| &s.asset.name == name).ok_or("冻结计划的暂存文件缺失")?;
        if !m.assets.iter().any(|a| a == &s.asset) { return Err("冻结资产不在当前签名清单中".into()); }
        chosen.push(s.clone());
    }
    // Plugin changes are independently isolatable. The application payload is committed last.
    chosen.sort_by_key(|s| s.asset.kind == "app");
    let dir = root.join("pending").join(&plan.token);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let data_root = efto_core::fsutil::data_root();
    let mut journal = plan.clone(); journal.attempted = true;
    save_journal(root, state, &journal)?;
    let mut results = Vec::new(); let mut app_failed = None;
    for s in &chosen {
        let a = &s.asset;
        match a.kind.as_str() {
            "plugin" => match switch_plugin(root, &data_root, state, &mut journal, &dir, s) {
                Ok(item) => results.push(serde_json::json!({"kind":"plugin","id":item.id,"status":"switched","version":item.version})),
                Err(why) if journal.items.iter().any(|p| p.id == a.id) => {
                    app_failed = Some(why);
                    break;
                }
                Err(why) => results.push(serde_json::json!({"kind":"plugin","id":a.id,"status":"skipped","reason":why})),
            },
            "app" => match switch_app(root, state, &mut journal, &dir, s) {
                Ok(app) => { journal.applications.retain(|x| x.target == app.target && x.status == "switched"); results.push(serde_json::json!({"kind":"app","id":"efto","status":"switched","version":m.version})); }
                Err(why) => { app_failed = Some(why.clone()); results.push(serde_json::json!({"kind":"app","id":"efto","status":"skipped","reason":why})); }
            },
            _ => results.push(serde_json::json!({"kind":a.kind,"id":a.id,"status":"skipped","reason":"不支持的更新产物"})),
        }
    }
    if let Some(why) = app_failed {
        let returned = rollback_files(&journal.items, &journal.applications);

        if returned.is_ok() {
            for p in &journal.items { if let Err(e) = restore_grant(&p.id, p.before.as_ref(), p.after.as_ref()) { return Err(format!("{why}；程序文件已恢复，但授权恢复失败: {e}")); } }
            for p in &mut journal.items { p.status = "rolled_back".into(); }
            for a in &mut journal.applications { a.status = "rolled_back".into(); }
            state.last_error = Some(format!("{why}；已恢复旧程序和旧插件，已确认的旧授权保留"));
            state.last_result = Some("应用更新失败；没有提交新版。用户数据未回滚".into());
            state.reboot = None;
            for receipt in &mut state.receipts { receipt.pending_grant = None; }
            store::save_state(root, state)?;
            Err(state.last_error.clone().unwrap_or_default())
        } else {
            journal.header_error(why.clone());
            save_journal(root, state, &journal)?;
            Err(format!("{why}；部分文件无法恢复，保留事务以便下次恢复: {}", returned.unwrap_err()))
        }
    } else if journal.items.iter().any(|p| p.status == "switched") || journal.applications.iter().any(|a| a.status == "switched") {
        let mut done = plan.clone(); done.switched = true; done.attempted = true; done.items = journal.items; done.applications = journal.applications;
        done.installed_version = if done.applications.is_empty() { plan.parent_version.clone() } else { m.version.clone() };
        let summary: Vec<String> = results.iter().filter(|r| r["status"] == "switched").map(|r| format!("{} {}", r["id"].as_str().unwrap_or(""), r["version"].as_str().unwrap_or(""))).collect();
        state.skipped = results.iter().filter(|r| r["status"] == "skipped")
            .map(|r| format!("{}: {}", r["id"].as_str().unwrap_or_default(), r["reason"].as_str().unwrap_or_default())).collect();
        state.reboot = Some(done); state.last_error = None; state.last_result = Some(format!("已切换 {}；等待新版启动确认", summary.join(" · ")));
        store::save_state(root, state)?;
        Ok(results)
    } else {
        state.last_error = Some(format!("没有提交任何更新项: {}", results.iter().filter_map(|r| r["reason"].as_str()).collect::<Vec<_>>().join("；")));
        state.last_result = Some("没有提交新版；旧程序保留".into()); state.reboot = None;
        for receipt in &mut state.receipts { receipt.pending_grant = None; }
        store::save_state(root, state)?;
        Err(state.last_error.clone().unwrap_or_default())
    }
}
impl store::RebootPlan {
    fn header_error(&mut self, _why: String) { self.rolled_back = false; self.switched = false; }
}

fn finish_rollback(root: &Path, st: &mut store::UpdateState, ready: &store::RebootPlan) -> Result<(), String> {
    rollback_after_failure(root, &ready.token, &ready.items, &ready.applications)?;
    if !ready.applications.is_empty() {
        for a in &ready.applications {
            if actual_exe_version(&a.target).as_deref() != Some(ready.parent_version.as_str()) { return Err("已恢复文件，但旧程序凭证校验未通过；保留恢复记录".into()); }
        }
    }
    for p in &ready.items {
        let Some(r) = st.receipts.iter_mut().find(|r| r.id == p.id && Path::new(&r.installed_path) == p.target) else { return Err(format!("{} 的旧收据缺失，无法完成回退", p.id)); };
        let before = p.before.as_ref().ok_or("旧授权记录缺失")?;
        r.version = p.before_version.clone(); r.digest = before.digest.clone(); r.approved = Some(before.clone()); r.pending_grant = None;
        r.owned = p.before_owned.clone(); r.files = p.before_files.clone();
    }
    st.installed_mode = ready.mode.clone(); st.installed_version = ready.parent_version.clone();
    st.last_commit = None; st.rollback_ready = None; st.reboot = None; st.backup_complete = false;
    st.last_result = Some("已恢复上一版程序与插件；用户数据、设置和历史未回滚".into()); st.last_error = None;
    store::save_state(root, st)
}

fn launch_installed(exe: &Path) -> Result<std::process::Child, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new(exe); c.current_dir(exe.parent().unwrap_or_else(|| Path::new(".")));
        c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        c.env_remove("EFTO_UPDATE_TEST_DATA_ROOT");
        if let Some((k, v)) = child_env() { c.env(k, v); }
        c.creation_flags(0x00000008).spawn().map_err(|e| format!("更新完成，但无法启动程序: {e}"))
    }
    #[cfg(not(windows))]
    { let _ = exe; Err("当前平台暂不支持启动更新后的程序".into()) }
}

// Release the transaction lock before waiting so that GUI startup can commit its receipt.
// A slow but live process must never have its files replaced underneath it.
fn monitor_start(root: &Path, plan: &store::RebootPlan, child: Result<std::process::Child, String>) -> Result<(), String> {
    let reason = match child {
        Err(e) => e,
        Ok(mut child) => loop {
            if !store::read_state(root)?.reboot.is_some_and(|p| p.token == plan.token) { return Ok(()); }
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                break format!("新版在启动确认前退出 ({status})");
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    };
    let guard = store::update_lock(root)?;
    let mut st = store::read_state(root)?;
    if st.reboot.as_ref() != Some(plan) { return Ok(()); }
    if let Err(e) = finish_rollback(root, &mut st, plan) {
        st.last_error = Some(format!("{reason}，自动恢复失败: {e}"));
        store::save_state(root, &st)?;
        return Err(e);
    }
    st.last_error = Some(format!("{reason}，已恢复旧版"));
    store::save_state(root, &st)?;
    drop(guard);
    launch_installed(&PathBuf::from(&st.install_target).join("efto.exe"))?;
    Ok(())
}

/// Helper entry. A fresh token may switch once; an existing durable marker only permits
/// restoring interrupted files. Rollback is idempotent restore-only and may resume to finish.
pub fn apply_main(root_raw: &str, rollback: bool, launch: bool, recovery: bool) -> i32 {
    let root = PathBuf::from(root_raw);
    let mut handoff = None;
    if !recovery {
        // The GUI starts this helper before waiting for plugin threads. It must publish a
        // handoff only after a successful drain. A failed/abandoned drain changes no files.
        let token = match store::read_state(&root).ok().and_then(|s| s.reboot).map(|p| p.token) { Some(t) if !t.is_empty() => t, _ => { eprintln!("没有待执行计划"); return 1; } };
        let go = root.join(format!("go-{token}"));
        if let Err(e) = store::write_atomic(&root.join(format!("ready-{token}")), b"ready") { eprintln!("{e}"); return 1; }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        loop {
            let ready = match fs::read_to_string(&go) { Ok(text) => text == "go", Err(_) => false };
            let pending = store::read_state(&root).ok().is_some_and(|s| s.reboot.is_some());
            if ready && pending { break; }
            if !pending { eprintln!("交接已取消；未修改已安装文件"); return 1; }
            if std::time::Instant::now() >= deadline { eprintln!("等待旧程序排空超时；未修改已安装文件"); return 1; }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let _ = fs::remove_file(root.join(format!("ready-{token}")));
        handoff = Some(token);
    }
    let _guard = match store::update_lock(&root) { Ok(g) => g, Err(e) => { eprintln!("{e}"); return 1; } };
    let mut st = match store::read_state(&root) { Ok(s) => s, Err(e) => { eprintln!("{e}"); return 1; } };
    let plan = match st.reboot.clone() { Some(p) => p, None => { eprintln!("没有待执行计划"); return 1; } };
    if handoff.is_some_and(|t| t != plan.token) || plan.deferred { return 1; }
    let attempt = match Attempt::acquire(&root, &plan.token) { Ok(a) => a, Err(e) => { eprintln!("{e}"); return 1; } };
    let mut launch_target = PathBuf::from(&st.install_target).join("efto.exe");
    let outcome: Result<bool, String> = (|| {
        if rollback {
            if plan.mode != "rollback" { return Err("不是恢复计划".into()); }
            wait_parent(&plan)?;
            let ready = st.rollback_ready.clone().ok_or("没有确认的旧版备份")?;
            finish_rollback(&root, &mut st, &ready)?;
            launch_target = PathBuf::from(&st.install_target).join("efto.exe");
            st.last_result = Some(format!("已恢复到 {}；用户数据未回滚", ready.parent_version)); let _ = store::save_state(&root, &st);
            let _ = fs::remove_file(root.join(format!("go-{}", plan.token)));
            Ok(true)
        } else if plan.mode == "rollback" {
            Err("恢复只能走回退入口".into())
        } else if plan.switched {
            Ok(false)
        } else if attempt.fresh && !recovery {
            let mut started = plan.clone(); started.attempted = true; st.reboot = Some(started.clone());
            wait_parent(&started).or_else(|e| { st.last_error = Some(e.clone()); let _ = store::save_state(&root, &st); Err(e) })?;
            store::save_state(&root, &st)?;
            execute_transaction(&root, &mut st, &started).map(|_| true)
        } else {
            let restorable = plan.items.iter().any(|p| matches!(p.status.as_str(), "backing_up" | "switched" | "restore_failed"))
                || plan.applications.iter().any(|a| matches!(a.status.as_str(), "backing_up" | "switched" | "restore_failed"));
            let restored = rollback_files(&plan.items, &plan.applications);
            if let Err(e) = restored {
                st.last_error = Some(format!("上次事务被中断，自动恢复未完成: {e}")); st.reboot = Some(plan.clone()); let _ = store::save_state(&root, &st); return Err(st.last_error.clone().unwrap());
            }
            for r in &mut st.receipts { r.pending_grant = None; }
            st.reboot = None; st.backup_complete = false; st.last_commit = None;
            st.last_error = Some(if restorable { "上次切换被中断；已恢复旧版，未重试切换".into() } else { "上次执行在切换前中断；没有修改程序，未重试".into() });
            st.last_result = Some("事务已收尾；旧程序保留".into()); store::save_state(&root, &st)?;
            let _ = fs::remove_file(root.join(format!("go-{}", plan.token)));
            Ok(true)
        }
    })();
    let relaunch = matches!(outcome, Ok(true));
    if let Err(e) = &outcome { if st.last_error.is_none() { st.last_error = Some(e.clone()); let _ = store::save_state(&root, &st); } eprintln!("{e}"); }
    drop(_guard);
    if launch && (relaunch || (outcome.is_err() && st.reboot.is_none())) {
        let child = launch_installed(&launch_target);
        if let Some(switched) = st.reboot.as_ref().filter(|p| p.switched && relaunch) {
            if let Err(e) = monitor_start(&root, switched, child) {
                eprintln!("{e}");
                return 1;
            }
        } else if let Err(e) = child {
            eprintln!("{e}");
            return 1;
        }
    }
    if outcome.is_ok() { 0 } else { 1 }
}

fn claim_deferred(root: &Path, plan: &store::RebootPlan, current: &str) -> Result<store::RebootPlan, String> {
    let _guard = store::update_lock(root)?;
    let mut st = store::read_state(root)?;
    if !plan.deferred || plan.attempted || plan.switched || st.reboot.as_ref() != Some(plan) {
        return Err("延迟更新计划已变化".into());
    }
    let check = store::check_approved(&st).and_then(|_| {
        if plan.parent_version != current || install_receipt(Path::new(&st.install_target),current)?.0 != plan.mode {
            return Err("安装版本或形态已变化，请重新检查".into());
        }
        Ok(())
    });
    if let Err(e) = check {
        st.reboot = None; st.last_error = Some(e.clone()); st.last_result = None;
        store::save_state(root, &st)?;
        return Err(e);
    }
    let mut ready = plan.clone();
    ready.deferred = false;
    ready.parent_pid = std::process::id();
    ready.parent_created = now_filetime();
    st.reboot = Some(ready.clone());
    store::save_state(root, &st)?;
    Ok(ready)
}

/// Startup reconciliation runs before GUI windows exist. A switched normal transaction is
/// never relaunched by this function: the installed GUI confirms after initialization.
pub fn recover_on_startup(root: &Path, app_quiescent: bool, exe: &Path, bundled: Option<&Path>) -> bool {
    let Ok(st) = store::read_state(root) else { return false; };
    let Some(plan) = st.reboot.as_ref() else {
        if !cfg!(feature="official-update") || st.onboarded || !store::availability()["supported"].as_bool().unwrap_or(false)
            || !exe.parent().is_some_and(|dir| install_receipt(dir, env!("CARGO_PKG_VERSION")).is_ok()) { return false; }
        if let Err(e) = store::seed_official_plugins(root, bundled, &efto_core::fsutil::data_root()) { tracing::warn!("官方插件首次纳管失败: {e}"); }
        return false;
    };
    if !app_quiescent || !cfg!(feature = "official-update") { return false; }
    if plan.mode != "rollback" && plan.switched { return false; }
    if exe.parent() != Some(Path::new(&st.install_target)) { return false; }
    if plan.deferred && !plan.attempted {
        let transfer = (|| -> Result<(), String> {
            let ready = claim_deferred(root, plan, env!("CARGO_PKG_VERSION"))?;
            if let Err(e) = spawn_helper(exe, root, false, true)
                .and_then(|_| wait_helper_ready(root, &ready.token, std::time::Duration::from_secs(10)))
                .and_then(|_| publish_handoff(root, &ready)) {
                cancel_handoff(root, &ready, &e)?;
                return Err(e);
            }
            Ok(())
        })();
        if let Err(e) = transfer { tracing::warn!("延迟更新未启动: {e}"); return false; }
        return true;
    }
    let rollback = plan.mode == "rollback";
    if let Err(e) = spawn_helper_mode(exe, root, rollback, true, true) { tracing::warn!("更新协调器未启动: {e}"); return false; }
    true
}

/// Copy the current executable to an owned runner, then start it detached. The runner never
/// elevates itself. Only inactive owned runners from a previous process are removed.
pub fn spawn_helper(exe: &Path, root: &Path, rollback: bool, launch: bool) -> Result<(), String> { spawn_helper_mode(exe, root, rollback, launch, false) }
fn spawn_helper_mode(exe: &Path, root: &Path, rollback: bool, launch: bool, recovery: bool) -> Result<(), String> {
    if !cfg!(feature = "official-update") { return Err("此构建未包含更新协调器，仅正式发布包可更新".into()); }
    #[cfg(not(windows))]
    { let _ = (exe, root, rollback, launch, recovery); return Err("当前平台暂不支持应用更新".into()); }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x00000008;
        let dir = root.join("runners"); fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let runner = dir.join(format!("runner-{}.exe", store::new_token()));
        fs::copy(exe, &runner).map_err(|e| format!("准备更新协调器失败: {e}"))?;
        let arg = if rollback { ROLLBACK_ARG } else { APPLY_ARG };
        let mut c = Command::new(&runner); c.args([arg, root.to_str().ok_or("路径编码无效")?]);
        if launch { c.arg(LAUNCH_ARG); } if recovery { c.arg(RECOVER_ARG); }
        c.env_remove("EFTO_UPDATE_TEST_DATA_ROOT").env_remove("EFTO_UPDATER_APP_SHA256");
        if let Some((k,v)) = child_env() { c.env(k, v); }
        match c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).creation_flags(DETACHED_PROCESS).spawn() {
            Ok(child) => { let _ = child.id(); Ok(()) },
            Err(e) => { let _ = fs::remove_file(&runner); Err(format!("启动更新协调器失败: {e}")) },
        }
    }
}
/// Called by the running GUI only after isolates have finished and stores are flushed.
pub fn publish_handoff(root: &Path, plan: &store::RebootPlan) -> Result<(), String> {
    let _guard = store::update_lock(root)?;
    let st = store::read_state(root)?;
    if st.reboot.as_ref() != Some(plan) { return Err("更新计划已变化，未退出程序".into()); }
    store::write_atomic(&root.join(format!("go-{}", plan.token)), b"go")?;
    Ok(())
}
pub fn wait_helper_ready(root: &Path, token: &str, timeout: std::time::Duration) -> Result<(), String> {
    let deadline = std::time::Instant::now() + timeout;
    let ready = root.join(format!("ready-{token}"));
    loop {
        if fs::read(&ready).ok().as_deref() == Some(b"ready") { return Ok(()); }
        if std::time::Instant::now() >= deadline { return Err("更新协调器未就绪；未停止插件、未退出程序".into()); }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
}
/// The GUI remains on its current version if plugin drain or store flush fails.
pub fn cancel_handoff(root: &Path, plan: &store::RebootPlan, message: &str) -> Result<(), String> {
    let _guard = store::update_lock(root)?;
    let mut st = store::read_state(root)?;
    if st.reboot.as_ref() != Some(plan) { return Ok(()); }
    st.reboot = None;
    if plan.mode == "rollback" { st.rollback_ready = None; }
    st.last_error = Some(message.to_string()); st.last_result = Some("未退出程序，已安装文件未改动".into());
    let _ = fs::remove_file(root.join(format!("go-{}", plan.token)));
    let _ = fs::remove_file(root.join(format!("ready-{}", plan.token)));
    store::save_state(root, &st)
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
