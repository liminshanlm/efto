# 跨插件显式内容传递（第 10 项）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-plugin-pipeline.md`、`docs/architecture.md`（跨插件显式内容传递）、`docs/plugin-development.md`（`efto.pipeline`）

## 做了什么

- `crates/core/src/plugins/pipeline.rs`（新建）：`ContentKind`（text/file/image）、`OfferBoard`
  （只留一条引用、新提交替换旧的并清接收方绑定）、`Offer`、`TakeError`（8 类）、`parse_accepts`
  （未知取值报错）、`validate_offer`（≤ 1 MiB、类型与内容一致）、`bind_receiver` / `take`（一次性、
  只允许绑定接收方）/ `cancel` / `drop_from` / `expire`。9 个单测。
- `crates/app/src/pipeline.rs`（新建）：`offer`（参数 + 路径授权校验；日志只写 id/kind/bytes）、
  `receivers_for`、`state`（不含正文）、`bind_receiver`（绑定 + 结算挂起的 take）、`begin_take`
  （挂起）、`cancel` / `expire_due` / `drop_plugin`。6 个单测。
- `manifest.rs` 加 `accepts`；`prelude.rs` 加 `efto.pipeline.offer/take`；`bridge.rs` 把 `pipeline`
  归入异步模块；`host.rs` 接两个能力；`commands.rs` 加 3 个命令；`lib.rs` 起 `spawn_pipeline_gc`；
  `set_plugin_enabled` 停用时 `drop_plugin`；`grants.rs` 把 pipeline 两个能力归到 `context` 权限。
- `plugin-sdk/efto.d.ts` 加 `EftoPipeline*`。

## 坑

- `OfferBoard::current(now)` 会顺手做过期清理：测试里先写了一句 `b.current(id + 200)` 探一下，
  直接把引用清掉了，后面的「刚好 60 秒仍有效」断言就失败 —— 改成只断言边界两侧（60 / 61）。
- `is_async_module` 白名单里没有 `pipeline`：不加的话 `efto.pipeline.take` 会走同步通道，
  而 take 必须挂起等用户选接收方。加进去后 `call_async` 分支要**直接 return**
  （否则函数末尾的 `reply_event` 会抢先回一个错误/空值）。
- `TauriHost::call_async` 的 `self.data()` 返回 `Arc<AppData>`，函数签名要 `&Arc<AppData>` →
  传 `&self.data()`（和 `plugin_view` 那次同一个坑）。
- 路径授权：`file_grants.granted_path` 只认用户挑选/拖入过的路径；另外补了「插件目录内」这一条
  （插件自己产出的文件可以传），两者都不满足就报「路径未获授权」。
- `bind_receiver` 的字段顺序参数多（accepts / enabled / now），容易写反 —— 测试里用
  `receiver_accepts` / `receiver_enabled` 具名变量传，避免位置混淆。

## 验证

- `cargo test -p efto-core pipeline`：9 passed；`cargo test -p efto-app --lib pipeline`：6 passed。
- `cargo test --workspace`：app 191 / core 366 / jsrt 60，0 failed。
- `scripts/verify.ps1`：ALL CHECKS PASSED。

## 未验证

- 真实 GUI 的「下一步」菜单（本轮只做模型层与命令层，菜单 UI 未做）。
- 真实 V8 插件经 `efto.pipeline.offer/take` 的全链路（prelude 与 host 已接线，缺 jsrt 集成测试）。
- macOS 未复跑。
