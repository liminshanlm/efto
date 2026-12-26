# 上下文识别与动作推荐

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P1
- **相关**: [路线图分派索引](../todo.md) 第 7 项，前置编号 无，[架构](../architecture.md)

## 背景与问题

通用动作已有选区抓取，文件缓冲也有显式输入，缺少共同的类型判定。

## 目标与非目标

复用现有入口提供本地分类，不后台读取剪贴板，不改划词翻译快捷键。

## 行为约定

1. 仅在通用动作热键或显式选取文件后创建会话，包含来源、类型和不透明引用。文件只接受真实文件选择，文本路径不自动读盘。
2. 整串合法 HTTP(S) 地址、可完整解析的 JSON 对象或数组优先于普通文本。文件按现有元数据区分图片和普通文件。保留复制等兜底动作。

## 边界与失败态

选区抓取失败不复用旧剪贴板。取消释放引用，推荐阶段不给插件正文，执行时再校验授权。

## 涉及文件

- `crates/core/src/context.rs`（**新建**：`ContextKind` / `ContextSource` / `classify_text` /
  `is_http_url` / `classify_file` / `recommended_actions` / `ContextRefs` / `SessionSummary`，8 个单测）
- `crates/core/src/lib.rs`（导出 `context`）
- `crates/app/src/state.rs`（`context_refs` 字段 + 2 个单测）
- `crates/app/src/universal.rs`（`picked_selection` 判据；`capture`/`translate_selection` 共用；
  `open` 建上下文会话，空选区释放旧引用 + 1 个单测）
- `crates/app/src/commands.rs`（`actions_data` 增加 `context_kind`/`context_source`/`context_id`；
  `actions_run` 增加 `context_id` 并按引用校验；`hide_actions` 释放引用；
  `pick_context_files` + `ContextPick`；`copy_path`/`reveal`/`preview` 三个动作）
- `crates/app/src/lib.rs`（注册 `pick_context_files`）
- `frontend/actions.js`（传 `context_id`；新动作文案 `preview`/`copy_path`/`reveal`）
- `frontend/locales/{zh-CN,en-US}.json`（6 个新 key）
- `docs/architecture.md`、`docs/help.{zh-CN,en-US}.md`、`docs/macos-parity-todo.md`、`docs/todo.md`、`docs/verification.md`

## 验收标准

1. URL、JSON、普通文本、图片、文件分别命中预期动作，残缺 JSON 退回文本。
2. 模拟抓取超时且剪贴板有旧值，不生成旧内容推荐。
3. 取消后旧引用失效，普通唤起和划词翻译路径不变。

## 验证

1. URL、JSON、普通文本、图片、文件分别命中预期动作，残缺 JSON 退回文本：
   - `crates/core/src/context.rs` 单测 `classifies_url_json_and_text_in_order`（`https://example.com/a?b=1` → Url；`{"a":1}`、`[1,2,3]` → Json；`{"a":1`、`[1,2,` → Text；`123`、`"hi"`、`ftp://…`、`www.…`、含空格 URL → Text；空白 → None）、`classifies_image_and_plain_files_by_extension`（`.png`/`.JPG` → Image；`.pdf`/无扩展名 → File）。
   - `recommended_actions_per_kind_keep_copy_fallback`（URL 含 open/copy；JSON/Text 含 copy 不含 open；Image 含 preview/copy_path；File 不含 preview 但含 open/copy_path；translate/ai 只在文本且可用时出现）。
   - `state::tests::text_path_is_never_classified_as_file_context`（选区文本是 `C:\Windows\System32\notepad.exe` → Text 而非 File）。
2. 模拟抓取超时且剪贴板有旧值，不生成旧内容推荐：
   - `crates/app/src/universal.rs` 单测 `failed_capture_with_stale_clipboard_yields_nothing`（`picked_selection(stale, stale) == ""`；空选区不建会话、`refs.current()` 为空）。
   - `context::tests::failed_selection_does_not_create_session_or_reuse_old_state`（空串与空白都不建会话、不留活动引用）。
3. 取消后旧引用失效，普通唤起和划词翻译路径不变：
   - `context::tests::cancel_releases_ref_and_invalidates_old_ids`（取消返回 id、旧 id `authorize` 报已取消/过期、新会话 id 更大且旧 id 仍失效）。
   - `state::tests::context_session_cancel_invalidates_old_reference`（宿主同一份 `ContextRefs` 语义）。
   - `authorize_rejects_action_not_valid_for_kind`（JSON 拒绝 open、普通文件拒绝 preview）。
   - 普通唤起/划词翻译：`universal::tests::open_only_for_link_or_existing_path`、`translate_and_ai_are_opt_in_with_selection`、`prefill_carries_trigger_and_text`、`prefill_issues_have_distinct_reasons` 仍通过；`translate_selection` 只把判据换成 `picked_selection`，提示与预填逻辑未改。
4. 回归与端到端（PowerShell 脚本实跑）：
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-core context"`：8 passed；`test -p efto-app --lib universal`：6 passed；`test -p efto-app --lib context`：2 passed。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：app 170 / core 334 / jsrt 59，0 failed。
   - `node scripts/check-frontend.js`、`node scripts/check-i18n.js`（674 keys，2 languages）、`node --check frontend/actions.js` 通过。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1`：`ALL CHECKS PASSED`。
   - 未验证：真实 GUI 的通用动作菜单逐类型渲染与点选（需真 WebView2 手测）；`pick_context_files` 的真实文件选择框交互；未在 macOS 复跑。

经 PowerShell 脚本跑适用测试和 scripts/verify.ps1，未验完不得标为 done。

## 开放问题

先开放五类，避免宽松识别产生误推荐。审批时可指定其他方案。
