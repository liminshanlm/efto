//! 开机启动：在 Windows 的 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
//! 下维护一个 `efto` 值。
//!
//! 边界：
//! - 只写 `HKCU`：免管理员、不需要计划任务；取消时只删 `efto` 自己的值，
//!   不动 `Run` 键本身，也不碰其它程序的值。
//! - 只认注册表：这里没有"设置项里说开着"的第二份事实。设置页的状态直接读注册表，
//!   拨动开关就写/删，不经过 `settings.json`。
//! - 值不存在时 [`sync`] 什么都不做：跑过 debug 版不应该替用户打开开机启动。

use std::path::Path;

use crate::error::{CoreError, Result};

/// 注册表值名。与 `efto.exe` 同名，任务管理器「启动」页里可辨认。
pub const RUN_VALUE_NAME: &str = "efto";

/// 开机启动能力是否可用（目前只有 Windows 有实现）。
pub fn available() -> bool {
    cfg!(windows)
}

/// 当前是否已开启，以及注册表里记的命令行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// `false` = 值不存在（未开启）。
    pub enabled: bool,
    /// 注册表里的原始命令行；未开启时为 `None`。
    pub command: Option<String>,
}

/// 一个 exe 路径在 Run 值里的写法：带引号，路径含空格也能被正确解析。
pub fn command_line(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

fn run_key_error(action: &str, e: impl std::fmt::Display) -> CoreError {
    CoreError::Autostart(format!("{action}失败: {e}"))
}

/// 读当前状态。注册表键读不到（极少见）按未开启处理，不报错——
/// 设置页需要一个能渲染的结果，写入失败时会在 `set` 上明确报出来。
pub fn state() -> State {
    state_named(RUN_VALUE_NAME)
}

/// 把 Run 值改成 `command`（已带引号的完整命令行）；值不存在时创建。
pub fn set_command(command: &str) -> Result<()> {
    set_named(RUN_VALUE_NAME, command)
}

/// 删除 Run 值。值本来就不存在时按成功处理（幂等）。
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

#[cfg(not(windows))]
fn state_named(_name: &str) -> State {
    State { enabled: false, command: None }
}

#[cfg(not(windows))]
fn set_named(_name: &str, _command: &str) -> Result<()> {
    Err(CoreError::Autostart("当前平台不支持开机启动".into()))
}

#[cfg(not(windows))]
fn clear_named(_name: &str) -> Result<()> {
    Err(CoreError::Autostart("当前平台不支持开机启动".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_is_quoted() {
        let line = command_line(Path::new(r"C:\Program Files\efto\efto.exe"));
        assert_eq!(line, r#""C:\Program Files\efto\efto.exe""#);
    }

    #[test]
    fn available_matches_platform() {
        assert_eq!(available(), cfg!(windows));
    }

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
}