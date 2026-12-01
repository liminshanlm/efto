# 桌面主程序改 GUI 子系统，脚本通道拆成 efto-cli.exe

- **Date**: 2026-12-01
- **Status**: done
- **相关**: `docs/specs/2026-12-01-gui-subsystem-split-cli-exe.md`、`docs/architecture.md` §两个可执行文件、`docs/verification.md` §控制台窗口

## 现象与真因

用户报：Windows 启动后命令行窗口不消失；手动把这个窗口关了，主程序也跟着退出。

真因不是"窗口没隐藏"，而是**身份与生命周期绑在一起**。`efto.exe` 是控制台子系统（PE
`Subsystem=3`），原来的 `hide_own_console()` 只在 `GetConsoleProcessList() <= 1` 时对
`ConsoleWindowClass` 窗口调 `ShowWindow(SW_HIDE)`：

- 窗口隐藏了，控制台对象仍挂在本进程上。控制台子系统进程在它的控制台被关闭时收到
  `CTRL_CLOSE_EVENT`，默认处理就是结束进程 → "关窗口=退主程序"。
- 隐藏的控制台会被某些工具重新显出来 → "命令行窗口还在"。

实测佐证：对一个自己拥有控制台（`count=1`）的测试进程，`ShowWindow(SW_HIDE)` 后进程存活；
`FreeConsole()` 脱附后同样存活，且控制台窗口从可见列表消失。也就是说杀进程的是"控制台被关"，
而不是"窗口被隐藏"——隐藏治不了根。

## 方案（用户选了 C + b）

1. **拆两个 exe**：`efto.exe`（GUI 子系统，`#![windows_subsystem = "windows"]`）与
   `efto-cli.exe`（控制台子系统）。`crates/app/Cargo.toml` 两个 `[[bin]]`，共享 `cli::main`。
2. **只留新写法**：`efto.exe cli ...` 明确失败（stderr 指路 + 退出码 2），不转发、不静默起 GUI。
   静默转发会让"到底该调哪个 exe"长期含糊，而且转发要额外处理退出码与输出回流。
3. **删除 `hide_own_console`**：已无控制台可隐藏，留着就是死代码（AGENTS.md §2 第 1 条）。

被否掉的另外两条：

- **B：只把 exe 改 GUI 子系统，CLI 用 `AttachConsole` 接回父控制台。** 本机实测 `AttachConsole(ATTACH_PARENT_PROCESS)`
  对当前终端返回 `ERROR_ACCESS_DENIED`（错误 5），说明这条路在真实终端上不可靠，还得再写保底。
- **A：保持控制台子系统改用 `FreeConsole` 脱附。** 能解决"关窗口退主程序"，但进程创建那一瞬仍会
  闪一帧控制台，且 `core/src/exec.rs` 里 `GetConsoleOutputCP()` 为 0 时要退到 `GetACP()` 解码
  （`decode_os_bytes` 已有该分支），行为面比拆 exe 更绕。

## 踩到的坑

- **`GetCimInstance` 与进程创建被沙箱拦**：这次会话的 pwsh 在 Low 完整性级别，`target/` 下的对象是
  Medium 标签，cargo 写不进 `.cargo-build-lock`（`os error 5`）。构建与测试必须以
  `danger-full-access` 跑，这不是仓库问题。
- **旧实例锁住产物**：`target\debug\efto.exe` 被 11-30 起运行的旧实例占用，cargo 报
  `failed to remove file`。停掉旧实例后才能覆盖。（另外本机 WebView2 环境里新起的 GUI 实例会因
  `0x800700AA 请求的资源在使用中` 在 setup 阶段 panic——这是既有环境问题，与本次改动无关，
  提交前已用轮询窗口的方式验证 GUI 生命周期内没有 `ConsoleWindowClass`。）
- **`Set-Content` 写仓库文件被拒**：`pwsh` 的 `Set-Content` / `[IO.File]::WriteAllText` 对这些文件
  报 `Access denied`，而 `edit` 工具可以写。批量替换脚本因此失败，最后逐个用 `edit` 完成，
  注意 `edit` 的 `replace_all` 会连 `@('cli', ` 里的空格一起吃掉，改完必须回读校验。

## 验证到什么程度

| 判据 | 证据 |
| --- | --- |
| 产物子系统 | PE 实测 `efto.exe` = 2、`efto-cli.exe` = 3 |
| 桌面进程无控制台 | 轮询新 `efto.exe` 整个生命周期：只出现 `app.efto.launcher-sic`、`global_hotkey_app`、`IME`、`Tao Thread Event Target`、`Tauri Window`，无 `ConsoleWindowClass` |
| CLI 可用 | `efto-cli version` → `efto-cli 0.1.1`、退出码 0；`efto-cli search chrome --json` 重定向后 13 KB、退出码 0 |
| 旧写法被拒 | `efto.exe cli search chrome` → stderr 指路、退出码 2、无 GUI 窗口 |
| 端到端 | `scripts/verify.ps1` → `ALL CHECKS PASSED` |
| 单元测试 | `cargo test --workspace`：127 + 279 + 48 全通过 |

没验证：本机 `bash` 在沙箱里起不来（连 `bash --version` 都失败），`scripts/verify.sh` /
`scripts/dev-run.sh` 的改动只做了目视复核；macOS 与 `.app` 打包形态未验证，已记入
`docs/macos-parity-todo.md`。

## 顺带发现，未改动

`crates/app` 编译有 4 条 `never used` 警告（`request_screen_recording_once`、`REGRANT_HINT`、
`main_state`、`main_on_screen`），都是 macOS 分支的既有代码，与本次改动无关，按 AGENTS.md §2
第 2 条只报告、不删除。