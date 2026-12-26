# 插件来源、分发与更新（第 16 项）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-plugin-distribution.md`、`docs/architecture.md`（插件来源、分发与更新）

## 做了什么

- `crates/core/src/plugins/distribution.rs`（新建）：`InstallSource` / `InstallRecord` /
  `InstallLedger`、`RemoteSource` / `SourceConfig`（默认空 → 零请求）、`IndexEntry` /
  `SourceIndex`、`UpdateError`（12 类）、`parse_version` / `compare_version` /
  `check_source_url` / `sha256_hex`、`verify_index_signature`（Ed25519，`ring`）、
  `base64_{de,en}code`、`PendingUpdate` / `evaluate_update`、`generate_keypair` / `sign_bytes`。
  9 个单测。
- `crates/core/Cargo.toml`：加 `ring = "0.17"`（离线缓存已有）。
- `crates/app/src/source.rs`（新建）：`record_local_install`、`check_updates`、`apply_update`、
  `switch_with_backup`、`installed_sources`。12 个单测。
- 命令 4 个 + `import_plugin` 记录来源；设置页「来源与更新」分组；10 个新词典 key。

## 坑

- `ring` 的 `Ed25519KeyPair::public_key()` 需要 `use ring::signature::KeyPair;`（trait 方法
  在 trait 上，不在类型上）—— 不加就是「no method named public_key」。
- app 没有 `sha2` 依赖：`sha256_hex` 放在 core 的 distribution 里，app 再转发一层。
- `evaluate_update` 一开始把「全新安装（没有已装版本）」也当成「新增权限未批准」拒绝
  （`new_permissions` 针对空集合全量了）→ 改为**只在已有安装时**才拒绝权限新增；
  全新安装把声明范围列进待确认项，由用户确认时一并批准。
- `switch_with_backup` 的测试数据一开始只放了 `main.js` 没有清单，导致"恢复后清单也在"断言失败
  —— 是测试数据的问题，不是逻辑问题（staged 里补上清单）。
- 加 `ring` 之后普通 cargo 命令会因为尝试拉索引而卡在 "spurious network error"：
  这台机器离线，要带 `--offline`（Cargo.lock 已更新，后续构建不再需要联网）。

## 验证

- `cargo test -p efto-core --offline distribution`：9 passed；
  `cargo test -p efto-app --lib --offline source::`：12 passed。
- `cargo test --workspace --offline`：app 204 / core 392 / jsrt 60，0 failed。
- `check-i18n`（715 keys）/ `check-frontend` / `node --check frontend/settings.js` 通过；
  `scripts/verify.ps1`：ALL CHECKS PASSED。

## 未验证

- 真实 HTTPS 源 + 真签名的端到端联网检查（本轮用本地生成的 Ed25519 密钥对做验签测试）。
- 设置页「来源与更新」的真实 GUI 交互。
- macOS 未复跑。
