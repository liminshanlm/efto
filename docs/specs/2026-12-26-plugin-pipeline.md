# 跨插件显式内容传递

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P1
- **相关**: [路线图分派索引](../todo.md) 第 10 项，前置编号 8、14，[架构](../architecture.md)

## 背景与问题

插件输出缺少统一的下一步输入约定。

## 目标与非目标

提供单步手动传递协议，不自动串联，不开放任意插件互调。

## 行为约定

1. 生产者主动提交带类型的文本、文件或图片结果。接收者清单声明接受类型，宿主按类型列出下一步动作。
2. 用户选择接收方后由宿主绑定来源、目标、会话及一次性引用。接收时复核权限，文本上限 1 MiB，文件按授权引用读取。

## 边界与失败态

取消、停用、超时或消费后使引用失效，禁止跨插件重放。正文不得进入诊断日志。

## 涉及文件

- `crates/core/src/plugins/pipeline.rs`（**新建**：`ContentKind`、`OfferBoard`、`Offer`、`TakeError`、
  `parse_accepts`、`validate_offer`，9 个单测）
- `crates/core/src/plugins/mod.rs`（导出 `pipeline`）、`crates/core/src/plugins/manifest.rs`（清单 `accepts`）
- `crates/core/src/plugins/grants.rs`（`pipeline.offer`/`take` → `context` 权限 + 测试断言）
- `crates/app/src/pipeline.rs`（**新建**：`offer`/`receivers_for`/`state`/`bind_receiver`/`begin_take`/
  `cancel`/`expire_due`/`drop_plugin`，6 个单测）
- `crates/app/src/state.rs`（`pipeline` + `pipeline_take` 字段）
- `crates/app/src/host.rs`（`pipeline.offer` 同步、`pipeline.take` 异步挂起）
- `crates/app/src/commands.rs`（`pipeline_state` / `pipeline_bind` / `pipeline_cancel`；
  `set_plugin_enabled` 停用时 `drop_plugin`）
- `crates/app/src/lib.rs`（模块 + 命令注册 + `spawn_pipeline_gc`）
- `crates/app/src/cli.rs`（`USAGE`/`capabilities` 无需新增子命令，本次未改）
- `crates/jsrt/src/prelude.rs`（`efto.pipeline.offer/take`）、`crates/jsrt/src/bridge.rs`（`pipeline` 归异步）
- `plugin-sdk/efto.d.ts`（`EftoPipeline*` 四个接口 + `efto.pipeline`）
- `docs/architecture.md`、`docs/plugin-development.md`、`docs/help.{zh-CN,en-US}.md`、`docs/macos-parity-todo.md`、`docs/todo.md`、`docs/verification.md`

未改动（原计划列出但不需要）：`crates/core/src/plugins/output.rs`（`efto.output` 保持原样，
旧插件无声明时输出不变）；`crates/jsrt/src/ipc.rs`（权限与错误都在宿主侧，jsrt 无需改）。

## 验收标准

1. 夹具插件 A 输出文本，B 收到一次原文，不匹配的 C 不出现。
2. 超限、越权、取消和重复领取分别报错，拒绝后无内容泄露。
3. 旧插件无声明时维持原输出，图片与文件传递不改变原件。

## 验证

1. 夹具插件 A 输出文本，B 收到一次原文，不匹配的 C 不出现：
   - `crates/app/src/pipeline.rs` 单测 `only_matching_receivers_appear_and_consumption_is_once`
     （临时目录里三个夹具插件：A 无 accepts、B `["text"]`、C `["file"]`；`receivers_for(Text)` 只含 B、
     不含 C 与 A；绑定 B 后挂起的 take 收到 `text: "原文内容"` 一次；消费后 `state` 为空、
     再次绑定报「不存在」）。
   - `crates/core/src/plugins/pipeline.rs` 单测 `one_receiver_only_and_single_consumption`、
     `non_matching_consumer_cannot_be_bound_or_take`、`same_plugin_cannot_bind_itself`。
2. 超限、越权、取消和重复领取分别报错，拒绝后无内容泄露：
   - 超限：`offer_validate_and_kind_roundtrip`（`MAX_TEXT_BYTES + 1` → `TooLarge`，消息含 `1 MiB`；
     恰好 1 MiB 接受）；宿主侧 `offer_rejects_bad_shapes_and_records_without_logging_body`。
   - 越权：`file_offer_requires_an_authorized_path`（未授权路径 → 「未获授权」；用户授权后放行）。
   - 取消：`cancel_and_expire_invalidate_current_offer`（`cancel` 后状态为空、`cancel` 幂等）、
     `expiry_and_cancel_invalidate_the_reference`（60 秒内有效、超过即失效）。
   - 重复领取：`one_receiver_only_and_single_consumption`（第二次 take → `NotFound`）。
   - 无泄露：`offer_rejects_bad_shapes_and_records_without_logging_body` 断言 `state()` 的 JSON
     **不含正文**（`!st.to_string().contains("hello")`）；宿主日志只写 id/kind/bytes。
3. 旧插件无声明时维持原输出，图片与文件传递不改变原件：
   - `undeclared_plugins_keep_their_output_and_files_are_referenced_only`（没有 accepts 的插件不会
     出现在 `receivers_for`；图片传递只带路径，字节内容与文件存在性都不变）。
   - `file_and_image_offers_keep_the_original_path_untouched`（core 层：file/image 的 content 就是
     原路径字面值，不复制不移动）。
   - `efto.output` 未改动（`core::plugins::output` 的既有 3 个测试仍通过）。
4. 回归与端到端（PowerShell 脚本实跑）：
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-core pipeline"`：9 passed；
     `test -p efto-app --lib pipeline`：6 passed。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：app 191 / core 366 / jsrt 60，0 failed。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1`：`ALL CHECKS PASSED`。
   - 未验证：真实 GUI 的「下一步」菜单（本轮只做命令层与模型层，菜单 UI 未做）；
     真实 V8 插件经 `efto.pipeline.offer/take` 的全链路（prelude 与 host 已接线，未有 jsrt 集成测试）；
     未在 macOS 复跑。

经 PowerShell 脚本跑适用测试和 scripts/verify.ps1，未验完不得标为 done。

## 开放问题

建议引用有效期 60 秒，限制遗留数据。审批时可指定其他方案。
