# 随附插件默认开放其声明的权限

- **Date**: 2026-12-26
- **Status**: approved
- **优先级**: P1
- **相关**: [插件权限声明与授权管理](2026-12-26-plugin-grants.md)，[架构](../architecture.md)，[官方插件集合](../official-plugins.md)

## 背景与问题

插件权限边界落地后，**每个随 efto 一起分发的插件**首次使用受控能力前都要用户在
设置 → 插件 里逐个勾选确认。这些插件的代码随安装包一起发布、与宿主同版本、由项目自己维护，
用户没有可判断的信息，确认动作只是纯粹的摩擦：装好打开 markdown、text-beautify、ocr
都要先点一次授权，否则只会拿到「权限尚未授权」的报错。

## 目标与非目标

- 目标：随 efto 附带的插件（安装包内置目录里的插件 id）**默认开放它在清单里声明的权限**，
  首次运行受控能力即可用，不需要用户手动设置或确认。
- 非目标：不改第三方插件的声明 + 确认流程；不做 OS 级沙箱；不放开 `Undeclared`
  （清单没声明就调用的能力照样拒绝）；不改变内容摘要作为授权键的规则。

## 行为约定

1. **判定按插件 id**：`Settings::bundled_plugin_dir()` 里的插件 id 集合（只读清单 `name`，
   不算内容摘要）构成「随附插件集合」。发现的插件 id 命中该集合即视为随附插件，
   与它的根目录位置无关（开发机 `~/.efto/plugins` 是指向仓库 `plugins/` 的联接、
   用户覆盖副本、从官方 zip 导入的同 id 插件都命中）。
2. **默认开放的是「清单声明的范围」**：随附插件在没有用户记录时，对每个已声明能力判定为
   `Allowed`；未声明的能力仍是 `Undeclared`（先看清单，再看默认开放）。
3. **用户记录优先**：一旦该 id 在 `~/.efto/plugin-grants.json` 里有记录（用户确认过范围、
   或撤销过），判定完全回到原有规则（按 id + 摘要比对、`NotGranted` / `DigestChanged`）。
   默认开放只在**没有记录**时生效。
4. **撤销保持撤销**：设置页「撤销授权」/ `efto-cli plugin-grant <id> --revoke` 不再删除记录，
   而是留一条 `granted: []` 的记录（摘要为当前摘要）。因此撤销过的随附插件重启后仍保持撤销，
   直到用户重新确认；这一条同时适用于第三方插件。
5. **内容变化不再要求重新确认（仅随附插件）**：随附插件随安装包升级换代，用户没有确认过，
   没有记录可失效 —— 默认开放直接对新内容生效。第三方插件的记录仍按摘要失效。
6. **设置页与 CLI 展示**：`list_plugin_grants` / `plugin-grant` 列表对「默认开放的随附插件」
   报告 `default_granted: true`、`granted` = 声明范围、`pending_review: false`，
   设置页在摘要里标出「随附插件 · 默认开放」，能力清单勾选并按只读展示，仍提供「撤销授权」按钮。
   第三方插件与旧插件（没写 `permissions`）的展示与待审规则不变。
7. **清单补齐**：随附插件若调用了清单里没声明的受控能力（默认开放也救不了 `Undeclared`），
   必须在同一次改动里把 `permissions` 补全。本次补 `plugins/dev-tools` 的 `clipboard` 与 `file`。

## 边界与失败态

- `bundled_plugin_dir()` 不存在（单测、`cargo run` 且 exe 同级无 `plugins/`）→ 随附集合为空，
  行为与改动前完全一致。
- 未声明能力仍返回 `Undeclared`，不会因为随附身份放行。
- 撤销记录落盘失败只记诊断日志，内存中的撤销仍然生效；下一次能力检查即拒绝。
- 已知取舍（明确接受）：按 id 判定意味着用户把同名插件放进 `~/.efto/plugins` 覆盖随附副本时，
  覆盖副本沿用随附插件的默认开放。这是用户确认过的判定口径；发现覆盖时不做额外提示。

## 涉及文件

- `crates/core/src/plugins/grants.rs`（`verdict_with_default` 增加 `default_open` 参数、
  `verdict` 委托为 `false`；`GrantsFile.revoked` 撤销标记 + `is_revoked`；
  `revoke` 同时留标记、`approve` 清标记；`effective_granted` 统一展示/判定口径；+ 单测）
- `crates/core/src/plugins/registry.rs`（`PluginRegistry::bundled_plugin_ids()`：扫内置目录，
  只读清单 `name`）
- `crates/app/src/state.rs`（`bundled_ids` 缓存 + `is_bundled_plugin`；`set_bundled_ids_for_test`
  供单测注入随附集合）
- `crates/app/src/host.rs`（`permission_verdict` 增加 `default_open` 参数；
  `check_permission` 传 `is_bundled_plugin`；单测覆盖随附/第三方/撤销）
- `crates/app/src/actions.rs`、`crates/app/src/workflow.rs`（两处判定同样传 `default_open`；
  工作流两个单测显式注入随附集合 / 撤销标记）
- `crates/app/src/cli.rs`（`CliHost` 缓存随附集合并传入判定；`plugin-grant` 列表输出
  `default_granted` / `revoked`，文本模式加「已撤销」「随附默认开放」）
- `crates/app/src/commands.rs`（`PluginGrantsView.default_granted`、`list_plugin_grants` 展示与
  待审规则）
- `frontend/settings.js` + `frontend/locales/{zh-CN,en-US}.json`（默认开放提示与按钮）
- `plugins/dev-tools/efto-plugin.json`（补 `permissions: ["clipboard", "file"]`）
- `docs/architecture.md`、`docs/plugin-development.md`、`docs/help.zh-CN.md`、
  `docs/help.en-US.md`、`docs/official-plugins.md`、`docs/verification.md`、
  `docs/macos-parity-todo.md`、`plugin-sdk/efto.d.ts`
- `scripts/verify.ps1`（新增 `bundled plugin default grants` 6 条端到端检查）

## 验收标准

1. 随附插件在没有授权记录时可直接使用其声明的受控能力；第三方插件仍然要确认。
2. 随附插件调用未声明的能力仍被拒绝（`Undeclared`）。
3. 撤销随附插件的授权后立即拒绝，重启（新进程）后仍保持撤销，重新确认后恢复。
4. 设置页与 `plugin-grant` 列表把默认开放的随附插件标为已开放、非待审。
5. `dev-tools` 声明的权限覆盖它调用的剪贴板与外链能力。

## 验证

1. 随附插件在没有授权记录时可直接使用其声明的受控能力；第三方插件仍然要确认：
   - 单测 `plugins::grants::tests::bundled_default_open_yields_to_revoke_and_stays_off_after_content_change`
     （`default_open=true` 无记录 → `Allowed`；`default_open=false` → `NotGranted`）；
   - 单测 `host::tests::bundled_plugin_is_open_by_default_and_stays_revoked`
     （`system.copyText` / `file.read` 直接放行；第三方 `NotGranted`）；
   - `scripts/verify.ps1` → `OK (bundled plugin open by default)`；
   - 手工 CLI：清掉 `markdown` / `translate` 记录后 `efto-cli plugin-run` 均 `ok:true`。
2. 随附插件调用未声明的能力仍被拒绝（`Undeclared`）：两处单测都断言
   `未在清单` 文案；`verdict_with_default` 把声明检查放在最前面。
3. 撤销后立即拒绝、重启仍撤销、重新确认恢复：
   - `scripts/verify.ps1` → `OK (bundled plugin revoked)` / `OK (revoked bundled plugin stays
     refused)` / `OK (bundled plugin re-approved)` / `OK (re-approved bundled plugin works again)`
     （每条都是新进程 = 重启等价）；
   - 手工 CLI：`plugin-grant markdown --revoke` 写 `"revoked": ["markdown"]` 后，
     `plugin-run` 的 `copyText` 收到「权限 clipboard 尚未授权」；`--permissions clipboard`
     重新批准后恢复且撤销标记消失。
4. 设置页与 `plugin-grant` 列表把默认开放的随附插件标为已开放、非待审：
   - `scripts/verify.ps1` → `OK (list marks bundled plugins default_granted)`；
   - `efto-cli plugin-grant --json` 每个随附插件 `default_granted:true` / `pending_review:false`
     （`hello-js` 例外：清单没写 `permissions`，仍待审）；
   - 设置页 `grantsBlock` 的「默认开放」标签与提示文案（未做 GUI 目视，见未验证）。
5. `dev-tools` 声明的权限覆盖它调用的剪贴板与外链能力：清单改为
   `["clipboard", "file"]`；`efto-cli plugin-grant --json` 里 dev-tools
   `declared:["file","clipboard"]`、`granted:["file","clipboard"]`、`pending_review:false`。

回归：`cargo test --workspace` app 212 / core 401 / jsrt 60，0 failed；`check-i18n` 728 keys、
`check-frontend` 通过；`scripts/verify.ps1` 整份 `ALL CHECKS PASSED`（顺带修掉 `ReadOut` 等
三处输出读取缺 `-Encoding UTF8` 导致 PowerShell 5.1 下 `enum` 断言误报的既有问题）。

未验证：GUI 设置页的「默认开放」提示与撤销按钮目视（需重启 efto）；macOS 侧复跑。

## 开放问题

已由用户确认：
- 判定口径 = 按插件 id 命中随附插件集合（不做根目录判定）。
- 撤销保留：可撤销，撤销后保持撤销直到重新确认。
