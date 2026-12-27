# 2026-12-27 结果可继续 · 下一步菜单（任务 B）

## 背景

已有 `efto.pipeline.offer / take` 与宿主的 offer / bind / cancel 通道，但主面板缺少「用户选接收方」的入口，
也没有事件把引用状态推给前端。

## 做的改动

- **宿主（`crates/app/src/pipeline.rs`）**
  - 新增记账：offer ID 绑定到来源插件（`last_offer_by_plugin`）与绑定过的接收方（`bound`），
    按 `Shared` 指针 + 弱引用隔离，测试间不串味；
  - `next_for(plugin)` 只返回**该来源插件自己的**当前引用，`reason` 为 ok / no_content / other_source / no_receivers；
  - `bind_for_launch` 复核来源可用、接收方可用且非自身、`accepts` 含该类型、接收方 `context` 权限、有后端入口；
    已绑定同一接收方返回 `AlreadyLaunched`（不重复唤起），已交给别家拒绝；选定的接收方与挂起 take 的
    插件不同时让挂起请求立刻失败（`fail_pending_if_other`，不留残留等待）；失败一律 `release`；
  - `cancel_by_id` 只取消当前引用（旧面板的旧 ID 不影响新引用），旧 `cancel()` 保留给兼容调用；
  - `expire_due` 周期复核：过期、挂起 take 的引用被顶掉、接收方撤权 / 停用都释放并让挂起请求立刻拿到错误；
  - `pipeline:changed` 事件（`set_emitter` 注入 AppHandle，emit 到 main 窗口）载荷永不含正文与路径；
  - 日志只写 id / 类型 / 字节数 / 原因码。
- **命令与注册（`commands.rs` / `host.rs` / `lib.rs`）**
  - `pipeline_next(plugin)`、`pipeline_bind(offer_id, receiver)`（`rename_all = "snake_case"`，
    绑定后走 `open_plugin` 既有生命周期，`cmd = "pipeline:take"`、`feature = 引用 ID 字符串`，只唤起一次）、
    `pipeline_cancel(offer_id)`（可选 ID，按 ID 生效）；`host.rs` 的 `("pipeline","offer")` 前注入 emitter。
- **前端（`frontend/app.js`）**
  - 「下一步」菜单：插件输出行（`kind === "output"` 且 `source === "plugin:<id>"`）按 Tab 打开；
    当前有引用状态时才拦截 Tab，没有内容保持原行为；↑↓ 选择、Enter / 点击确认、Esc 取消（按 ID）并恢复列表快照；
    无候选 / 别的来源 / 无内容都说明原因；点空白只收起不取消；引用被新 offer 顶掉时收起并提示；
  - `listen('pipeline:changed')` 刷新状态并按 `offer_id` 关闭菜单、提示过期 / 释放原因；
  - `main:show` 刷新状态、`main:hide` / 输入变化关闭菜单；
  - `locales` 增加 `main.next.*` 并更新底部按键提示 `main.footer.keys`（zh-CN / en-US 同步；`index.html` 本身无需改动）。
- **SDK 与文档**：`plugin-sdk/efto.d.ts` 写明接收入口契约（`info.code === 'pipeline:take'`、`payload = 引用 ID 字符串`），
  `docs/plugin-development.md` 增「下一步菜单与接收入口（冻结契约）」、`docs/architecture.md` 增小节、
  `help.zh-CN.md` / `help.en-US.md` 各补一段、`docs/macos-parity-todo.md` 追加一行、`docs/verification.md` 追加验证节。

## 为什么这样做

- 接收入口复用既有 `onPluginEnter` 生命周期与 `open_plugin`，不新增通道，Tauri 侧零新命令耦合；
  传引用 ID 而不是正文，菜单与事件都不接触内容。
- 取消按 ID、绑定按 offer_id，保证旧面板不会误伤新引用（验收 2）。
- 一次性由 `OfferBoard::take` 保证；`AlreadyLaunched` 再加一层防重复唤起（验收 1）。

## 遗留 / 注意

- **真窗口手测未做**：从结果按 Tab 到接收插件成功、Esc 不投递的目视验证需重启 efto 并打开真实插件。
- `scripts/verify.ps1` 未跑（任务边界只跑单项检查）；macOS 未验证。
- 现有插件若要接「下一步」，需在清单声明 `accepts` + `permissions:["context"]` 且有 `main`，
  并在 `onPluginEnter` 中处理 `code === "pipeline:take"`（任务 D 负责 OCR → 翻译联调）。
