# 应用增量索引与失败恢复

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P1
- **相关**: [路线图分派索引](../todo.md) 第 4 项，前置编号 无，[架构](../architecture.md)

## 背景与问题

已有磁盘缓存和定时重建，安装卸载到搜索可见仍有延迟。

## 目标与非目标

补齐 Windows 变更监听，复用现有来源和去重规则，不增加全盘扫描。

## 行为约定

1. 先载入缓存，后台监听开始菜单目录和已索引的注册表来源。500ms 合并突发事件，按路径或来源更新。
2. 后台构建快照并按代次原子替换，复用 resolve_key 合并，删除快捷方式时保留其他有效来源。

## 边界与失败态

溢出时补扫，监听失败回退现有定时策略并提示。扫描失败保留旧快照，完整扫描确认合法空集时允许清空。

## 涉及文件

- `crates/core/src/apps/watch.rs`（**新建**：`dir_fingerprint` / `scan_dir` / `IncrementalIndex` /
  `GenerationBoard` / `merge_with_untouched_sources` / `registry_fingerprint` / `rescan_registry`，
  11 个单测）
- `crates/core/src/apps/mod.rs`（导出 `watch`）
- `crates/app/src/state.rs`（`index_generation` 代次门、`index_watch` 状态、`commit_index_snapshot`、`rebuild` 走代次门，3 个单测）
- `crates/app/src/lib.rs`（`spawn_index_watch`：1 秒轮询 + 500ms 合并 + 按代次提交）
- `crates/app/src/commands.rs`（`index_status` 增加 `watch` 字段）
- `frontend/settings.html` / `frontend/settings.js`（索引页「变更监听」行，显示运行/回退原因）
- `frontend/locales/{zh-CN,en-US}.json`（5 个新 key）
- `docs/architecture.md`、`docs/help.{zh-CN,en-US}.md`、`docs/macos-parity-todo.md`、`docs/todo.md`、`docs/verification.md`

## 验收标准

1. 临时目录新增、改名、删除后 5 秒内可查正确结果，未变来源不重扫。
2. 同目标双来源删除其一仍可启动，事件风暴后与全量结果一致。
3. 注入访问拒绝及旧扫描晚到，内存和磁盘缓存均不倒退。

## 验证

1. 临时目录新增、改名、删除后 5 秒内可查正确结果，未变来源不重扫：
   - `apps::watch::tests::add_rename_delete_is_visible_within_one_poll`（新增/改名/删除各一轮 `poll` 即反映；`scans` 计数证明只有变化目录被重扫）。
   - `poll_rescans_only_changed_dirs_and_merges_new_entries`（只动 d1 时 `out.rescanned == [d1]`、`out.skipped == [d2]`、`scans.len() == 1`）、`repeated_poll_without_changes_is_a_noop`（连续 5 轮无变化不重扫不标记变化）、`fingerprint_changes_on_add_rename_delete`。
   - 宿主侧：`state::tests::incremental_poll_makes_new_shortcut_searchable_through_host_snapshot`（临时目录新增 `.url` 后 `d.search("zzz widget")` 立即命中 `Zzz Widget`）。
   - 真实 GUI 的时限：轮询间隔 1 秒 + 合并窗口 500ms（`COALESCE_MS`），最坏约 1.5 秒一周期，远小于 5 秒；GUI 端未做自动化实测。
2. 同目标双来源删除其一仍可启动，事件风暴后与全量结果一致：
   - `deleting_one_of_two_sources_keeps_target_launchable`（先菜单 + 注册表同 exe 合并为 1 条；删一侧后另一来源仍可启动，source 正确）。
   - `incremental_result_matches_full_rebuild_after_changes`（批量删+改名+新增后，增量结果的 id 集合与全量重建排序后完全相等）。
   - `merge_keeps_untouched_sources_and_does_not_resurrect_deleted_watched_entries`（被监听来源删掉的条目不得从旧快照补回；注册表/system 来源保留；注册表重扫结果整体替换）。
3. 注入访问拒绝及旧扫描晚到，内存和磁盘缓存均不倒退：
   - `poll_keeps_old_entries_when_scanner_denies_access`（扫描器返回 `AccessDenied` → `out.changed == false`、旧条目保留 `Alpha`）、`scan_dir_reads_url_shortcuts_and_reports_denied`（不可读目录报错而不是空集）、`poll_allows_clearing_when_scan_confirms_empty`（确认空集才允许清空）。
   - `stale_generation_commit_is_rejected`（新代次先落地后，旧代次 `commit` 返回 false，`current()` 不变）、`state::tests::stale_index_generation_does_not_overwrite_newer_snapshot`（旧代次提交被拒，`d.index.read().len()` 不变）。
   - 设置页「变更监听」在 `watch.watching == false` 时显示回退原因（`index_status` 的 `watch` 字段）。
4. 回归与端到端（PowerShell 脚本实跑）：
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-core apps::watch"`：11 passed / 0 failed。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：app 164 / core 319 / jsrt 49，0 failed。
   - `node scripts/check-frontend.js`、`node scripts/check-i18n.js`（659 keys，2 languages）通过。
   - `efto-cli.exe index --json`：874 条（`start_menu 179 / desktop 39 / registry 56 / dir_scan 1091 / system 14`），缓存重建正常。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1`：`ALL CHECKS PASSED`。
   - 未验证：真实 GUI 下「新建开始菜单快捷方式 5 秒内搜到」与「监听失败回退提示」的可视手测；未在 macOS 复跑（无 Windows 注册表来源，mac 的 `.app` 目录同样走只按路径列目录的逻辑）。

经 PowerShell 脚本跑适用测试和 scripts/verify.ps1，未验完不得标为 done。

## 开放问题

建议刷新间隔为 0 时连同监听关闭，保留手动刷新。审批时可指定其他方案。
