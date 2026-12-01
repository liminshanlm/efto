//! `efto-cli.exe` 入口：脚本化通道，控制台子系统。
//!
//! 与 GUI 主程序 `efto.exe`（GUI 子系统、无控制台、无 stdout）互为分工：
//! - 这里保持控制台子系统，stdout/stderr 正常可重定向，退出码可被调用方读到；
//! - 参数直接是子命令：`efto-cli.exe search chrome --json`。
//!
//! 用法错误的提示与退出码由 `efto_app::cli::main` 统一负责（用法错误 = 2）。

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(efto_app::cli::main(&args));
}