# 本地查询习惯学习（第 3 项）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-query-learning.md`、`docs/architecture.md`（本地查询习惯学习）、`docs/verification.md`（本地查询习惯学习）

## 做了什么

- `crates/core/src/query_learning.rs`（新建）：`normalize_word`（仅 1–16 位字母数字，中文词也算）、
  `QueryLearning`（`record_success` / `count` / `clear` / `prune` / `load_from`），文件
  `~/.efto/query_learning.json`，30 天窗口、500 词 LRU、坏 JSON 回空表并记诊断。
- `crates/core/src/search/service.rs`：`apply_query_learning` —— 只对 `ItemKind::App` 且
  `reason` 相同的行、在它们原本占用的槽位间按近 30 天次数稳定降序重排；零计数快路径原样返回。
- `crates/app/src/state.rs`：`query_learning` 字段（默认关时不加载）、`record_query_success`、
  `clear_query_learning`、`apply_query_learning_enabled`；`AppData::search` 出口调用重排。
- `crates/app/src/commands.rs`：`invoke_hit` 增加可选 `query`（前端传 `q.value`），仅
  `Launch` 成功分支记录；新增 `clear_query_learning` / `query_learning_status`；
  `SettingsPatch.query_learning_enabled`。
- `crates/app/src/cli.rs`：`cmd_search` 出口走同一个 `apply_query_learning`，CLI/GUI 一致。
- 前端：常规页「查询习惯」分组（开关、清空按钮、词数展示），3 个词典 key 组。

## 坑

- `check-frontend.js` 用文本启发式把 `SearchHit::new(ItemKind::X ... HitPayload::CopyText {`
  的相邻出现当"复制型构造点"。新写的测试夹具把 `CopyText` 写在 `ItemKind::File` 之后，
  守卫误判 `file` 行需要进 `isCopy`，连带报 app 行。做法：测试夹具里先把 payload 绑到局部变量，
  再传给 `SearchHit::new`，构造点文本不连续 —— 不改守卫规则，也不改产品代码。
- `record_success` 原本先 `entry.targets.entry(...)` 再判断合法性，导致不合格词留下空条目；
  必须先 `normalize_word` 返回 `Option`，不合格直接 `false` 不落任何结构。
- 词数上限淘汰要稳定可测：`min_by(last_ts)` 在多词同 `last_ts` 时结果取决于 HashMap 迭代序，
  所以文件用 `BTreeMap` 且比较时再按词名 tie-break。
- 重排不能按"整表 sort"实现：那样非应用行会被挤走。必须先记下同 `reason` 的 App 槽位下标，
  通过下标写回，非 App 位置天然不动。

## 验证

- `cargo test -p efto-core query_learning`：7 passed；`cargo test -p efto-core learning`：12 passed；
  `cargo test -p efto-app --lib query_learning`：2 passed。
- `cargo test --workspace`：app 161 passed / 1 ignored、core 308 passed、jsrt 49 passed，0 failed。
- `node scripts/check-frontend.js`、`node scripts/check-i18n.js`（654 keys）、`node --check`
  通过；`scripts/verify.ps1` ALL CHECKS PASSED。
- `efto-cli search "notepad" --limit 3 --json`（开关关闭）顺序与改动前一致。

## 未验证

- 真实 GUI 手测（启动应用 → 下次搜索顺序变化）：依赖真实启动与 30 天窗口，未做。
- macOS 未复跑。
