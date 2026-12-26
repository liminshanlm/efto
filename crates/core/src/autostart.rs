//! 开机启动：
//! - Windows：`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 下的 `efto` 值。
//! - macOS：`~/Library/LaunchAgents/app.efto.launcher.plist`（`RunAtLoad`）。
//!
//! 边界：
//! - 只写用户自己的位置：免管理员、不碰其它程序的值；取消时只删 efto 自己的配置，
//!   不动 `Run` 键本身，也不动 `LaunchAgents` 目录本身。
//! - 只认系统配置：这里没有"设置项里说开着"的第二份事实。设置页的状态直接读
//!   注册表/plist，拨动开关就写/删，不经过 `settings.json`。
//! - 配置不存在时 [`sync`] 什么都不做：跑过 debug 版不应该替用户打开开机启动。
//! - macOS 不调 `launchctl`：写完 plist 下次登录生效，与 Windows `Run` 值语义一致。

use std::path::Path;

use crate::error::{CoreError, Result};

/// 注册表值名。与 `efto.exe` 同名，任务管理器「启动」页里可辨认。
pub const RUN_VALUE_NAME: &str = "efto";

/// 开机启动能力是否可用：Windows 恒可用；macOS 看 `~/Library/LaunchAgents`
/// 是否存在（正常登录用户恒在）；其余平台无实现。
#[cfg(windows)]
pub fn available() -> bool {
    true
}

#[cfg(target_os = "macos")]
pub fn available() -> bool {
    launch_agents_dir().map(|d| d.is_dir()).unwrap_or(false)
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn available() -> bool {
    false
}

/// 当前是否已开启，以及系统配置里记的命令行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// `false` = 配置不存在（未开启）。
    pub enabled: bool,
    /// 系统配置里的原始命令行；未开启时为 `None`。
    pub command: Option<String>,
}

/// 一个 exe 路径的写法：Windows `Run` 值是命令行字符串，带引号，路径含空格也能被
/// 正确解析；macOS 写进 `ProgramArguments` 数组，元素自带分词边界，不加引号。
#[cfg(windows)]
pub fn command_line(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

#[cfg(not(windows))]
pub fn command_line(exe: &Path) -> String {
    exe.display().to_string()
}

fn run_key_error(action: &str, e: impl std::fmt::Display) -> CoreError {
    CoreError::Autostart(format!("{action}失败: {e}"))
}

/// 读当前状态。配置读不到（极少见）按未开启处理，不报错——
/// 设置页需要一个能渲染的结果，写入失败时会在 `set` 上明确报出来。
pub fn state() -> State {
    state_named(RUN_VALUE_NAME)
}

/// 把配置改成 `command`（Windows 为带引号的完整命令行，macOS 为裸 exe 路径）；
/// 配置不存在时创建。
pub fn set_command(command: &str) -> Result<()> {
    set_named(RUN_VALUE_NAME, command)
}

/// 删除 efto 自己的配置。本来就不存在时按成功处理（幂等）。
pub fn clear() -> Result<()> {
    clear_named(RUN_VALUE_NAME)
}

/// 若已开启但指向别的 exe，改写为当前 exe。返回是否真的写入了。
///
/// 未开启时**不**替用户打开：只校准已经存在的配置。
pub fn sync(exe: &Path) -> Result<bool> {
    let want = command_line(exe);
    let cur = state();
    if !cur.enabled {
        return Ok(false);
    }
    if cur.command.as_deref() == Some(want.as_str()) {
        return Ok(false);
    }
    set_command(&want)?;
    Ok(true)
}

#[cfg(windows)]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

#[cfg(windows)]
fn open_run_key(flags: u32) -> Result<winreg::RegKey> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY, flags)
        .map_err(|e| run_key_error("打开 HKCU Run 键", e))
}

#[cfg(windows)]
fn state_named(name: &str) -> State {
    use winreg::enums::KEY_READ;

    let Ok(key) = open_run_key(KEY_READ) else {
        return State { enabled: false, command: None };
    };
    match key.get_value::<String, _>(name) {
        Ok(cmd) => State { enabled: true, command: Some(cmd) },
        Err(_) => State { enabled: false, command: None },
    }
}

#[cfg(windows)]
fn set_named(name: &str, command: &str) -> Result<()> {
    use winreg::enums::KEY_SET_VALUE;

    let key = open_run_key(KEY_SET_VALUE)?;
    key.set_value(name, &command.to_string())
        .map_err(|e| run_key_error("写 Run 值", e))
}

#[cfg(windows)]
fn clear_named(name: &str) -> Result<()> {
    use winreg::enums::KEY_SET_VALUE;

    let key = open_run_key(KEY_SET_VALUE)?;
    match key.delete_value(name) {
        Ok(()) => Ok(()),
        // 值不存在：幂等成功
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(run_key_error("删除 Run 值", e)),
    }
}

// ---- macOS：~/Library/LaunchAgents/app.efto.launcher.plist ----

/// plist 的 `Label`，文件名与它同名（`<Label>.plist`），launchd 靠这对名字识别任务。
#[cfg(target_os = "macos")]
const PLIST_LABEL: &str = "app.efto.launcher";

#[cfg(target_os = "macos")]
fn launch_agents_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME")
        .map(|h| std::path::PathBuf::from(h).join("Library").join("LaunchAgents"))
}

#[cfg(target_os = "macos")]
fn plist_path(dir: &Path) -> std::path::PathBuf {
    dir.join(format!("{PLIST_LABEL}.plist"))
}

/// 读 plist 里的 `ProgramArguments[0]`。文件不存在、内容损坏（用户手改坏、缺键）
/// 一律按未开启处理，不报错渲染；下次 `set` 会整文件覆盖。
#[cfg(target_os = "macos")]
fn state_in(dir: &Path) -> State {
    let Ok(xml) = std::fs::read_to_string(plist_path(dir)) else {
        return State { enabled: false, command: None };
    };
    match program_argument(&xml) {
        Some(arg) => State { enabled: true, command: Some(arg) },
        None => State { enabled: false, command: None },
    }
}

/// 写 plist：先写临时文件再 rename，避免半截 XML 被 launchd 读到。
#[cfg(target_os = "macos")]
fn set_in(dir: &Path, command: &str) -> Result<()> {
    let path = plist_path(dir);
    let tmp = dir.join(format!(".{PLIST_LABEL}.plist.tmp"));
    std::fs::write(&tmp, plist_xml(command))
        .map_err(|e| run_key_error("写 LaunchAgent 临时文件", e))?;
    std::fs::rename(&tmp, &path).map_err(|e| run_key_error("替换 LaunchAgent plist", e))?;
    Ok(())
}

/// 删除 plist。不存在按成功处理（幂等）。
#[cfg(target_os = "macos")]
fn clear_in(dir: &Path) -> Result<()> {
    match std::fs::remove_file(plist_path(dir)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(run_key_error("删除 LaunchAgent plist", e)),
    }
}

/// 从 plist 文本里取 `ProgramArguments` 后的第一个 `<string>`。找不到即解析失败。
#[cfg(target_os = "macos")]
fn program_argument(xml: &str) -> Option<String> {
    let after = xml.split("<key>ProgramArguments</key>").nth(1)?;
    let inner = after.split("<string>").nth(1)?;
    let raw = inner.split("</string>").next()?;
    Some(xml_unescape(raw))
}

#[cfg(target_os = "macos")]
fn plist_xml(command: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{label}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{arg}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#,
        label = PLIST_LABEL,
        arg = xml_escape(command),
    )
}

#[cfg(target_os = "macos")]
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(target_os = "macos")]
fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[cfg(target_os = "macos")]
fn state_named(_name: &str) -> State {
    match launch_agents_dir() {
        Some(dir) => state_in(&dir),
        None => State { enabled: false, command: None },
    }
}

#[cfg(target_os = "macos")]
fn set_named(_name: &str, command: &str) -> Result<()> {
    let dir = launch_agents_dir()
        .ok_or_else(|| CoreError::Autostart("找不到 HOME，无法写 LaunchAgent".into()))?;
    set_in(&dir, command)
}

#[cfg(target_os = "macos")]
fn clear_named(_name: &str) -> Result<()> {
    match launch_agents_dir() {
        Some(dir) => clear_in(&dir),
        // 没有 HOME 就无从谈起：按未开启、幂等成功处理
        None => Ok(()),
    }
}

// ---- 其余平台：无实现 ----

#[cfg(not(any(windows, target_os = "macos")))]
fn state_named(_name: &str) -> State {
    State { enabled: false, command: None }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn set_named(_name: &str, _command: &str) -> Result<()> {
    Err(CoreError::Autostart("当前平台不支持开机启动".into()))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn clear_named(_name: &str) -> Result<()> {
    Err(CoreError::Autostart("当前平台不支持开机启动".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn command_line_is_quoted() {
        let line = command_line(Path::new(r"C:\Program Files\efto\efto.exe"));
        assert_eq!(line, r#""C:\Program Files\efto\efto.exe""#);
    }

    #[cfg(not(windows))]
    #[test]
    fn command_line_is_bare_path() {
        // ProgramArguments 是数组，路径不需要引号；带引号会被当成路径的一部分
        let line = command_line(Path::new("/Applications/efto.app/Contents/MacOS/efto"));
        assert!(!line.starts_with('"'));
        assert_eq!(line, "/Applications/efto.app/Contents/MacOS/efto");
    }

    #[test]
    fn available_matches_platform() {
        #[cfg(windows)]
        assert!(available());
        #[cfg(target_os = "macos")]
        assert_eq!(available(), launch_agents_dir().is_some_and(|d| d.is_dir()));
        #[cfg(not(any(windows, target_os = "macos")))]
        assert!(!available());
    }

    // 注册表值名语义只存在于 Windows；macOS 的对应用例在下面的 plist 测试里。
    #[cfg(windows)]
    #[test]
    fn state_reports_disabled_for_unknown_value() {
        // 用一个绝对不可能存在的值名，确认未开启时 enabled=false 且不报错
        let st = state_named("efto-__definitely_not_set__");
        assert!(!st.enabled);
        assert!(st.command.is_none());
    }

    #[cfg(windows)]
    #[test]
    fn set_state_clear_roundtrip_with_test_value_name() {
        let name = "efto-__autostart_test__";
        let cmd = command_line(Path::new(r"C:\tmp\efto.exe"));
        set_named(name, &cmd).unwrap();
        let st = state_named(name);
        assert!(st.enabled);
        assert_eq!(st.command.as_deref(), Some(cmd.as_str()));

        clear_named(name).unwrap();
        assert!(!state_named(name).enabled);

        // 幂等：再删一次仍然成功
        clear_named(name).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_plist_roundtrip_and_idempotent_clear() {
        let dir = tempfile::tempdir().unwrap();
        // 未开启：文件不存在
        assert!(!state_in(dir.path()).enabled);

        // 路径带空格：roundtrip 必须原样保留、不带引号
        let cmd = command_line(Path::new("/Applications/efto copy.app/Contents/MacOS/efto"));
        set_in(dir.path(), &cmd).unwrap();

        let st = state_in(dir.path());
        assert!(st.enabled);
        assert_eq!(st.command.as_deref(), Some(cmd.as_str()));

        clear_in(dir.path()).unwrap();
        assert!(!state_in(dir.path()).enabled);

        // 幂等：再删一次仍然成功
        clear_in(dir.path()).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_state_disabled_for_unknown_or_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        // 不存在的配置：未开启
        assert!(!state_in(dir.path()).enabled);

        // 手改坏的配置：解析失败按未开启处理，不报错
        std::fs::write(plist_path(dir.path()), "not a plist at all").unwrap();
        assert!(!state_in(dir.path()).enabled);
    }
}
