# 2026-12-27 第四阶段集成验收（A/B/C/D 四个任务的合并、审查与复验）

- **Date**: 2026-12-27
- **Status**: done
- **相关**: `docs/specs/2026-12-27-selection-json.md`、`docs/specs/2026-12-27-pipeline-next-menu.md`、`docs/specs/2026-12-27-workflow-editor.md`、`docs/specs/2026-12-27-ocr-translate-handoff.md`、`docs/verification.md`

## 共享文件合并情况（多 Agent 同仓施工）

- `crates/app/src/commands.rs`：B 改 `pipeline_*`（约 3050–3100 行）、A 改 `actions_run`/新增
  `json_action_output` 与测试（约 3600 行起 + 末尾 testing 模块）；C 未改本文件。三块互不重叠，逐块审查无覆盖。
- `crates/app/src/lib.rs`：仅 B 追加 `commands::pipeline_next`（1 行）。
- `crates/app/src/host.rs`：仅 B 在 `("pipeline","offer")` 前注入 emitter（1 行）。
- `frontend/locales/{zh-CN,en-US}.json`：各任务只追加自己的前缀（`main.next.*`、`settings.wf.*`、
  `actions.json.*`），key 数 804、占位符一致；`check-i18n.js` 通过（修掉了任务 A 追加时 `copyDone` 行尾逗号残留的 CR）。
- `docs/macos-parity-todo.md`、`docs/verification.md`、`docs/architecture.md`、`docs/plugin-development.md`、
  `docs/help.{zh-CN,en-US}.md`：四任务各追加一节/一行，无整文件覆盖。
- `scripts/verify.ps1`：B 登记 `check-pipeline-next.js`、A 登记 `check-selection-json.js`，纯 ASCII（非 ASCII 字节 0）。

## 集成时发现并修正

1. **重复实现 → 复用**：`crates/core/src/workflow.rs` 的 `Transform::JsonPretty`（`wf.json.pretty`）
   原来走 `serde_json::Value` 往返，会丢重复键与大整数精度；与 A 的 `json_tool::format_json` 重复。
   现对象/数组走 `json_tool::format_json`（保真），标量 JSON 保持原解析路径（兼容既有语义），
   并在 `json_pretty_formats_and_fails_loudly` 补大整数/重复键断言。
2. **参数命名隐性缺陷**：`actions_run` 前端一直传 `context_id`（snake_case），Tauri 2 默认按 camelCase
   映射，导致 `context_id` 取不到值、过期引用校验被绕过；改为 `#[tauri::command(rename_all = "snake_case")]`
   （与 B 的 `pipeline_bind`/`pipeline_cancel` 同口径），并新增 `copy` 参数支持预览/复制两段式。
3. **契约落文档**：B 冻结的接收入口（`onPluginEnter({code:"pipeline:take", payload:"<id>"})`、
   `pipeline:changed` 事件、`take` 一次性语义）已写入 `docs/plugin-development.md`「下一步菜单与接收入口（冻结契约）」，
   `plugin-sdk/efto.d.ts` 注释同步；任务 D 按此实现（OCR「下一步」→ 翻译领取 → 输入「翻译 确认发送」确认后才发网络）。

## 验证

- `cargo test --workspace`：efo-app 226 / 1 ignored、core 415、jsrt 60，0 failed。
- `scripts/verify.ps1`：exit=0（含 `check-pipeline-next.js` 7 项、`check-selection-json.js` 23 项、`check-i18n.js` 804 keys）。
- 插件：ocr 5/5、translate 1/1、text-beautify 7/7、ai-chat 通过；`plugin-check` 三个改动插件 `ok:true`。
- 性能：`scripts/bench-launcher.ps1 -Probe off` → `ok=true, over_budget_groups=0`。
- 未验证（留用户 GUI 验收）：四份 Spec 的真实窗口交互项；macOS 未复跑；四份 Spec 的 Status 均保持 `approved`。
