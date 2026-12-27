# 随附插件旧摘要授权：统一拒绝与待确认展示

- **Date**: 2026-12-27
- **Status**: proposed
- **相关**: [随附插件默认开放](../../../../docs/specs/2026-12-26-bundled-plugin-default-grants.md)、[官方插件集合](../../../../docs/official-plugins.md)、[验证](../../../../docs/verification.md)、[macOS 同步清单](../../../../docs/macos-parity-todo.md)

## 现象

AI 对话的 Agent 终端提示「AI 对话插件内容已变化，Agent 终端需重新确认授权：设置 → 插件 → 权限」，设置页却常把 ai-chat 标为「默认开放」，只提供「撤销授权」，无法重新确认。

## 根因与证据

- 随附插件已有旧摘要记录时，`verdict_with_default` 先判断 `default_open && !is_revoked`，直接放行普通受控能力；`effective_granted`、设置页 `list_plugin_grants` 和 CLI 展示也跳过旧记录，报告「默认开放、非待审」。
- `terminal_guard` 单独检查 `has_stale`，因此同一条旧授权对普通能力放行、对终端拒绝；页面没有待确认分支，与实际拒绝不一致。
- 2026-12-27 本机核对：`~/.efto/plugin-grants.json` 中 ai-chat 的授权为 14:38:17 保存的当前内容摘要，但运行中的 efto 于 13:02 启动，持有启动时载入的旧表；授权表不会随外部文件改写刷新。独立 CLI 是另一进程，用最新的表报告 `default_granted:true`、`pending_review:false`。该旧进程没有更新模块的启动门控；源码里的官方更新改动属于并行工作。

## 做法

- `crates/core/src/plugins/grants.rs`：新增 `uses_default_grant`，仅随附插件从未留下任何授权/撤销记录时才算实际默认开放；`verdict_with_default` 与 `effective_granted` 都用它，已有旧摘要时返回 `DigestChanged` / 空授权集合。新增 `GrantReview` 与 `GrantsFile::review`，供设置页与 CLI 共用待审分类（未声明、撤销、旧摘要、尚未确认、无需确认）。
- `crates/app/src/host.rs`：把 `terminal_guard` 的授权记录检查抽成纯函数 `terminal_grant_check`，仍单独拒绝已撤销及摘要过期；用回归测试锁定它与普通能力在同一授权状态下的一致口径。
- `crates/app/src/commands.rs`：权限视图保留 `default_granted` 表示随附身份，新增 `default_open` 表示此刻是否实际生效；待审与获批范围由 core 统一给出。已有旧摘要的随附 ai-chat 此时报告待确认、`granted: []`，前端沿用既有逻辑显示「确认授权所选范围」；撤销后同样可重新确认。
- `crates/app/src/cli.rs`：`plugin-grant --json` 新增 `default_open`，`pending_review` 由 `review` 计算，文本状态使用 `default_open`。
- `frontend/settings.js`：只有 `default_open` 才显示「默认开放」提示与标签，待确认原因与确认按钮用后端结果。
- 同步 `docs/architecture.md`、`docs/plugin-development.md`、中英文帮助、官方插件文档和 macOS 同步清单。

## 契约与边界

从未留下记录的随附插件仍直接开放；第三方插件没有默认开放；已确认过的随附插件升级或被替换后，普通能力与终端在重新确认前都不可用；只批准新摘要下的声明子集时，不自动补全未确认能力；撤销跨摘要保持。`terminal_grant_check` 仍把任何过期记录视为需确认，尚未接入新的官方更新门控的旧构建也维持这一保护。没有修改插件清单、授权存储格式或本机授权文件，没有自动重启进程或替换其二进制。

## 验证

- 核心回归 `bundled_plugin_stale_user_grant_requires_reconfirmation_instead_of_default_open`：修复前定向运行 exit=101，预期 `DigestChanged(Clipboard)` 实际为 `Allowed`；修复后通过。并行更新模块加入 `verdict_for_switch` 后，最新源码上定向复跑 `plugins::grants::tests::bundled`：2 passed / 0 failed，exit=0，覆盖旧摘要、按新摘要确认子集、撤销保持、从未留记录的随附插件、第三方插件。
- 设置页权限视图回归 `grants_view_marks_bundled_plugin_with_stale_record_pending_and_reopenable` 在应用尚可编译时定向实跑通过（1 passed / 0 failed）；覆盖无记录默认开放、旧摘要待确认且清空授权、当前摘要确认、撤销后待确认。
- 最新集成源码上，`bundled_terminal_and_capabilities_both_wait_for_reconfirmation_after_content_change` 定向实跑：1 passed / 0 failed，exit=0；该次编译后 `official_update.rs` 与 `update_apply.rs` 又被并行改动，最终重试请求和 CLI 重建均在并行更新文件编译失败，不能沿用为最终构建通过。
- `node --test plugins/ai-chat/tests/agent.test.js`：22 passed / 0 failed，exit=0。`node scripts/check-frontend.js`、`node scripts/check-i18n.js`（831 keys，2 languages）、`node --check frontend/settings.js` 均 exit=0。
- `scripts/verify.ps1` 未新增用例；实际授权文件没有改动。
- 限制与未验证：并行工作持续改动 `grants.rs`、`state.rs`、`official_update.rs`、`update_apply.rs`。最终应用库全量测试因 `update_apply.rs` 的 `RebootPlan` 字段 / 比较不匹配（`assets`、`Option<&RebootPlan>`）编译失败，无整体应用测试计数。最新核心库全量运行 424 项中 422 passed / 2 failed，新增的两个切换授权用例失败：`pending_switch_is_bound_to_both_exact_digests` 的测试夹具没有旧摘要授权却预期 `File` 可用；`update_grant_preserved_subset_and_new_capability_confirmation` 的预期权限顺序与返回的排序不一致。它们属于更新切换工作，未改动以让它们通过。未在真实设置窗口点击确认，未重启或替换用户正在运行的 efto，未在 macOS 复跑。旧进程可能继续提示，需重启加载修复后的构建再到权限页确认。

## 收尾条件

- 先在独立收尾中让并行更新模块通过编译与全量单测；本次不修改它的 `RebootPlan` 或 `grants.rs` 更新切换逻辑。
- 并行更新模块收尾且授权判定契约稳定后，重跑核心全量、应用库全量；若更新切换逻辑影响本次口径，应先对齐并重新验证，不覆盖对方未提交改动。
- 用新构建只读核对 `efto-cli plugin-grant --json` 对真实 `ai-chat` 的 `pending_review`、`default_open` 与 `granted`，再在用户同意后重启安装构建并实际确认一次授权。当前没有做这些运行态步骤。
