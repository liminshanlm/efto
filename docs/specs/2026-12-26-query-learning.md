# 本地查询习惯学习

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P0
- **相关**: [路线图分派索引](../todo.md) 第 3 项，前置编号 无，[架构](../architecture.md)

## 背景与问题

全局频次不能表达同一用户对不同缩写的偏好。

## 目标与非目标

只调整已有应用候选的相对顺序，不扩展召回或改变特殊来源入口。

## 行为约定

1. 仅对去首尾空格、转小写后 1–16 位字母数字的查询，在应用启动成功后按词和稳定目标 ID 计数。设置可关闭并清空。
2. 同词同匹配等级内按近 30 天成功次数降序重排，只交换应用占用的位置，同分沿用原序。显式固定优先。

## 边界与失败态

不保存命令、路径、插件参数和失败记录。最多 500 个词，淘汰最久未用项。存储异常回退原序并记录诊断。

## 涉及文件

- `crates/core/src/query_learning.rs`（**新建**：`normalize_word` / `QueryLearning`，7 个单测）
- `crates/core/src/lib.rs`（导出模块）
- `crates/core/src/config.rs`（`Settings::query_learning_enabled`，默认 false）
- `crates/core/src/search/service.rs`（`apply_query_learning` + 5 个单测）
- `crates/app/src/state.rs`（`query_learning` 字段、`record_query_success` / `clear_query_learning` / `apply_query_learning_enabled`，`AppData::search` 出口重排，2 个单测）
- `crates/app/src/commands.rs`（`invoke_hit` 增加可选 `query`、启动成功分支记录；`clear_query_learning` / `query_learning_status` 命令；`SettingsPatch.query_learning_enabled`）
- `crates/app/src/cli.rs`（`search` 出口同样重排，与 GUI 同一函数）
- `crates/app/src/lib.rs`（注册新命令）
- `frontend/app.js`（`invoke_hit` 带上传当前输入 `q.value`）
- `frontend/settings.html` / `frontend/settings.js`（常规页「查询习惯」开关、清空按钮、词数展示）
- `frontend/locales/{zh-CN,en-US}.json`（8 个新 key）
- `docs/architecture.md`、`docs/help.{zh-CN,en-US}.md`、`docs/macos-parity-todo.md`、`docs/todo.md`、`docs/verification.md`

## 验收标准

1. 固定时钟下 v 连续选择次位应用两次后升首位，其他词的学习计数不变。
2. 31 天后、关闭或清空后恢复基础排序，重启保留未过期记录。
3. 精确匹配不被模糊结果超越，文件、时间、计算、插件位置不变。

## 验证

1. 固定时钟下 `v` 连续选择次位应用两次后升首位，其他词的学习计数不变：
   - `crates/core/src/query_learning.rs` 单测 `counts_per_word_and_target_within_window`（同词同目标 2 次、别目标 0、别词 0、大小写归一、31 天后 0）。
   - `crates/core/src/search/service.rs` 单测 `learning_promotes_second_app_after_two_successes`（初始 `[app-a, app-b]`，两次记录后 `out[0].id == "app-b"`；换词 `x` 仍 `[app-a, app-b]`）。
   - `learning_ties_keep_original_order`（同分沿用原序）。
2. 31 天后、关闭或清空后恢复基础排序，重启保留未过期记录：
   - `learning_expires_after_31_days_and_clears`（`now + 31*DAY_SECONDS` 恢复 `app-a` 在前；传 `None` 关闭恢复；`clear()` 后恢复）。
   - `query_learning::tests::persists_across_restart_and_survives_bad_json`（写盘再 `load_from` 仍有计数；坏 JSON 回空表不 panic）。
   - `lru_evicts_oldest_word_beyond_500`（第 501 词进来淘汰最久未用的 `w0`，其余保留）、`prune_drops_words_with_only_expired_stamps`。
3. 精确匹配不被模糊结果超越，文件、时间、计算、插件位置不变：
   - `learning_keeps_exact_above_fuzzy_and_other_sources_fixed`（模糊行 10 次成功仍在 `exact` 之后；`file:1` 第 3、`calc:1` 第 4 位置不变）。
   - `learning_leaves_non_app_slots_untouched_even_between_apps`（`plugin:x` 夹在两个应用中间不动，两个应用槽位互换）。
4. 边界（不合格词与开关默认值）：
   - `normalize_accepts_only_short_alphanumeric_words`、`record_ignores_bad_words_and_empty_targets`：命令 `> ipconfig`、路径 `C:\Users\a`、插件参数 `git:status`、带空格、17 位、空串均拒绝；16 位与中文词接受。
   - `state::tests::query_learning_disabled_by_default_and_records_nothing`（默认关，记录后仍为空）、`query_learning_rejects_commands_paths_and_params_even_when_enabled`（即使开启也拒绝上述不合格输入）。
5. 回归与端到端（PowerShell 脚本实跑）：
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-core learning"`：12 passed / 0 failed；`test -p efto-core query_learning`：7 passed。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：0 failed（见本轮最终记录）。
   - `node scripts/check-frontend.js`、`node scripts/check-i18n.js`（654 keys，2 languages）、`node --check frontend/{app,settings}.js` 通过。
   - `efto-cli.exe search "notepad" --limit 3 --json`（开关关闭）结果与改动前一致（`Notepad--` / `Notepad` 两行顺序未变）。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1`：`ALL CHECKS PASSED`。
   - 未验证：真实 GUI 里「启动应用 → 下次搜索顺序变化」的手测（依赖真实启动与 30 天窗口）；未在 macOS 复跑。

经 PowerShell 脚本跑适用测试和 scripts/verify.ps1，未验完不得标为 done。

## 开放问题

建议用户主动开启，降低本地输入留存风险。审批时可指定其他方案。
