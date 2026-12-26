# 插件超时与故障隔离（第 5 项）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-plugin-watchdog.md`、`docs/architecture.md`（执行看门狗）、`docs/verification.md`（插件超时与故障隔离）

## 做了什么

- `crates/jsrt/src/watchdog.rs`（新建）：全局调度线程 + `WatchdogState`（执行代次 / 当前代次 /
  超时标记 / 执行超时毫秒 / 在途能力 id / 作废集合 / 超时拒绝待投递集合 / 终止句柄）。
  `begin_exec` / `finish_exec`、`arm_capability`、`capability_timeout`。
- `crates/jsrt/src/engine.rs`：`run_loop` 登记 `TerminateHandle`；`eval_guarded` / `dispatch_guarded`
  包住入口求值、垫片、事件分发与定时器；被终止后退出事件循环废弃实例；迟到回复按 id 丢弃。
- `crates/jsrt/src/bridge.rs`：`PluginShared.watchdog`、转发方法；异步调用处 `arm_capability`。
- `crates/jsrt/src/lib.rs`：导出 `watchdog` 与 `TerminateHandle`。
- `crates/jsrt/src/runtime.rs`：`pending_capabilities` / `set_exec_timeout_ms` + 4 个集成测试。
- `crates/app/src/cli.rs`：`plugin-run --json` 增加 `exec_timeout` / `capability_timeout`；
  执行超时退出码 `4`（`EXIT_TIMEOUT`）；`capabilities.exit_codes.timeout`；`USAGE` 同步。
- `crates/app/src/pump.rs`：`plugin:error` 增加 `timeout` 字段；前端 `main.plugin.timeout` 文案。
- `scripts/verify.ps1`：死循环插件退出码 4 检查。

## 坑

- 看门狗发出的「超时拒绝」与宿主迟到的回复走同一条 `Reply` 通道，第一版把两者一起按作废 id
  丢弃，Promise 永远挂起（测试报 `["resolved"]`，因为宿主在 600ms 就抢先回包了）。
  两处修：① 记录 `timeout_reports` 集合，超时拒绝先放行、迟到回复才丢；
  ② 测试夹具的慢宿主从 600ms 改成「一直等到测试放行」，保证回包一定晚于超时时刻。
- `capability_timeout` 最初只认整数秒（`as_u64`），而 `efto.ai.chat` 的 `timeoutSecs` 允许小数
  （`0.12`）；改成按 `as_f64` 解析。
- `enter(plugin, cmd, feature)` 的 `feature` 才是插件看到的 `info.payload`，`cmd` 是 `info.code`；
  测试里把 `boom` 塞进 cmd 导致死循环没触发。
- 终止后不调 `cancel_terminate_execution`，isolate 后续任何执行都会立刻失败；在 `run_guarded`
  里被终止时先取消终止状态再返回错误。

## 验证

- `cargo test -p efto-jsrt -- --test-threads=2`：59 passed / 0 failed。
- `cargo test --workspace`：app 164 / core 318 / jsrt 59，0 failed。
- `efto-cli plugin-run wd-loop --wait-ms 5000 --json` → `exec_timeout:true`，退出码 4；
  `plugin-run timestamp-ts` → `ok:true`，退出码 0。
- `scripts/verify.ps1` ALL CHECKS PASSED（含新增 watchdog 检查）；`check-i18n` 660 keys。

## 未验证

- 真实 GUI 里死循环插件的 toast 与主窗口可交互（需真 WebView2 手测）。
- macOS 未复跑。
