# 2026-12-27 重复可自动化 · 工作流编辑与试运行（任务 C）

## 背景

工作流插件提示到设置新建，但设置页没有对应入口；宿主已有 `workflow_*` 增删改查与运行命令，
缺少编辑页、模板与试运行展示。

## 做的改动

- **core（`crates/core/src/workflow.rs`）**
  - 新增 `template_trim_json()`：「去空白 → 格式化 JSON」模板（首步 `wf.trim` 常量、次步
    `wf.json.pretty` 上一步输出，动作都来自真实目录，名称/触发词留空由用户填）。
  - 新增测试 `template_uses_real_catalog_actions_and_pretty_prints`、
    `cancel_affects_only_that_run_and_a_later_run_completes`。
- **app（`crates/app/src/workflow.rs`）**
  - `state()` 增加 `template` 字段。
  - `replace_workflow()` 支持可选 `previous_name`：改名时旧名称对应项原位替换（保持列表顺序），
    冲突判定排除被替换的旧项、但新名称仍与其它项查重；不传时保持原「按 name 替换」语义。
  - 新增 `#[cfg(test)] run_workflow_with(data, name, cancelled)`：与 `run_workflow` 同权限复核，
    由调用方提供取消判定，用于可控时机测试（真实取消来自界面 `workflow_cancel`，`run_workflow`
    开始时复位标记）。
  - 新增 3 组测试：`editor_template_state_and_pretty_json_run`、
    `rename_copy_order_and_delete_persist_and_invalid_edits_keep_old_version`、
    `second_step_failure_and_cancel_stop_before_third_step_and_can_rerun`。
- **设置页（`frontend/settings.html` / `settings.js` / `settings.css`）**
  - 左侧导航新增 `data-page="workflows"`；新增 `#page-workflows`：已保存列表、空白/模板新建、
    名称与触发词、步骤编辑区（动作下拉来自 `catalog`、首步仅常量、后续选常量/上一步输出、
    上移/下移/删除，1–10 步上限按钮禁用）、保存/试运行/取消运行/复制/删除、二次确认删除区、
    运行结果区（每步 成功/失败/未执行 + 输出/原因、总输出、复制结果）、常量本地保存提示、
    切页未保存内联提示区。
  - 逻辑：加载 `workflow_state`；保存新走 `workflow_save`、编辑走 `workflow_replace`
    （带 `previous_name`）；复制自动生成唯一名称与触发词后 `workflow_save`（提示新名称/触发词）；
    删除二次确认后 `workflow_remove`；试运行前检查已保存且 `wfDirty` 为假，否则提示先保存，
    `workflow_run` 运行中禁止重复启动（`wfRunning` + 按钮 disabled），取消调 `workflow_cancel`；
    失败/取消只更新提示与结果区，保留草稿与旧版本；结果复制走 `copy_to_clipboard`。
  - 监听 `plugin:broadcast`：`channel === 'settings:page'` 且 `data === 'workflows'` 时
    `open_settings` 显示设置窗口并切到工作流页（兼容已存在的 `settings:page` 事件）。
  - 样式：`.wf-list/.wf-item/.wf-head/.wf-steps/.wf-step*/.wf-const/.wf-actions/.wf-delete-row[hidden]`
    `/.wf-result-*/.wf-output/.btn.ghost.danger`。
- **插件（`plugins/workflows/main.ts`）**
  - 空状态：输出提示行后 `efto.broadcast('settings:page', 'workflows')` 并 `efto.hideMainWindow()`，
    让设置窗口自动打开并切到工作流页；失败时 catch 保持搜索框与提示行不变。
  - 已保存列表、按触发词/名称运行、失败显示停在第几步与原因不变。
- **词典（`frontend/locales/zh-CN.json` / `en-US.json`）**：各追加 56 个 key
  （`settings.nav.workflows`、`settings.page.workflows.*`、`settings.wf.*`），key 与占位符一致。
- **文档**：`docs/architecture.md`（工作流小节补设置页编辑器）、`docs/plugin-development.md`（编辑入口）、
  `docs/help.zh-CN.md` / `help.en-US.md`（工作流说明 + 设置页改为九页并列出工作流页）、
  `docs/macos-parity-todo.md` 追加一行、`docs/verification.md` 追加验证节、
  `docs/specs/2026-12-27-workflow-editor.md` 填「涉及文件」与「验证」（Status 保持 `approved`）。

## 为什么这样做

- 编辑入口复用已有 `workflow_*` 命令与 `workflow_state` 的 `catalog/max_steps/workflows`，
  不新增 Tauri 命令、不改 host/prelude/d.ts（避免与其它任务冲突）。
- 改名靠 `workflow_replace` 的可选 `previous_name` 解决「按名替换无法改名」：`replace` 只能原地
  替换同名项，改名必须知道旧名；旧名不进持久化（`parse_workflow` 只取 name/trigger/steps）。
- 插件空状态用已有的 `efto.broadcast`（跨插件/宿主事件）发 `settings:page`，设置窗口已有同名
  事件的处理方式（主窗口「片段」动作也发它），这里扩展到 `plugin:broadcast` 监听，不新增能力。
- 试运行只运行已保存版本：前端的 `wfRun()` 在草稿未保存/未保存过时直接拦截，后端
  `workflow_run` 按名称从 `WorkflowStore` 读已保存定义，保证与插件运行同口径。
- 取消只作用于本次运行：`run_workflow` 开始时复位 `workflow_cancel`，界面取消只在本次运行中置位；
  core `run` 每步执行前查取消，失败/取消即停且后续步骤不进 `steps`。

## 坑 / 注意

- 测试里先 `cancel_run()` 再 `run_workflow()` 不会取消（`run_workflow` 开头复位）—— 这是既有设计，
  取消是「运行中由另一线程/界面按钮置位」；需要用可控时机时走 `run_workflow_with`。
- `settings.js` 的 `wfRun` 拦截分支（未保存/脏草稿）是纯前端逻辑，本任务未做 DOM 级自动化，
  仅由 `node --check` 与静态检查保证语法；待真窗口手测。
- 设置窗口若尚未创建（`show_settings` 只 show/focus 已有窗口），广播到设置页前调了 `open_settings`；
  若设置窗口在后台未加载完，事件可能早于监听注册，这在首启瞬间存在竞态（需真窗口确认）。
- `check-i18n` 只扫描 `T('...')`/`TF('...')` 字面量，动态拼接 key 会漏；新增 key 全部写成字面量。

## 验证

- `powershell -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-core"` → 405 passed, 0 failed。
- `powershell -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-app --lib workflow"` → 7 passed, 0 failed。
- `powershell -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"` → app 224 passed / 1 ignored、core 405 passed、jsrt 60 passed，0 failed，exit=0。
- `node scripts/check-i18n.js` → OK（797 keys, 2 languages）；`node scripts/check-frontend.js` → 通过；
  `node --check frontend/settings.js` → 通过。

## 未验证

- 真实 GUI 窗口手测（工作流页增删排序、模板新建后试运行逐步状态、取消后第三步「未执行」、
  插件空状态自动打开设置并切页、切页未保存提示、复制/删除确认交互）。
- `scripts/verify.ps1` 未跑（任务边界只跑单项检查）；macOS 未复跑（清单登记「待同步」）。
- `docs/specs/2026-12-27-workflow-editor.md` 的 Status 保持 `approved`，由主任务集成时统一收口。
