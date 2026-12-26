# 启动器性能探针与基线（第 2 项）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-launcher-benchmarks.md`、`docs/architecture.md`（启动器性能探针与基线）、`docs/verification.md`（启动器性能基线与回归）

## 做了什么

- `crates/core/src/bench.rs`（新建）：纯统计层 —— `Sample`（`session/name/ms/ok`）、
  `percentile` 线性插值、`summarize`（按分段名取子集，失败不参与分位）、`SessionTracker`
  （没结束的分段 `close` 时各记一条 `ok=false`）、`combine_pairs`（同会话两段毫秒相加，
  缺任一半按失败）、`BUDGETS` 五档与 `budget_for`。
- `crates/app/src/perf.rs`（新建）：`PerfProbe` 默认关闭；开启才写
  `~/.efto/perf/samples.jsonl`（一行一条 JSONL）。`--probe on|off|auto` 由 `PerfProbe::forced`
  覆盖设置与环境变量；测试用 `with_path` 指向临时目录，不碰 `~/.efto`。
- 采样点：`lib.rs` 进程入口 `mark_process_start` + 装配 `AppData` 后记 `cache_to_searchable`；
  `windows.rs::show_main` 分配匿名会话编号随 `main:show` 下发并记 `wake_dispatch`；
  `frontend/app.js` 在 `main:show` 后记 `wake_focus`，输入事件到 `requestAnimationFrame`
  记 `input_to_frame`，统一走 `commands::perf_report`（只接受四个已知分段名）。
- `cli.rs`：`bench` 子命令（1000 条应用夹具、`--samples/--warmup/--cold/--files/--plugin/--probe/--out`）
  与 `bench-cold-probe`（子进程只做载入设置 + 建索引，父进程计时）。
- `frontend/settings.html` + `settings.js` + `locales/*`：关于页「性能探针」开关。
- `scripts/bench-launcher.ps1`（新建，纯 ASCII）、`scripts/verify.ps1` 加 `bench --probe off` 检查。

## 坑

- `summarize` 最初对传入样本整体算分位与失败数：`SessionTracker` 交出的列表混着别的分段，
  导致 `missing_end_event_counts_as_one_failure` 断言 `g.samples == 0` 失败（实际 1）。
  改为先按 `name` 取子集，失败数也只数本分段。
- `dead_code` 警告：先写了 `record_wake_total` / `take_samples` 却没被调用（总耗时由
  `combine_pairs` 在报告里算），删掉而不是留 `#[allow]`。
- 冷启动不能在同一进程里测：必须另起子进程，否则量的是热缓存。用 `bench-cold-probe`
  子命令而不是 `bench` 自身，避免递归跑完整基准。
- `wake_to_focus` 在 CLI 没有 GUI 通道，**不能编数字**：报告里 `samples: 0` 且
  `untested: ["wake_to_focus"]`，脚本输出也明写未测。

## 验证

- `cargo test -p efto-core bench`：9 passed；`cargo test -p efto-app --lib perf`：3 passed。
- `cargo test --workspace`：app 159 passed / 1 ignored、core 296 passed、jsrt 49 passed，0 failed。
- `scripts/bench-launcher.ps1 -Samples 50 -Warmup 5 -Cold 20 -Plugin reuse -Probe on`：
  `samples_written=90`；`cache_to_searchable` P95 48.9ms、`input_to_frame` P95 3.1ms、
  `plugin_first` P95 0.53ms、`plugin_reuse` P95 0.006ms；`over_budget_groups=0`。
- `-Probe off`：`probe_enabled=false`、`samples_written=0`，样本文件不存在。
- `scripts/verify.ps1`：`ALL CHECKS PASSED`（含新增 bench 检查）；前端与词典守卫通过（646 keys）。

## 未验证

- 真实 WebView2 里 `wake_to_focus` / `input_to_frame` 的端到端采样未量（只有最小桩 + 单测）。
- macOS 未复跑（探针与统计是跨平台 Rust + 纯前端）。
