# 启动器性能基线与回归

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P0
- **相关**: [路线图分派索引](../todo.md) 第 2 项，前置编号 无，[架构](../architecture.md)

## 背景与问题

核心打分耗时不能代表按键到显示的延迟。

## 目标与非目标

提供可重复的本地基准，默认关闭采样，不上传数据。

## 行为约定

1. 记录进程入口到缓存可搜索、热键回调到输入框聚焦、输入到对应列表渲染后下一帧。以会话 ID 关联分段耗时，禁止跨时钟直接相减。
2. 固定千条应用夹具，分冷暖、文件源开关、插件首次及复用，记录硬件、版本、样本数、P50/P95 和失败数。

## 边界与失败态

缺失事件标为失败，GUI 缺席标未测。只存耗时和匿名编号，不采集查询词。

## 涉及文件

- `crates/core/src/bench.rs`（新建：`Sample` / `percentile` / `summarize` / `SessionTracker` / `combine_pairs` / `BUDGETS` + 9 个单测）
- `crates/core/src/lib.rs`（导出 `bench` 模块）
- `crates/core/src/config.rs`（`Settings::perf_probe_enabled`，默认 false）
- `crates/app/src/perf.rs`（新建：`PerfProbe`，写 `~/.efto/perf/samples.jsonl`，3 个单测）
- `crates/app/src/state.rs`（`AppData.perf`）
- `crates/app/src/lib.rs`（进程入口打点、队列装配后记 `cache_to_searchable`、注册 `perf_report`）
- `crates/app/src/windows.rs`（`show_main` 分配匿名会话编号并随 `main:show` 下发、记 `wake_dispatch`）
- `crates/app/src/commands.rs`（`perf_report` 命令、`SettingsPatch.perf_probe_enabled`）
- `crates/app/src/cli.rs`（`bench` 子命令、`bench-cold-probe`、`USAGE` / `capabilities` 同步）
- `frontend/app.js`（`main:show` 记 `wake_focus`、输入到渲染后下一帧记 `input_to_frame`）
- `frontend/settings.html` / `frontend/settings.js`（关于页「性能探针」开关）
- `frontend/locales/{zh-CN,en-US}.json`（3 个新 key）
- `scripts/bench-launcher.ps1`（新建，纯 ASCII）
- `scripts/verify.ps1`（`bench --probe off` 检查）
- `docs/architecture.md`、`docs/help.{zh-CN,en-US}.md`、`docs/macos-parity-todo.md`、`docs/todo.md`、`docs/verification.md`

## 验收标准

1. 同机每组预热 5 次后采 50 次，冷进程独立启动 20 次，输出可比较 JSON。
2. 报告标注建议 P95 预算，缓存启动 500ms、唤起 80ms、输入 50ms、空插件首次 150ms/复用 30ms，超标列出差值。
3. 缺一条结束事件时失败数加一，关闭探针后无样本文件写入。

## 验证

1. 同机每组预热 5 次后采 50 次，冷进程独立启动 20 次，输出可比较 JSON：
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/bench-launcher.ps1 -Samples 50 -Warmup 5 -Cold 20 -Plugin reuse -Probe on -Out target\bench-2.json`：`"ok": true`、`"samples": 50`、`"cold_runs": 20`、`"warmup": 5`、`"fixture_apps": 1000`、`"samples_written": 90`，五组（`cache_to_searchable` 20 个冷进程样本、`input_to_frame` 50、`plugin_first` 20、`plugin_reuse` 20、`wake_to_focus` 0 标未测）全部带 P50/P95。
   - 本机实测（12 线程 Intel64）：`cache_to_searchable` P50 40.2ms / P95 48.9ms；`input_to_frame` P50 1.8ms / P95 3.1ms；`plugin_first` P50 0.35ms / P95 0.53ms；`plugin_reuse` P50 0.003ms / P95 0.006ms；`over_budget_groups: 0`。
   - `crates/core/src/bench.rs` 单测 `percentile_linear_interpolation`、`combine_pairs_adds_by_session_and_counts_missing_half_as_failure`。
2. 建议 P95 预算与超标差值：
   - `bench.rs` 单测 `budgets_are_listed_for_all_five_segments`（500/80/50/150/30ms 与未知分段 None）、`summarize_splits_failures_and_flags_over_budget`（P95 83ms 超 50ms 预算时 `over_by_ms > 30`）、`within_budget_has_no_over_by_and_unknown_name_no_budget`。
   - 报告 JSON 每组的 `budget_ms` 与 `over_by_ms` 字段随组输出；本轮实测全在预算内（`over_by_ms: null`）。
3. 缺结束事件失败数加一、探针关闭不写样本：
   - `crates/core/src/bench.rs` 单测 `missing_end_event_counts_as_one_failure`（`SessionTracker` 未结束分段 `close` 后 `failures == 1`）、`orphan_end_is_failure_not_silently_dropped`、`close_keeps_other_sessions_pending`。
   - `crates/app/src/perf.rs` 单测 `disabled_probe_writes_nothing`（关闭时样本文件不存在）、`enabled_probe_appends_jsonl_without_query_text`（JSONL 两行且无 `query` 字段）、`session_ids_are_anonymous_and_increasing`。
   - CLI 实跑：`bench --probe off` 后 `~/.efto/perf/samples.jsonl` 不存在，报告 `"probe_enabled": false` / `"samples_written": 0`；`scripts/verify.ps1` 新增 `==> bench --probe off (no samples written)` 通过。
   - 样本文件实查：`{"session":"s1","name":"input_to_frame","ms":1.5668,"ok":true}`，90 行中不含任何查询词或路径。
4. 回归与端到端（PowerShell 脚本实跑）：
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：app 159 passed / 1 ignored、core 296 passed、jsrt 49 passed，0 failed。
   - `node --check frontend/{app,settings}.js`、`node scripts/check-frontend.js`、`node scripts/check-i18n.js`（646 keys，2 languages）、`node scripts/check-query-consistency.js`（16 项）通过。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1`：`ALL CHECKS PASSED`。
   - 未验证：`wake_to_focus` 与前端 `input_to_frame` 的真实 GUI 采样链路只在代码与单测层面确认（CLI 无 GUI，`untested` 字段如实标注 `wake_to_focus`）；未在 macOS 复跑。

经 PowerShell 脚本跑适用测试和 scripts/verify.ps1，未验完不得标为 done。

## 开放问题

首版预算只告警，待同机基线稳定后再决定是否阻断。审批时可指定其他方案。
