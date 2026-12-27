# 选中即处理 · JSON 格式化

- **Date**: 2026-12-27
- **Status**: approved
- **优先级**: P0
- **相关**: [分派索引](../todo.md) A、[既有规格](2026-12-26-context-routing.md)

## 背景与问题

通用动作已捕获选区并携带 context_id，前端按固定 META 渲染。用户需要在原应用内快速整理日志片段。

## 目标与非目标

选中 JSON 后用现有通用动作热键格式化或压缩，展示结果并复制。首版不写回原窗口，不扩展隐式剪贴板监听。

## 行为约定

1. 沿用 Ctrl+Alt+Space 或用户改键。仅完整对象或数组显示两项，普通文本仍有原动作。渲染与键盘共用可见动作列表。
2. 复用本地解析与变换，格式化采用两空格，压缩只去除字符串外的非必要空白。保留大整数、重复键与键序，不能无损处理则拒绝并说明。
3. 预览按纯文本展示，Enter 复制并提示，Esc 回菜单，再按退出。只在显式选择后处理，不外发。

## 边界与失败态

抓取失败、会话过期或超出现有限制禁止回用旧内容。复制失败保留预览并可重试。

## 涉及文件

实际交付路径：

- `crates/core/src/json_tool.rs`（新增：词法级保真格式化/压缩与测试）
- `crates/core/src/context.rs`（`ContextKind::Json` 推荐 `json.pretty` / `json.compact`）
- `crates/core/src/actions.rs`（内置选区动作 `json.pretty` / `json.compact`）
- `crates/core/src/lib.rs`（声明 `json_tool` 模块）
- `crates/app/src/commands.rs`（`actions_run`：`json.pretty` / `json.compact` 分支与 `copy` 参数；
  参数改按 `snake_case` 反序列化，前端传的 `context_id` 才真正生效）
- `frontend/actions.js`（渲染/键盘共用可见动作列表、纯文本预览、Enter 复制、Esc 回菜单再退出）
- `frontend/actions.html`（结果预览区）、`frontend/actions.css`（预览样式与 `[hidden]` 规则）
- `frontend/locales/zh-CN.json`、`frontend/locales/en-US.json`（`actions.json.*` 文案）
- `scripts/check-selection-json.js`（新增前端回归）、`scripts/verify.ps1`（登记该守卫）
- `docs/architecture.md`、`docs/help.zh-CN.md`、`docs/help.en-US.md`、`docs/macos-parity-todo.md`、
  `docs/verification.md`、`.agents/notes/implemented/feature/2026-12-27-selection-json-tool.md`

## 验收标准

1. 对象、数组、引号转义和 9007199254740993 往返不丢值，重复键不得静默丢失。
2. 残缺 JSON、网址、标量、无选区均不误出动作，模拟过期不处理上一条。
3. 真实编辑器选中后键盘完成格式化与复制，原文不变，取消后仍能执行原通用动作。

## 验证

1. 已通过（自动化）：`powershell -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-core json_tool"`
   → 8 passed；`-Cmd "test -p efto-app --lib json_actions"` → 2 passed。
   输入 `{"n":9007199254740993,"a":1,"n":9007199254740994,"s":"a \"q\" \/ b"}`：格式化后两空格缩进、
   保留 `9007199254740993` 与两条重复键、键序与原始转义不改；压缩回到逐字节等价的原文；
   数组 `[1,2]`、引号/斜杠转义、`\uD83D\uDE00` 代理对、指数 `1e400`、`-0.0` 均不丢值
   （`preserves_big_integers_duplicate_keys_key_order_and_escapes`、
   `preserves_escaped_solidus_and_surrogate_pairs`、`formats_objects_and_arrays_with_two_space_indent`）。
2. 已通过（自动化 + 反例）：`rejects_incomplete_scalars_urls_and_blanks`（残缺 JSON、网址 `https://...`、
   标量 `123`/`"hi"`/`true`/`null`、空串、尾随内容、非法转义与控制字符一律拒绝并给中文原因）；
   `json_actions_only_for_complete_json_containers`（只有完整对象/数组的选区推荐两项，文本/URL/图片/文件不给）；
   `authorize_allows_json_actions_only_in_a_live_json_session`（取消后的旧引用拒绝，普通文本会话「不适用」）；
   `json_actions_are_recommended_only_for_live_json_selection`（无活动会话时 `action_ids` 兜底不含 JSON 动作，
   模拟过期/取消后不能再处理上一条）；`json_actions_format_and_compact_faithfully`（未知动作拒绝）。
3. 部分验证（自动化 + 未做的真实窗口手测）：`node scripts/check-selection-json.js`（23 项，真实
   `frontend/actions.js` + 最小 DOM/IPC 桩）覆盖：渲染与键盘共用同一份可见动作列表（未知 id 被过滤）、
   点击格式化出纯文本预览（`textContent`、列表隐藏、仅预览不写剪贴板）、预览态 Enter 发 `copy:true`
   且保留预览、复制失败保留预览并可再次 Enter 重试、Esc 回动作列表不退出、再按 Esc 才 `hide_actions`、
   处理失败只显示原因不出预览、普通文本 Enter 仍走 `copy`（原通用动作回归）、空选区无动作。
   `node scripts/check-i18n.js`（804 keys）、`node scripts/check-frontend.js`、`node scripts/check-query-consistency.js`
   通过；`scripts/verify.ps1` 已登记新守卫。
   **未做**：真实编辑器（记事本/浏览器）选中 JSON 后按热键 → 键盘格式化/压缩/Enter 复制 → Esc 回菜单 →
   取消后原通用动作（复制/粘贴/翻译等）仍可用的真窗口手测；原文窗口不被改写由「只读会话正文、只写剪贴板」的
   实现保证但未在真窗口目测；macOS 未复跑。以上留作用户 GUI 验收项。

## 开放问题

建议首版仅提供复制，替换原文需另定焦点恢复和撤销策略。可在审批时指定其他方案。
