# 插件标准列表与表单

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P1
- **相关**: [路线图分派索引](../todo.md) 第 12 项，前置编号 5，[架构](../architecture.md)

## 背景与问题

简单交互也需要插件自行维护页面、键盘和主题。

## 目标与非目标

新增可选声明式 UI，保留现有 HTML 窗口和消息方向。

## 行为约定

1. 提供 efto.ui.showList 与 showForm 异步接口，列表每项具备唯一 ID 和标题，表单支持文本、布尔、单选及必填。确认返回 ID 或字段值，取消返回 null。
2. 宿主按需加载共享视图，继承主题、语言和缩放，支持方向键、Tab、Enter 和 Esc，组合输入期间不提交。

## 边界与失败态

仅渲染纯文本。重复 ID、非法默认值明确拒绝。窗口关闭或插件退出清理请求，就绪前排队，独立线程建窗。

## 涉及文件

- `crates/core/src/plugin_view.rs`（**新建**：`parse_list` / `parse_form` / `validate_form_submit` /
  `validate_list_pick` / `ViewSpec` / `ViewResult`，5 个单测）
- `crates/core/src/lib.rs`（导出 `plugin_view`）
- `crates/app/src/plugin_view.rs`（**新建**：`ViewState` / `PendingView` / `settle` / `begin_request` /
  `submit` / `cancel` / `present` / `flush_ready` / `cancel_current`，4 个单测）
- `crates/app/src/host.rs`（`call_async` 的 `ui.showList` / `ui.showForm`，自己接管 reply，校验失败回错误）
- `crates/app/src/windows.rs`（`open_plugin_view_window`，独立线程建窗）
- `crates/app/src/commands.rs`（`plugin_view_data` / `plugin_view_ready` / `plugin_view_submit` / `plugin_view_cancel`）
- `crates/app/src/state.rs`（`plugin_view` 字段）
- `crates/app/src/lib.rs`（模块声明、命令注册、`plugin-view` 窗口 CloseRequested → cancel_current）
- `crates/jsrt/src/prelude.rs`（`efto.ui.showList` / `showForm`；`windowApi` 与 `eftoApi` 两侧）
- `crates/jsrt/src/runtime.rs`（`declarative_view_apis_exist_and_resolve_promises` 测试）
- `frontend/plugin-view.html` / `plugin-view.js` / `plugin-view.css`（**新建**，共享视图窗口）
- `frontend/locales/{zh-CN,en-US}.json`（6 个新 key）
- `scripts/check-frontend.js`（plugin-view.js 不得用 innerHTML 的守卫）
- `plugin-sdk/efto.d.ts`（`efto.ui`、`EftoListItem` / `EftoListOptions` / `EftoFormField` / `EftoFormOptions`）
- `docs/architecture.md`、`docs/plugin-development.md`、`docs/help.{zh-CN,en-US}.md`、`docs/macos-parity-todo.md`、`docs/todo.md`、`docs/verification.md`

## 验收标准

1. 纯 TS 示例无需 HTML 可完成选择和表单提交，取消只结算一次。
2. 恶意标签按文字显示，必填缺失阻止提交，非法结构返回错误。
3. 两个插件并发无串线，切换主题及中文输入正常，旧 UI 通信回归通过。

## 验证

1. 纯 TS 示例无需 HTML 可完成选择和表单提交，取消只结算一次：
   - `crates/jsrt/src/runtime.rs` 测试 `declarative_view_apis_exist_and_resolve_promises`（`efto.ui.showList` resolve 宿主结果 `{kind:list,id:a}`；`showForm` 取消 resolve `null`；宿主收到 `ui.showList` / `ui.showForm` 调用）。
   - `crates/app/src/plugin_view.rs` 单测 `settle_once_only_and_reject_duplicates`（一次 Reply `{id:7, ok:true, result:{id:a}}`，重复提交/取消不再回投）、`cancel_settles_null_once`（取消结算 null 且只一次）。
2. 恶意标签按文字显示，必填缺失阻止提交，非法结构返回错误：
   - `crates/core/src/plugin_view.rs` 单测 `text_is_plain_string_never_html`（`<img src=x onerror=alert(1)>` 原样保留为字符串）、`form_submit_enforces_required_and_value_types`（必填缺失/空白返回「必填项」；值类型不对拒绝）、`list_requires_unique_ids_and_nonempty_titles`（重复 id 报「重复 id」）、`form_validates_types_options_and_defaults`（未知类型报「type 不支持」、非法默认值拒绝）。
   - `scripts/check-frontend.js` 新增守卫：`plugin-view.js` 不得出现 `innerHTML`/`insertAdjacentHTML`/`outerHTML`/`document.write`，必须用 `textContent`（实跑通过）。
3. 两个插件并发无串线，切换主题及中文输入正常，旧 UI 通信回归通过：
   - `stale_request_id_cannot_settle_new_request`（新请求让旧请求拿 null；旧 request_id 提交被拒、不结算新请求；正确请求号可结算）、`request_ids_are_unique_and_increasing`。
   - 主题/语言：`plugin-view.html` 加载同一份 `theme.js` 与 `i18n.js`（界面缩放与主题继承走 `frontend/theme.js`，`[hidden]` 显式压住）。
   - 中文输入：`plugin-view.js` 监听 `compositionstart/compositionend`，Enter 在 `composing || isComposing || keyCode 229` 时不提交。
   - 旧 UI 通信：`crates/jsrt/src/runtime.rs` 的 `ui_message_reaches_exports_on_main_message_and_reply_goes_to_post_message` 等 59 项 jsrt 测试仍通过。
4. 回归与端到端（PowerShell 脚本实跑）：
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-core plugin_view"`：5 passed；`test -p efto-app --lib plugin_view`：4 passed；`test -p efto-jsrt declarative_view`：1 passed。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：app 174 / core 339 / jsrt 60，0 failed。
   - `node scripts/check-frontend.js`、`node scripts/check-i18n.js`（680 keys，2 languages）、`node --check frontend/plugin-view.js` 通过。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1`：`ALL CHECKS PASSED`。
   - 未验证：真实 GUI 的共享视图窗口渲染与键盘交互（需真 WebView2 手测）；未在 macOS 复跑。

经 PowerShell 脚本跑适用测试和 scripts/verify.ps1，未验完不得标为 done。

## 开放问题

先列表和表单，表格与 Markdown 延后。审批时可指定其他方案。
