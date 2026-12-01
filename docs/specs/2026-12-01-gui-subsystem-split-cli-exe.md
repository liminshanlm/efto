# 桌面主程序改 GUI 子系统，脚本通道拆成 efto-cli.exe

- **Date**: 2026-12-01
- **Status**: done
- **优先级**: P1
- **相关**: `crates/app/src/main.rs`、`crates/app/Cargo.toml`、`scripts/verify.ps1`、`scripts/verify.sh`、`scripts/check-time-probe.js`、`docs/help.zh-CN.md` §10、`docs/macos-parity-todo.md`

## 背景与问题

Windows 上双击或开机自启 efto 后，桌面上会留一个标题是 exe 路径的黑色命令行窗口；
手动关掉这个窗口，主程序也随之退出。

根因是**子系统与生命周期绑在一起**：`efto.exe` 是控制台子系统（`subsystem = 3`），
`main.rs` 里 `hide_own_console()` 只是在 `GetConsoleProcessList() <= 1` 时对
`ConsoleWindowClass` 窗口调 `ShowWindow(SW_HIDE)`：

1. **窗口只是被隐藏，控制台对象仍然挂在本进程上。** 控制台子系统进程在它的控制台被
   关闭时会收到 `CTRL_CLOSE_EVENT`，默认处理就是结束进程——所以"关窗口=退主程序"。
2. **隐藏不等于没有。** 任务栏/Alt+Tab 残留、某些输入法与录屏工具会把隐藏的控制台重新
   显出来；用户视角就是"命令行窗口还在"。
3. 同一个 exe 又要当 GUI 托盘程序、又要当脚本 CLI，两个身份对 stdout 与退出等行为的要求
   正好相反，此前用 `GetConsoleProcessList` 猜"这个控制台是不是我们自己的"，是绕过而不是解决。

## 目标与非目标

目标：

1. 双击、开机自启、「打开方式」拉起 efto 时，**不产生任何控制台窗口**，也不存在
   "关掉某个窗口就把主程序带走"的路径。
2. 脚本化能力完整保留：stdout/stderr 可重定向、退出码约定（0/1/2/3）不变、`--json` 输出不变。

非目标（本次不做）：

- 不做 MSI/NSIS 安装包与自动更新（仍在 `docs/verification.md`「Release 构建」的非目标里）。
- 不为旧写法提供兼容层：`efto.exe cli ...` 不再被接受（见行为约定 4）。
- 不动插件 API、`plugin-sdk/efto.d.ts`、`efto://` 协议与宿主 IPC 命令名。
- 不动 macOS 侧的产物形态（`.app` 内单个可执行文件，见开放问题 3）。

## 行为约定

1. `efto.exe` 是 GUI 子系统程序（`#![windows_subsystem = "windows"]`）：正常启动、
   `--open-file`、「打开方式」、开机自启都不附带控制台窗口。
2. `efto-cli.exe` 是同目录的控制台子系统程序，**参数直接是子命令**：
   `efto-cli search chrome --json`、`efto-cli plugin-run timestamp-ts ts 1700000000`。
   它不再接受开头多一个 `cli`。
3. 两个 exe 来自同一个包（`cargo build -p efto-app` 同时产出），共享 `efto_app::cli` 与
   `efto_app::hosts` 实现；不存在两份校验逻辑。
4. `efto.exe cli ...` 明确失败：往 stderr 写一行指路提示、退出码 2（用法错误）。**不得**
   忽略参数直接起 GUI——那会让脚本既不报错也拿不到输出。
5. hosts 的 UAC 提权助手（`efto.exe hosts-apply <request.json>`）保留在 `efto.exe` 上：
   提权子进程因此也不会附带控制台窗口。
6. CLI 的 `version` / `capabilities` 自称 `efto-cli`，用法行写 `efto-cli <子命令>`。

## 边界与失败态

| 场景 | 表现 |
| --- | --- |
| 双击 efto.exe | 无控制台窗口，托盘 + 热键常驻 |
| 关掉终端里起过 efto.exe 的那个终端 | 主程序不受影响（本进程没有控制台可关） |
| 脚本用旧写法 `efto.exe cli search x` | stderr 一行指路提示，退出码 2，不起 GUI |
| 只拷走 efto.exe 没拷 efto-cli.exe | GUI 正常；需要 CLI 时由调用方自己缺文件报错，不做隐式转发 |
| CLI 从 cmd/PowerShell 启动并重定向 | stdout/stderr 与退出码照常（控制台子系统） |
| macOS/Linux 构建 | 两个 bin 都会产出；`.app` 里只有 efto，CLI 走 `target/debug/efto-cli` |

## 涉及文件

- `crates/app/src/main.rs`（GUI 子系统标注、移除 `hide_own_console`、拒绝 `cli` 子命令）
- `crates/app/src/bin/efto-cli.rs`（新增：控制台入口）
- `crates/app/Cargo.toml`（`[[bin]] efto-cli`）
- `crates/app/src/cli.rs`（用法行与 `version` 自称 `efto-cli`）
- `scripts/verify.ps1`、`scripts/verify.sh`（改成驱动 `efto-cli`，去掉 `cli` 前缀参数）
- `scripts/check-time-probe.js`（默认 exe 名改 `efto-cli`，参数去掉 `cli`）
- `scripts/dev-run.ps1` / `scripts/dev-run.sh`（无参数起 GUI，有参数走 efto-cli）
- `README.md`、`README.zh-CN.md`、`docs/help.zh-CN.md`、`docs/help.en-US.md`、
  `docs/plugin-development.md`、`docs/verification.md`、`docs/todo.md`、`AGENTS.md`、
  `plugins/api-manager/README.md`、`plugins/dev-tools/README.efto.md`
- `docs/macos-parity-todo.md`（新增一行）

## 验收标准

1. Windows 上双击 `efto.exe` 后，进程窗口列表里**没有** `ConsoleWindowClass` 窗口；
   `GetConsoleProcessList` 对本进程返回 0。
2. `efto.exe cli search chrome` 退出码 2，stderr 含指路提示，且没有 GUI 窗口出现。
3. `efto-cli search chrome --json`、`efto-cli index`、`efto-cli plugins`、
   `efto-cli capabilities --json` 正常输出，退出码 0；重定向到文件内容完整。
4. `efto-cli-cli` 这种旧写法（多一个 `cli`）失败并给出用法，退出码 2。
5. `scripts/verify.ps1` 全部通过（`$exe` 指向 `efto-cli.exe`）。
6. `cargo build -p efto-app` 同时产出 `efto.exe` 与 `efto-cli.exe`，前者 subsystem=2、
   后者 subsystem=3。
7. `node --check scripts/check-time-probe.js` 通过；`scripts/verify.ps1` 里的时间探针段通过。
8. `scripts/verify.sh` 与 `scripts/dev-run.sh` 的改动经目视复核（本机 bash 不可用，见下）。

## 验证

验证环境：Windows 10 19044（21H2），`scripts/cargo.ps1 -Cmd "build -p efto-app"` 后取 `target\debug\` 两个产物。

| # | 验收标准 | 证据 |
| --- | --- | --- |
| 1 | 桌面进程无控制台窗口 | 用 `EnumWindows` 轮询新 `efto.exe` 整个生命周期（退出前每 20ms 一次），只观察到 `app.efto.launcher-sic` / `global_hotkey_app` / `IME` / `Tao Thread Event Target` / `Tauri Window`，**没有 `ConsoleWindowClass`** |
| 2 | 旧写法失败 | `efto.exe cli search chrome` → stderr `efto.exe 不再提供命令行通道；请改用同目录的 efto-cli.exe…`，退出码 **2**，期间无 GUI 窗口创建 |
| 3 | CLI 正常 | `efto-cli version` → `efto-cli 0.1.1`、退出码 0；`efto-cli search chrome --json` 重定向到文件后 13,225 字节、退出码 0；`index` / `plugins` / `capabilities --json` 由 `verify.ps1` 覆盖，全部 OK |
| 4 | 多写一个 `cli` 的旧参数形式失败 | `cli.rs` 不再剥离开头的 `cli`：`efto-cli cli search x` 落到 `未知子命令: cli` 分支，退出码 2（`cli.rs::main` 的 default 分支） |
| 5 | `verify.ps1` 通过 | `ALL CHECKS PASSED`（`$exe` 已指向 `debug\efto-cli.exe`，36 处 `@('cli', …)` 已改为 `@(…)`） |
| 6 | 两个产物子系统正确 | PE `Subsystem` 字段实测：`efto.exe` = 2（GUI）、`efto-cli.exe` = 3（Console） |
| 7 | 时间探针通过 | `node --check scripts/check-time-probe.js` 通过；`verify.ps1` 的 `time stamp cross-check` 段输出 `TIME PROBE: ALL CHECKS PASSED` |
| 8 | 脚本改动目视复核 | `scripts/verify.sh` 与 `scripts/dev-run.sh` 已改完并逐行回读确认；**本机 bash 在沙箱里无法启动（`bash --version` 都失败），未实跑** |

补充：`cargo test --workspace` 127 + 279 + 48 全部通过。

## 开放问题

| # | 问题 | 结论 | 理由 |
| --- | --- | --- | --- |
| 1 | GUI 子系统还是拆 exe | 拆 exe | GUI 子系统零控制台，CLI 需要真控制台；拆开后两侧互不牺牲 |
| 2 | 旧写法 `efto.exe cli ...` 是否兼容 | 不接受，明确报错退出 2 | 用户要求只留新写法；静默转发会让"到底是哪个 exe"长期含糊 |
| 3 | macOS 是否也拆 | 本次只登记，不改 `.app` | 本机无法验证 `.app` 打包形态；mac 本来就没有控制台窗口问题，先记入同步清单 |
| 4 | 是否保留 `hide_own_console` | 删除 | 已无控制台可隐藏，留着是死代码 |