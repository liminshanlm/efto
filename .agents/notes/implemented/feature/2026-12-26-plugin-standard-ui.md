# 插件标准列表与表单（第 12 项）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-plugin-standard-ui.md`、`docs/architecture.md`（插件声明式视图）、`docs/plugin-development.md`（声明式列表与表单）

## 做了什么

- `crates/core/src/plugin_view.rs`（新建）：`ViewSpec`/`ViewResult`、`parse_list`/`parse_form`、
  `validate_form_submit`/`validate_list_pick`。重复 id、未知字段类型、非法默认值明确报错；
  必填缺失阻止提交；文本按纯文本。5 个单测。
- `crates/app/src/plugin_view.rs`（新建）：`ViewState`/`PendingView`/`settle`、
  `begin_request`/`submit`/`cancel`/`present`/`flush_ready`/`cancel_current`。一次一个请求、
  `request_id` 防串线、取消只结算一次。4 个单测。
- `crates/app/src/host.rs`：`ui.showList` / `ui.showForm` 在 `call_async` 里**自己接管 reply**
  并直接 return（否则会落到函数末尾的 `reply_event`，提前回 null 把 Promise 结算掉）。
- `crates/app/src/windows.rs::open_plugin_view_window`：独立线程建 `plugin-view.html`。
- `crates/app/src/commands.rs`：`plugin_view_data` / `plugin_view_ready` / `plugin_view_submit` /
  `plugin_view_cancel`；`lib.rs` 注册命令与 `plugin-view` 窗口的 `CloseRequested` → `cancel_current`。
- `crates/jsrt/src/prelude.rs`：`windowApi.showList/showForm` + `efto.ui` 命名空间；
  `runtime.rs` 新增测试。
- `frontend/plugin-view.{html,js,css}`（新建）：复用 theme.js / i18n.js；纯文本渲染；键盘与输入法守卫。
- `plugin-sdk/efto.d.ts`：`efto.ui` + 四个接口类型；`scripts/check-frontend.js` 守 innerHTML。

## 坑

- `TauriHost::call_async` 末尾统一 `reply.send(reply_event(...))`。视图请求要等用户操作才回，
  最初写成 match 分支返回 `Value::Null`，结果函数末尾立刻回了一个 null 把 Promise 提前结算。
  改成在分支里直接 `return`（只有校验失败才回错误）。
- `PendingView.reply` 最初写成自定义 `Reply` 类型（不存在），实际是 `efto_jsrt::ReplyTo` + `call_id`。
- `settle(&mut st, ...)` 需要锁守卫本身可变；`let st = ...lock()` 编译报错，改 `let mut st`。
- `plugin-view.css` 用类里的 `display` 配 JS 的 `.hidden`：按既有守卫的经验，必须显式写
  `[hidden] { display: none !important; }`，否则隐藏无效。
- JS 侧 `JSON.stringify` 的键顺序与 Rust 构造顺序不同（`{id,kind}` vs `{kind,id}`）：
  jsrt 测试改为解析后按字段比较。

## 验证

- `cargo test -p efto-core plugin_view`：5 passed；`cargo test -p efto-app --lib plugin_view`：4 passed；
  `cargo test -p efto-jsrt declarative_view`：1 passed。
- `cargo test --workspace`：app 174 / core 339 / jsrt 60，0 failed。
- `scripts/verify.ps1` ALL CHECKS PASSED；`check-i18n` 680 keys；`check-frontend` 新守卫通过。

## 未验证

- 真实 GUI 的共享视图窗口渲染与键盘交互（需真 WebView2 手测）。
- macOS 未复跑。
