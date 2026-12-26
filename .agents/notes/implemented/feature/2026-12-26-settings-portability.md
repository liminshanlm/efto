# 配置迁移与跨平台兼容（第 17 项）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-settings-portability.md`、`docs/architecture.md`（配置迁移）

## 做了什么

- `crates/core/src/portable.rs`（新建）：`PortableConfig` 白名单（外观 / 快捷键 / `cmd_aliases` /
  `result_prefs` / 界面偏好 / 插件清单（ID + 版本））、`FORMAT_VERSION`、`ImportError`
  （损坏 / 高版本 / 缺版本）、`parse_import`、`NON_PORTABLE_FIELDS` + `non_portable_fields`、
  `PreviewAction` / `PreviewItem` / `ImportPreview`、`preview`、`apply`（冲突保留本机、
  快捷键冲突跳过、缺插件只列清单）、`export` / `export_json`。7 个单测。
- `crates/app/src/portable.rs`（新建）：`apply_import`（备份 → 写设置 → 写结果偏好 →
  重新应用热键，任一步失败回滚原配置与注册状态）。4 个单测。
- 命令 4 个 + 设置页关于 tab 的「配置迁移」分组 + `.row[hidden]` 规则 + 11 个新 key。

## 坑

- 白名单字段直接读 `Settings` 现有字段，**没有**加新设置项 —— spec 的「涉及文件」里写的
  `config.rs` 实际没改（在 spec 里写明了）。
- **`.row` 在 settings.css 里设了 `display: flex`**，我用 `.hidden` 控制导入预览那一行显隐 →
  必须补 `.row[hidden] { display: none; }`，否则 `hidden=true` 完全无效（这正是
  `check-frontend.js` 守的那类 bug；settings.css 不在该守卫的扫描范围里，是我自己核对的）。
- `apply` 一开始没处理 `cmd_aliases`（往返测试挂了：`None != Some("mkd")`）；补上合并
  （本机已有不覆盖）。
- `portable_apply` 里 `*lock() = settings_before; settings_before.save()` 被 move 报错 →
  克隆一份。
- 写盘/热键失败回滚一开始全写在命令里，没法单测 → 抽成 `app/src/portable.rs::apply_import`
  用闭包注入「写失败」「热键失败」。
- 英文 help 的 patch 把 `origin and previous version...` 前面的两个空格吃掉了一行，已修回。

## 验证

- `cargo test -p efto-core --offline portable`：7 passed；
  `cargo test -p efto-app --lib --offline portable::`：4 passed。
- `cargo test --workspace --offline`：app 208 / core 399 / jsrt 60，0 failed。
- `check-i18n`（726 keys）/ `check-frontend` / `node --check frontend/settings.js` 通过；
  `scripts/verify.ps1`：ALL CHECKS PASSED。

## 未验证

- 真实 GUI 里「导出… / 导入…」的保存与打开对话框、预览行显隐、应用按钮。
- 真机上跨 Windows ↔ macOS 的实际文件互导（以双份隔离 `Settings` 夹具代替）。
- macOS 未复跑。
