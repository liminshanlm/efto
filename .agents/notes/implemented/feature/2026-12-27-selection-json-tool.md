# 选中即处理 · JSON 格式化与压缩（词法级保真 + 预览/复制）

- **Date**: 2026-12-27
- **Status**: done
- **相关**: `docs/specs/2026-12-27-selection-json.md`、`docs/specs/2026-12-26-context-routing.md`、`docs/specs/2026-12-26-unified-actions.md`

## 为什么这样做

- 不能走 `serde_json::Value` 往返：`Value` 的对象是 `Map`，重复键会被后者覆盖；数字按 `i64/u64/f64`
  解析再序列化会改写大整数（如 `9007199254740993`）、指数与 `-0.0`；字符串转义也会被重新编码。
  spec 要求「保留大整数、重复键与键序，不能无损处理则拒绝并说明」，因此用 `crates/core/src/json_tool.rs`
  做**词法级重排**：严格分词 + 结构校验后，只增删字符串外的空白，字符串/数字/字面量按原切片输出。
- 预览与复制共用同一份「当前会话正文」：`commands::actions_run` 增加 `copy` 参数，`copy=true` 时
  由宿主按会话正文重新计算再写剪贴板，不信任前端预览文本；`copy=false`/缺省只返回纯文本给前端展示。
- 顺手修正一个隐性缺陷：`actions_run` 前端一直传 `context_id`（snake_case），而 Tauri 2 默认把参数
  映射为 camelCase，导致 `context_id` 取不到值、过期引用校验形同虚设；改为 `rename_all = "snake_case"`
  （与 `pipeline_bind`/`pipeline_cancel` 同口径）。
- 只有完整对象/数组（`ContextKind::Json`）推荐 `json.pretty` / `json.compact`；普通文本/URL/残缺 JSON/标量
  保持原动作集合，绝不误出。前端渲染与键盘共用过滤后的可见动作列表（未知 id 不会被执行）。

## 契约

- 动作 id：`json.pretty`（两空格缩进） / `json.compact`（只去字符串外空白）；内置于 `actions.rs` 选区动作。
- `actions_run({ action, context_id, copy })` 返回：预览文本，或 `copy=true` 时「已复制到剪贴板」。
- 错误：`只有完整的 JSON 对象或数组才能格式化 / 压缩`、`不是合法的完整 JSON：…`、`无法无损处理：…`、
  `上下文会话已取消或已过期，请重新选中内容后再试`。

## 验证范围

- `cargo test -p efto-core json_tool`（8 项）、`-p efto-app --lib json_actions`（2 项）、
  `node scripts/check-selection-json.js`（23 项）、`check-i18n`/`check-frontend`/`check-query-consistency` 通过。
- 未验：真实编辑器窗口的键盘手测（热键 → 格式化/压缩 → Enter 复制 → Esc 回菜单 → 取消后原通用动作仍可用）、
  原文窗口未被改写目测、macOS 复跑。见 `docs/verification.md` 2026-12-27 节与 spec「验证」。
