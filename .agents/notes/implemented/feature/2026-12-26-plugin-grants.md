# 插件权限声明与授权管理（第 14 项）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-plugin-grants.md`、`docs/architecture.md`（插件权限与授权边界）、`docs/plugin-development.md`（插件权限 permissions）

## 做了什么

- `crates/core/src/plugins/grants.rs`（新建）：六类 `Permission`、`permission_for(module, method)`
  作为**唯一能力归属表**、`Verdict`（Allowed / Undeclared / NotGranted / DigestChanged）、
  `GrantsFile`（按插件 id + 内容摘要保存，落盘 `~/.efto/plugin-grants.json`）、
  `content_digest(root)`（源文件 sha256，跳过隐藏项与 `node_modules`）。7 个单测。
- `crates/core/src/plugins/manifest.rs`：`permissions` 解析（未知值报错）；
  `permissions_declared` 区分「没写字段（旧插件待审）」与「显式 `[]`（不需要受控能力）」。
- `crates/app/src/host.rs`：`permission_verdict` 纯函数 + `TauriHost::check_permission`，
  `call` 与 `call_async` 入口统一校验；3 个单测（四态覆盖、JS/UI 同表、换内容失效）。
- `crates/app/src/fileapi.rs`：`plugin_file_read` / `write` / `save_as` 过同一张表。
- `crates/app/src/state.rs`：`plugin_grants` + `grant_digests` 缓存、`grants_path`、`grant_digest`、
  `approve_plugin_grants`、`revoke_plugin_grants`。
- `crates/app/src/commands.rs`：`list_plugin_grants` / `approve_plugin_grants` / `revoke_plugin_grants`
  + `PluginGrantsView`（待审三分支与迁移说明）。
- `crates/app/src/cli.rs`：`CliHost::check_permission` + `plugin-grant` 子命令（列出 / `--permissions` / `--revoke`）。
- `frontend/settings.js`：插件卡片的「权限」区块、事件处理、7 个词典 key。
- 12 个仓库插件清单补 `permissions`；`scripts/verify.ps1` 新增 6 条权限检查（并备份/还原用户的
  `plugin-grants.json`）。

## 坑

- `Permission` 枚举的 `Ord` 是按声明顺序（Network < Exec < File < Clipboard），
  不是字母序：测试里写 `vec![Clipboard, Network]` 断言失败 → 改成按集合断言 / 用声明顺序。
- 清单原本用 `#[serde(default)] permissions: Vec<String>`，无法区分「没写字段」与「写空数组」；
  改成 `Option<Vec<String>>` + `permissions_declared: bool`，设置页/CLI 的待审判定才不会误伤
  显式 `[]` 的插件。
- `PluginManifest::display_name()` 不存在（在 `PluginDescriptor` 上）→ 用 `manifest.name`。
- verify.ps1 里用中文关键词断言权限错误文案 → 脚本必须纯 ASCII。改成断言 ASCII 标记
  （`GRANT denied` / `GRANT copied` / `copied-v2`）。
- verify 会往用户真实 `~/.efto/plugin-grants.json` 写授权：脚本开头备份、结尾还原，
  否则会影响用户真实状态（也影响后续 verify 的「未授权」断言）。
- CLI 侧权限会挡住既有 `plugin-run` 检查：仓库插件（translate / hosts 等）都补 `permissions` 后，
  `verify.ps1` 全绿；但用户自己目录里的旧插件仍会是待审状态（符合 spec：不静默放行）。

## 验证

- `cargo test -p efto-core grants`：7 passed；`cargo test -p efto-app --lib host`：17 passed。
- `cargo test --workspace`：app 181 / core 351 / jsrt 60，0 failed。
- 实跑：未批准被拒（文案带能力名与去向）、批准后放行、改内容后报「需要重新确认」、撤销、
  `plugin-grant` 列表的 `pending_review`。
- `scripts/verify.ps1`：ALL CHECKS PASSED。

## 未验证

- 真实 GUI 下设置页权限区块的交互（勾选、确认、撤销）。
- macOS 未复跑。
