# 插件超时与故障隔离

> 2026-12-27 修订：异步能力等待默认上限从 30 秒改为 2 分钟；连续执行 JS 的默认 3 秒与显式期限算法保持不变，见[默认 Agent 与异步等待](2026-12-27-ai-chat-default-agent-and-cap-watchdog.md)。

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P0
- **相关**: [路线图分派索引](../todo.md) 第 5 项，前置编号 无，[架构](../architecture.md)

## 背景与问题

独立线程不能自行结束死循环，超时返回也不代表执行已停止。

## 目标与非目标

限制单次 JS 执行及能力等待，保持其他插件和主搜索可用，不承诺进程级隔离。

## 行为约定

1. 每次进入 JS 绑定执行代次与可跨线程终止句柄，默认连续执行 3 秒超时。空闲 UI 和等待用户输入不计时。
2. 能力请求独立限时，默认 30 秒，已有明确期限沿用。超时拒绝请求并丢弃迟到结果，不宣称撤销外部副作用。

## 边界与失败态

终止后废弃对应实例，释放挂起回调并向 GUI 和 CLI 返回可区分错误。旧计时器不得终止下一次调用。

## 涉及文件

- `crates/jsrt/src/watchdog.rs`（**新建**：`WatchdogState` / `begin_exec` / `finish_exec` /
  `arm_capability` / `capability_timeout` / 全局调度线程，5 个单测）
- `crates/jsrt/src/lib.rs`（导出 `watchdog`、`TerminateHandle`）
- `crates/jsrt/src/bridge.rs`（`PluginShared.watchdog` 字段与转发；异步调用处 `arm_capability`）
- `crates/jsrt/src/engine.rs`（登记 `TerminateHandle`；`eval_guarded` / `dispatch_guarded`；
  被终止后退出事件循环废弃实例；迟到结果按 id 丢弃）
- `crates/jsrt/src/runtime.rs`（`pending_capabilities` / `set_exec_timeout_ms`；4 个集成测试）
- `crates/app/src/cli.rs`（`plugin-run --json` 增加 `exec_timeout` / `capability_timeout`；
  执行超时退出码 `4` 与 `capabilities.exit_codes.timeout`；`USAGE` 同步）
- `crates/app/src/pump.rs`（`plugin:error` 增加 `timeout` 字段）
- `frontend/app.js` + `frontend/locales/{zh-CN,en-US}.json`（超时专用提示 `main.plugin.timeout`）
- `scripts/verify.ps1`（死循环插件退出码 4 检查）
- `docs/architecture.md`、`docs/help.{zh-CN,en-US}.md`、`docs/macos-parity-todo.md`、`docs/todo.md`、`docs/verification.md`

## 验收标准

1. 无限循环在 4 秒内报执行超时，同时另一插件与应用搜索正常。
2. 模拟慢能力只失败一次，迟到回调无效，静置 UI 超过 3 秒仍可交互。
3. 超时后同插件正常入口可重启，连续快速调用无误杀。

## 验证

1. 无限循环在 4 秒内报执行超时，同时另一插件与应用搜索正常：
   - `crates/jsrt/src/runtime.rs` 测试 `infinite_loop_is_terminated_within_four_seconds_and_other_plugin_still_runs`（死循环插件报「执行超时」且另一插件仍能 `copyText('alive')`）。
   - CLI 实跑：`efto-cli.exe plugin-run wd-loop --wait-ms 5000 --json` → `{"exec_timeout":true,...,"errors":1}`，退出码 `4`（夹具 `.agent-tmp/wd-plugin`，已随临时目录清理）；`scripts/verify.ps1` 新增 `watchdog: infinite loop exits 4 with exec_timeout` 通过。
   - 应用搜索（主进程）不受影响：看门狗只在插件线程执行 JS，测试期间主线程 test 继续跑其他用例。
2. 模拟慢能力只失败一次，迟到回调无效，静置 UI 超过 3 秒仍可交互：
   - `slow_capability_fails_once_and_late_reply_is_dropped`（`timeoutSecs: 0.12`；`rejected` 恰一次、不得出现 `resolved`）。
   - `idle_longer_than_exec_timeout_is_not_terminated`（静置 4000ms 无超时事件；之后 `main_message` 仍有 `pong:ping`）。
   - `watchdog::tests::capability_timeout_uses_default_or_explicit`（默认 30s、`timeoutMs`/`timeoutSecs` 沿用、0 忽略、上限 10 分钟）、`capability_calls_track_expire_and_drop_late_results`。
3. 超时后同插件正常入口可重启，连续快速调用无误杀：
   - `plugin_can_restart_after_watchdog_termination`（死循环被终止 → `stop` → `start` → `enter` 得到 `ok:again`）。
   - `rapid_repeated_calls_are_not_mis_killed_by_old_timers`（100ms 间隔连续 20 次，`call:0..19` 全部执行、无超时事件）、`watchdog::tests::generation_makes_stale_timer_inert`。
4. 回归与端到端（PowerShell 脚本实跑）：
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-jsrt -- --test-threads=2"`：59 passed / 0 failed。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：app 164 / core 318 / jsrt 59，0 failed。
   - `efto-cli.exe plugin-run timestamp-ts --wait-ms 400 --json`：`ok:true`、`exec_timeout:false`、退出码 0（正常插件不回归）。
   - `node scripts/check-frontend.js`、`node scripts/check-i18n.js`（660 keys，2 languages）、`node --check frontend/app.js` 通过。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1`：`ALL CHECKS PASSED`。
   - 未验证：真实 GUI 里死循环插件的 toast 文案与主窗口仍可交互（需真 WebView2 手测）；未在 macOS 复跑。

经 PowerShell 脚本跑适用测试和 scripts/verify.ps1，未验完不得标为 done。

## 开放问题

首版仅终止故障实例，自动停用与内存硬限制另议。审批时可指定其他方案。
