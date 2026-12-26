# 插件来源、分发与更新

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P2
- **相关**: [路线图分派索引](../todo.md) 第 16 项，前置编号 14，[架构](../architecture.md)

## 背景与问题

已有目录和 ZIP 导入，仍需来源追踪和可靠升级。

## 目标与非目标

提供可选目录源与手动更新，不建公开市场或后台自动安装。

## 行为约定

1. 默认关闭远程访问。用户显式配置 HTTPS 源并检查时展示 ID、版本、来源、变更及权限差异。本地导入也记录摘要与来源类型。
2. 源需预置信任公钥验证签名索引，使用成熟库核验包摘要与版本。复用安全解包，在暂存区检查清单及兼容性，确认后切换并保留上一版本。

## 边界与失败态

签名失败、降级、路径逃逸、来源切换未确认或新增权限未批准均不替换。失败恢复旧包，不覆盖用户数据。

## 涉及文件

- `crates/core/src/plugins/distribution.rs`（**新建**：`InstallSource` / `InstallRecord` / `InstallLedger`、`RemoteSource` / `SourceConfig`（默认空 = 零请求）、`IndexEntry` / `SourceIndex`、`UpdateError`（12 类）、`parse_version` / `compare_version` / `check_source_url` / `sha256_hex`、`verify_index_signature`（Ed25519，`ring`）、`base64_{de,en}code`、`PendingUpdate` / `evaluate_update`、`generate_keypair` / `sign_bytes`，9 个单测）
- `crates/core/src/plugins/mod.rs`（导出 distribution）、`crates/core/Cargo.toml`（加 `ring = "0.17"`，离线缓存已有）
- `crates/app/src/source.rs`（**新建**：源配置与安装记录落盘、`record_local_install`、`check_updates`（只在启用源时联网、HTTPS + 验签 + 摘要）、`apply_update`（下载 → 摘要 → 暂存校验 → 备份 → 切换）、`switch_with_backup`、`installed_sources`，12 个单测）
- `crates/app/src/commands.rs`（`import_plugin` 记录来源与摘要；`plugin_sources` / `plugin_sources_save` / `plugin_sources_check` / `plugin_sources_apply`）、`crates/app/src/lib.rs`（模块 + 命令注册）
- `frontend/settings.html` + `frontend/settings.js`（插件页「来源与更新」分组：检查更新、来源/上一版本、逐项确认更新）、`frontend/locales/{zh-CN,en-US}.json`（10 个新 key）
- `docs/architecture.md`、`docs/help.{zh-CN,en-US}.md`、`docs/macos-parity-todo.md`、`docs/todo.md`、`docs/verification.md`

未改动：`scripts/package-plugins.ps1`（打包侧已在第 15 项加了发布闸门）；`plugin-sdk/efto.d.ts`（没有新增插件 API，源与更新是宿主侧能力）。

## 验收标准

1. 默认启动零目录请求，测试源检查后仅用户确认才更新。
2. 篡改索引或包、越界路径、拒绝权限均保留原版本。
3. 注入切换失败后旧版仍可运行，离线可查看已安装来源。

## 验证

1. 默认启动零目录请求，测试源检查后仅用户确认才更新：
   - `crates/core/src/plugins/distribution.rs` 单测 `source_config_is_off_by_default`
     （默认空配置 `has_enabled()==false`；配了源但 `enabled=false` 仍不发请求）。
   - `crates/app/src/source.rs` 单测 `default_has_no_sources_and_check_refuses_without_any_request`
     （无启用源时 `check_updates` 与 `apply_update` 都直接报「没有启用的插件源」，不尝试下载）。
   - 更新只在用户点「更新到 x」（`plugin_sources_apply`）时执行；前端不点不发请求。
2. 篡改索引或包、越界路径、拒绝权限均保留原版本：
   - 篡改索引：`signature_verifies_and_tampering_is_rejected`（改 payload / 改签名 / 换公钥 →
     `BadSignature`；格式错 → `Malformed`）。
   - 包摘要：`DigestMismatch`（`evaluate_update` + `apply_update` 里 sha256 核对；`sha256_hex`
     有已知向量测试 `digest_helper_matches_known_value`）。
   - 越界路径：复用 `import.rs` 的 `zip_paths_cannot_escape`（暂存解包走同一个 `import_path`）。
   - 权限：`new_permissions_must_be_approved_first`（已有安装且新增权限 → `NewPermissions` 拒绝；
     相同/更少权限放行）；`downgrade_and_same_version_change_are_rejected`
     （降级拒绝、同版本摘要不同拒绝、同版本同摘要 → 无更新）、`unknown_origin_is_not_auto_updated`。
   - 源必须 HTTPS：`source_url_must_be_https` + `sources_must_be_https_and_default_disabled`
     （http 源保存直接拒绝）。
3. 注入切换失败后旧版仍可运行，离线可查看已安装来源：
   - `switch_failure_restores_the_old_version`（切到新版成功 → 再用不存在的暂存源触发失败 →
     目标目录仍是可运行的新版、清单还在；成功时旧版留在备份目录）、
     `switch_without_previous_version_creates_target`（全新安装不产生备份）。
   - 离线查看来源：`ledger_tracks_source_and_previous_version`（本地/远程来源标签、上一版本、
     序列化往返）+ `local_install_is_recorded_and_listed_offline`（`import_plugin` 成功后记录来源，
     `plugin_sources` 能列出；读 `plugin-installs.json` 不需网络）。
4. 回归与端到端（PowerShell 脚本实跑）：
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-core --offline distribution"`：9 passed；
     `test -p efto-app --lib --offline source::`：12 passed。
   - `test --workspace --offline`：app 204 / core 392 / jsrt 60，0 failed。
   - `node scripts/check-i18n.js`（715 keys）、`node --check frontend/settings.js`、`node scripts/check-frontend.js` 通过。
   - `scripts/verify.ps1`：`ALL CHECKS PASSED`。
   - 未验证：真实 HTTPS 源 + 真签名的端到端联网检查（本轮用本地生成的 Ed25519 密钥对做验签测试，
     未对公网源实测）；设置页「来源与更新」的真实 GUI 交互；未在 macOS 复跑。

## 开放问题

建议单一受信源起步，发布密钥由维护者离线管理。审批时可指定其他方案。
