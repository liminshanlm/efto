# 插件权限声明与授权管理

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P1
- **相关**: [路线图分派索引](../todo.md) 第 14 项，前置编号 5，[架构](../architecture.md)

## 背景与问题

现有平台权限探测不能表达单个插件的能力授权。

## 目标与非目标

建立宿主能力授权边界，不宣称提供完整 OS 沙箱。

## 行为约定

1. 清单 permissions 按能力列举，覆盖网络、外部执行、文件读写、剪贴板读写、上下文接收。实现前列出各能力对应 JS、UI IPC 和宿主入口，未知项拒绝。
2. 安装展示来源和请求范围，按插件 ID 与内容摘要保存授权。新增权限或内容变化须重新确认。旧插件无声明进入待审状态，展示迁移说明，禁止静默全放行。
   > 2026-12-26 后续修订：随 efto 一起附带的插件改为**默认开放**其声明范围、不需要用户确认
   > （仍可撤销，撤销跨内容摘要保持到重新确认为止），见
   > [随附插件默认开放权限](2026-12-26-bundled-plugin-default-grants.md)。第三方插件与旧插件
   > 的口径不变。

## 边界与失败态

执行端统一拒绝未声明、未授权和已撤销请求。非交互 CLI 无授权返回明确错误。列出未受控原生或网页通道，无法约束时禁止不受信插件使用该通道。

## 涉及文件

- `crates/core/src/plugins/grants.rs`（**新建**：`Permission` 六类、`permission_for` 唯一能力归属表、
  `Verdict`（Allowed/Undeclared/NotGranted/DigestChanged）、`Grant`/`GrantsFile`（按 id+摘要存授权、
  `approve`/`revoke`/`revoke_permission`/`granted_of`/`has_stale`）、`content_digest`（sha256），7 个单测）
- `crates/core/src/plugins/mod.rs`（导出 `grants` 与类型）
- `crates/core/src/plugins/manifest.rs`（`permissions` 解析 + 未知项拒绝；`permissions_declared`
  区分「没写字段」与「显式写 `[]`」；+1 个单测）
- `crates/app/src/state.rs`（`plugin_grants` / `grant_digests` 字段、`grants_path` / `grant_digest` /
  `invalidate_grant_digest` / `approve_plugin_grants` / `revoke_plugin_grants`）
- `crates/app/src/host.rs`（`permission_verdict` 纯函数 + `TauriHost::check_permission`；
  `call` 与 `call_async` 入口统一校验；3 个单测）
- `crates/app/src/fileapi.rs`（`plugin_file_read`/`write`/`save_as` 过同一张能力表）
- `crates/app/src/commands.rs`（`list_plugin_grants` / `approve_plugin_grants` / `revoke_plugin_grants`
  + `PluginGrantsView`）
- `crates/app/src/cli.rs`（`CliHost::check_permission` + `call`/`call_async` 校验；
  `plugin-grant` 子命令：列出 / `--permissions` / `--revoke`；`USAGE` 与 `capabilities`）
- `crates/app/src/ui.rs`（`shared_view_capabilities_are_in_the_capability_table` 测试确认 UI 侧受限）
- `crates/app/src/lib.rs`（命令注册）
- `plugins/*/efto-plugin.json`（12 个仓库插件补 `permissions`）
- `frontend/settings.js`（设置 → 插件的「权限」区块：请求范围、待确认原因、确认/撤销）
- `frontend/locales/{zh-CN,en-US}.json`（7 个新 key）
- `scripts/verify.ps1`（新增 6 条权限检查：拒绝 → 授权 → 放行 → 换内容失效 → 撤销 → 列表）
- `docs/architecture.md`、`docs/plugin-development.md`、`docs/help.{zh-CN,en-US}.md`、`docs/macos-parity-todo.md`、`docs/todo.md`、`docs/verification.md`

未改动：`crates/jsrt/src/ipc.rs`（不需要：权限在宿主侧判定，jsrt 只负责把 Err 变成 Promise reject）；
`plugin-sdk/efto.d.ts`（无新 API 契约，`permissions` 属清单字段，写在 `docs/plugin-development.md`）。

## 验收标准

1. 各能力逐项覆盖允许、缺声明、拒绝、撤销，JS 与 UI 通道结果一致。
2. 同 ID 替换内容不继承旧授权，旧插件迁移后可恢复运行。
3. 伪造来源或绕过前端直接调用仍被拒绝，CLI 无弹窗挂起。

## 验证

1. 各能力逐项覆盖允许、缺声明、拒绝、撤销，JS 与 UI 通道结果一致：
   - `crates/core/src/plugins/grants.rs` 单测 `verdict_distinguishes_undeclared_not_granted_and_digest_change`（Undeclared/NotGranted/DigestChanged 三种判定）、`capability_map_covers_declared_areas`（ai.chat/ocr→network、efto.exec/runtime.run/hosts.save→exec、system.copyText/pasteText→clipboard、shell.openPath→file、ui.showList→ui、db.get/notify.show→None）、`messages_are_distinct_and_actionable`（三种文案互不相同）、`approve_replaces_old_record_and_revoke_permission_is_narrow`、`grants_file_roundtrips_through_disk`。
   - `crates/app/src/host.rs` 单测 `every_controlled_capability_has_four_verdicts_identical_across_channels`（对 6 个受控能力逐个跑「缺声明 → 未授权 → 批准后放行 → 撤销后再拒绝」，并断言不受控能力始终放行）、`ui_only_channels_share_the_same_capability_table`（file.read/write/saveAs → File，JS 与 UI 同一张表）。
   - `crates/app/src/ui.rs` 测试 `shared_view_capabilities_are_in_the_capability_table`。
2. 同 ID 替换内容不继承旧授权，旧插件迁移后可恢复运行：
   - 单测 `content_change_revokes_inheritance_until_reapproved`（d1 批准 → d2 拒绝「重新确认」→ d2 重新批准后放行 → d1 不再被接受）、`digest_changes_with_content_and_ignores_hidden_and_node_modules`（内容/新增文件改变摘要，隐藏文件与 node_modules 不影响）。
   - `manifest::tests::permissions_are_parsed_and_unknown_entries_rejected`（缺省 = 空集合且 `permissions_declared=false`；未知值报「未知权限」）。
   - 实跑（`--json` 摘录）：同 id 改 `main.js` 后 `plugin-run` 输出 `插件内容已变化，权限 clipboard 需要重新确认`；`plugin-grant <id> --permissions clipboard` 后再次运行输出 `copied-ok-v2`。
3. 伪造来源或绕过前端直接调用仍被拒绝，CLI 无弹窗挂起：
   - `verify.ps1` 新增权限块 6 条全过：未批准能力被拒（`GRANT denied` 且 `permission ... 尚未授权`）→ 批准 → 放行 → 换内容后重新被拒（`插件内容已变化`）→ 撤销 → 列表含 `pending_review`。
   - CLI 非交互：`CliHost::check_permission` 返回明确错误并附「cli 非交互，无法弹窗授权」，实测 `plugin-run` 立即返回（`ok:true`，日志里有拒绝文案），无挂起。
   - `approve_plugin_grants` 拒绝清单外的能力（「没有声明权限 X，不能授权」），`plugin-grant` 同样拒绝（`not_declared`）。
   - UI 侧 `plugin_of` 从窗口 label 反查插件 id，命令内部一律再过 `check_permission`，伪造来源无效。
4. 回归与端到端（PowerShell 脚本实跑）：
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-core grants"`：7 passed；`test -p efto-app --lib host`：17 passed。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：app 181 / core 351 / jsrt 60，0 failed。
   - `node scripts/check-i18n.js`（687 keys）、`node --check frontend/settings.js` 通过。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1`：`ALL CHECKS PASSED`。
   - 未验证：真实 GUI 下设置页权限区块的交互（需真 WebView2 手测）；未在 macOS 复跑。

经 PowerShell 脚本跑适用测试和 scripts/verify.ps1，未验完不得标为 done。

## 开放问题

需重点确认旧插件升级策略，建议待审以免隐式授权。审批时可指定其他方案。
