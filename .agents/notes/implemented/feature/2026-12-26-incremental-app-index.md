# 应用索引增量更新与失败恢复（第 4 项）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-incremental-app-index.md`、`docs/architecture.md`（应用索引增量更新）、`docs/verification.md`（应用索引增量更新与失败恢复）

## 做了什么

- `crates/core/src/apps/watch.rs`（新建）：目录指纹（路径+修改时间毫秒+长度拼串）、
  `IncrementalIndex`（只重扫指纹变化的目录）、`GenerationBoard`（代次门）、
  `merge_with_untouched_sources`、`registry_fingerprint` / `rescan_registry`、`COALESCE_MS = 500`。
- `crates/app/src/state.rs`：`index_generation`、`index_watch` 状态、`commit_index_snapshot`
  （只接受更大代次；落盘失败只记日志）、`rebuild` 也代次门。
- `crates/app/src/lib.rs::spawn_index_watch`：1 秒轮询；变化后睡 500ms 再取最终状态；
  合并未被监听的来源后按代次提交；监听失败置 `watching=false` 并记原因。
- `crates/app/src/commands.rs::index_status` 增加 `watch` 字段；设置页「索引 → 变更监听」展示。
- `refresh_interval_secs == 0` 时连同监听关闭（spec 开放问题默认方案）。

## 坑

- `GenerationBoard::begin` 最初写成 `current + 1`：同一轮里连续两次 begin 拿到同一个号，
  单测 `stale_generation_commit_is_rejected` 立刻暴露。改成独立自增的 `issued` 发号器。
- `.url` 快捷方式的启动目标是 URL 本身，按"目标路径是否在目录下"判断来源归属会漏删/误删；
  改为**按来源划分**（增量器按目录各自持有条目，合并时只保留非被监听来源）——
  一开始写的 `replace_dir_entries` 因此被整体删掉。
- 宿主级测试曾通过 `commit_index_snapshot` 写入真实 `~/.efto/app-index.json`（把 874 条换成 1 条夹具）。
  加了 `persist=false` 的内部提交入口给测试用，并重新跑 `efto-cli index` 恢复缓存的 874 条。
- 改名测试一开始断言"旧名不得残留"，但 `.url` 的显示名来自文件内 `FriendlyName`（不随文件名变），
  断言本身错；改为与全量重建的 id 集合比对。

## 验证

- `cargo test -p efto-core apps::watch`：11 passed；`cargo test -p efto-app --lib incremental`：1 passed；
  `cargo test -p efto-app --lib index`：4 passed。
- `cargo test --workspace`：app 164 / core 319 / jsrt 49，0 failed。
- `node scripts/check-frontend.js`、`node scripts/check-i18n.js`（659 keys）通过；
  `scripts/verify.ps1` ALL CHECKS PASSED；`efto-cli index --json` 874 条。

## 未验证

- 真实 GUI：「新建开始菜单快捷方式 5 秒内搜到」、「监听失败回退提示」的可视手测。
- macOS：注册表来源为空，`.app` 目录监听未接；未复跑。
