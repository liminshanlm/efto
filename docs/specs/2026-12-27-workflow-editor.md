# 重复可自动化 · 工作流编辑与试运行

- **Date**: 2026-12-27
- **Status**: approved
- **优先级**: P0
- **相关**: [分派索引](../todo.md) C、[既有规格](2026-12-26-light-workflows.md)

## 背景与问题

工作流插件提示到设置新建，宿主已有增删改查和运行命令，缺少对应编辑页。

## 目标与非目标

设置中完成创建、修改、复制、删除、运行和取消。复用现有文本动作目录，不引入图形引擎、任意命令或后台调度。

## 行为约定

1. 从设置导航和插件空状态进入同一工作流页。workflow_state 提供目录、列表与步骤上限。可从空白或「去空白→格式化 JSON」模板开始。
2. 编辑名称和触发词，增删、移动 1–10 步。首步为常量，之后可选上步输出。复用 workflow_save、replace、remove，复制先改名和触发词，删除须确认。
3. 明确标注常量会本地保存。试运行只对已保存版本调用 workflow_run，脏草稿先提示保存。显示各步状态和结果，可复制。取消调用 workflow_cancel，禁止重复启动。

## 边界与失败态

冲突或校验失败保留草稿及旧版本。切页提示未保存内容。失败显示步骤和原因，取消仅作用于本次运行，后续步骤不得执行。

## 涉及文件

- `frontend/settings.html`
- `frontend/settings.js`
- `frontend/settings.css`
- `plugins/workflows/main.ts`
- `crates/core/src/workflow.rs`（`template_trim_json` + 两个测试）
- `crates/app/src/workflow.rs`
- `crates/app/src/commands.rs`（复用现有 `workflow_*` 命令，本项未改动）
- `frontend/locales/zh-CN.json`、`frontend/locales/en-US.json`
- 测试：`crates/core/src/workflow.rs`（`template_uses_real_catalog_actions_and_pretty_prints`、
  `cancel_affects_only_that_run_and_a_later_run_completes`）、`crates/app/src/workflow.rs`
  （`editor_template_state_and_pretty_json_run`、
  `rename_copy_order_and_delete_persist_and_invalid_edits_keep_old_version`、
  `second_step_failure_and_cancel_stop_before_third_step_and_can_rerun`）
- 文档：`docs/architecture.md`、`docs/plugin-development.md`、`docs/help.zh-CN.md`、`docs/help.en-US.md`、
  `docs/verification.md`、`docs/macos-parity-todo.md`

交付时补齐实际路径与测试文件，按分派索引同步相关文档。

## 验收标准

1. 干净配置从空状态建两步流程，重启后用工作流插件加触发词执行，得到缩进后的 JSON。
2. 复制、改名、排序、删除均持久化，首步引用上步、重名及第 11 步被拒绝。
3. 构造第二步失败和可控慢步骤，分别验证第三步未执行，取消后可再次运行。

## 验证

1. 通过：`cargo test -p efto-core`（405 passed）与 `cargo test -p efto-app --lib workflow`（7 passed）——
   `template_uses_real_catalog_actions_and_pretty_prints`（模板两步 Trim → JsonPretty，补名后校验通过，
   输出缩进 JSON 含 `"a": 1` / `"b": 2`）、`editor_template_state_and_pretty_json_run`（保存后
   `WorkflowStore::load()` 读回仍在 = 重启等价，插件可用时运行得缩进 JSON）。
2. 通过：`rename_copy_order_and_delete_persist_and_invalid_edits_keep_old_version`（复制新增、重名被拒、
   `previous_name` 改名旧名移除且顺序保留、改成重名被拒且旧版保留、第 11 步被拒且旧版仍 2 步、
   重排后落盘顺序一致、删除后读回不存在）；首步 `previous` 由 core
   `rejects_type_mismatch_self_reference_and_eleventh_step` 与 app
   `invalid_definitions_are_refused_without_writing` 覆盖。反例（未保存草稿直接试运行、删除需二次确认、
   运行中重复启动）已在 `docs/verification.md` 记录前端实际行为，待 GUI 手测确认呈现。
3. 通过：`second_step_failure_and_cancel_stop_before_third_step_and_can_rerun`（第二步非法 JSON 失败时
   `failed_at=Some(1)`、steps 只含前两步；可控取消在第一步后触发时 `cancelled=true`、无 index≥1 步骤，
   随后再次运行三步全部成功输出 `2`）+ `cargo test --workspace`（app 224/1 ignored、core 405、jsrt 60，
   0 failed）、`node scripts/check-i18n.js`（797 keys）、`node scripts/check-frontend.js`、
   `node --check frontend/settings.js`；真实窗口手测未做，详见 `docs/verification.md`。

通过 PowerShell 脚本运行适用测试及 scripts/verify.ps1，交互项另附真实窗口手测记录，证据齐全后再标 done。

补充复验：cancel_flag_stops_further_steps 通过，设置 runId 与插件入口互斥，错误令牌取消无效。真实窗口取消仍待验。

## 开放问题

建议编辑器先用纵向列表。上班启动多应用依赖独立的受信动作目录，另行审批。可在审批时指定其他方案。
