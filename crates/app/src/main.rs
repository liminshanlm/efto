//! efto 桌面主程序入口（GUI 子系统）。
//!
//! 这个 exe 只做 GUI：`#![windows_subsystem = "windows"]` 保证双击、开机自启、
//! 「打开方式」拉起时都不会附带任何控制台窗口，用户也就不会遇到"关掉黑窗口把
//! 主程序一起带走"的陷阱。
//!
//! 代价是**没有 stdout**：脚本化能力全部搬到 `efto-cli.exe`（同目录，
//! 控制台子系统），`efto.exe cli ...` 不再被接受，也不再转发。

#![cfg_attr(windows, windows_subsystem = "windows")]

/// 把「允许设置前台窗口」的权限交给当前实例。
///
/// 资源管理器「打开方式」拉起的是一个新进程：它拿着用户的前台权限，但真正要
/// 显示的插件窗口在已运行的实例里。不转交这份权限，`SetForegroundWindow` 会被
/// 前台锁拦下，插件窗口只出现在后面，用户以为没打开。
/// `ASFW_ANY` = 0xFFFF_FFFF：允许任意进程接管这一次前台切换。
#[cfg(windows)]
fn allow_foreground() {
    use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
    unsafe {
        AllowSetForegroundWindow(0xFFFF_FFFF);
    }
}

#[cfg(not(windows))]
fn allow_foreground() {}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some(efto_app::update_apply::ROLLBACK_ARG) {
        std::process::exit(efto_app::update_apply::apply_main(args.get(2).map(String::as_str).unwrap_or(""), true, args.iter().any(|a| a == efto_app::update_apply::LAUNCH_ARG), args.iter().any(|a| a == efto_app::update_apply::RECOVER_ARG)));
    }
    // Update helpers do not start a GUI and never acquire elevated rights themselves.
    if args.get(1).map(String::as_str) == Some(efto_app::update_apply::APPLY_ARG) {
        std::process::exit(efto_app::update_apply::apply_main(args.get(2).map(String::as_str).unwrap_or(""), false, args.iter().any(|a| a == efto_app::update_apply::LAUNCH_ARG), args.iter().any(|a| a == efto_app::update_apply::RECOVER_ARG)));
    }
    // 旧的 `efto.exe cli ...` 已随控制台通道迁到 efto-cli.exe：这里明确失败，
    // 不能"忽略参数直接起 GUI"——脚本会既不报错也拿不到输出，比报错更难查。
    // GUI 子系统没有 stdout，所以提示往 stderr 写，退出码用 2（用法错误）。
    if args.get(1).map(|s| s.as_str()) == Some("cli") {
        eprintln!("efto.exe 不再提供命令行通道；请改用同目录的 efto-cli.exe，例如: efto-cli search chrome --json");
        std::process::exit(2);
    }
    // UAC 提权助手：由 hosts 保存流程拉起，写完后立即退出，不进入 GUI。
    // 它自己就是 GUI 子系统进程，UAC 弹框不会附带控制台窗口。
    if args.get(1).map(|s| s.as_str()) == Some(efto_app::hosts::APPLY_ARG) {
        std::process::exit(efto_app::hosts::apply_main(
            args.get(2).map(|s| s.as_str()).unwrap_or(""),
        ));
    }
    // 资源管理器「打开方式」：`efto.exe --open-file "<路径>" [--plugin <id>]`
    if let Some((path, plugin)) = efto_app::parse_open_file(&args) {
        allow_foreground();
        efto_app::run_with_file(path, plugin);
        return;
    }
    efto_app::run();
}
