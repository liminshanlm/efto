# 上下文识别与动作推荐（第 7 项）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-context-routing.md`、`docs/architecture.md`（上下文识别与动作推荐）、`docs/verification.md`（上下文识别与动作推荐）

## 做了什么

- `crates/core/src/context.rs`（新建）：`ContextKind`（url/json/text/image/file）、
  `ContextSource`（selection/picked_file）、`classify_text` / `is_http_url` / `classify_file`、
  `recommended_actions`、`ContextRefs`（`open_text` / `open_file` / `authorize` / `cancel`）、
  `SessionSummary`（无正文）。8 个单测。
- `crates/app/src/universal.rs`：抽出 `picked_selection(before, after)`，`capture` 与
  `translate_selection` 共用；`open` 建上下文会话（空选区释放旧引用），+1 个单测。
- `crates/app/src/commands.rs`：`actions_data` 增加 `context_kind`/`context_source`/`context_id`；
  `actions_run` 增加 `context_id` 并在执行前按引用授权；`hide_actions` 释放引用；
  新增 `pick_context_files` 与 `ContextPick`；新增 `copy_path` / `reveal` / `preview` 三个动作。
- `crates/app/src/state.rs`：`context_refs` 字段；2 个单测。
- `frontend/actions.js`：传 `context_id`，新增 `preview` / `copy_path` / `reveal` 文案映射。
- 词典 6 个新 key；architecture / help / parity / todo / verification 同步。

## 坑

- `SessionSummary.actions: Vec<&'static str>` 不能 derive `Deserialize`（生命周期冲突）；
  改成 `Vec<String>`，测试断言用 `iter().any(|a| a == "open")`。
- `actions_data` 在锁内不能把 `ActionData` 借用出去：先 `drop(refs)` 再构造返回值。
- `pick_context_files` 最初返回一个不存在的 `actions_data::Summary` 类型，改成自己的 `ContextPick`。
- 文本里的路径若交给 `classify_file` 会变成 File —— 由入口保证只有文件选择框走 `open_file`，
  并加了单测 `text_path_is_never_classified_as_file_context` 守住。

## 验证

- `cargo test -p efto-core context`：8 passed；`cargo test -p efto-app --lib universal`：6 passed；
  `cargo test -p efto-app --lib context`：2 passed。
- `cargo test --workspace`：app 170 / core 334 / jsrt 59，0 failed。
- `scripts/verify.ps1` ALL CHECKS PASSED；`check-i18n` 674 keys；`node --check frontend/actions.js` 通过。

## 未验证

- 真实 GUI 的通用动作菜单逐类型渲染与点选。
- `pick_context_files` 的真实文件选择框交互。
- macOS 未复跑。
