# 配置迁移与跨平台兼容

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P2
- **相关**: [路线图分派索引](../todo.md) 第 17 项，前置编号 9，[架构](../architecture.md)

## 背景与问题

本地偏好和插件集合迁移需要区分可携带数据与机器状态。

## 目标与非目标

提供手动离线导入导出，不引入账户、云同步或自动安装。

## 行为约定

1. 版本化 JSON 采用白名单，包含外观、快捷键、别名、固定项及插件 ID 和版本。排除密钥、授权、历史、剪贴板、索引与插件私有数据。
2. 导入先预览新增、覆盖、冲突及不支持项。平台路径和失效 ID 待用户映射，快捷键冲突跳过，缺插件只列清单。

## 边界与失败态

未知高版本或损坏文件拒绝。提交前备份，写入或热键应用失败恢复原配置和注册状态。

## 涉及文件

- `crates/core/src/portable.rs`（**新建**：`PortableConfig`（白名单：外观 / 快捷键 / `cmd_aliases` / `result_prefs` / 界面偏好 / 插件清单）、`PortableAppearance` / `PortableHotkeys` / `PortableUi` / `PortablePlugin`、`FORMAT_VERSION`、`ImportError`（3 类）、`parse_import`、`NON_PORTABLE_FIELDS` / `non_portable_fields`、`PreviewAction` / `PreviewItem` / `ImportPreview`、`preview`、`apply`、`export` / `export_json`，7 个单测）
- `crates/core/src/lib.rs`（导出 portable）
- `crates/app/src/portable.rs`（**新建**：`apply_import` —— 备份 → 写设置 → 写结果偏好 → 重新应用热键，任一步失败回滚；4 个单测）、`crates/app/src/lib.rs`（模块 + 命令注册）
- `crates/app/src/commands.rs`（`portable_export`（导出 + 保存对话框）、`portable_pick_file`、`portable_preview`（含非白名单字段列为不支持）、`portable_apply`）
- `frontend/settings.html`（关于页「配置迁移」分组）+ `frontend/settings.js`（导出 / 导入 / 预览 / 应用 / 取消）、`frontend/settings.css`（`.row[hidden]` 规则）、`frontend/locales/{zh-CN,en-US}.json`（11 个新 key）
- `docs/architecture.md`、`docs/help.{zh-CN,en-US}.md`、`docs/macos-parity-todo.md`、`docs/todo.md`、`docs/verification.md`

按 spec 涉及文件：`crates/core/src/config.rs`（**未改动** —— 白名单字段直接读 `Settings` 现有字段，没有新增设置项）、`scripts/package-plugins.ps1`（本项无涉及）；另按需求把白名单判定放在新模块 `portable.rs` 而不是塞进 `config.rs`。

## 验收标准

1. 两份隔离配置往返后可移植字段一致，敏感哨兵字符串未导出。
2. Windows 与 macOS 夹具互导，冲突和无效路径列出且不误绑。
3. 取消、损坏输入和模拟写入失败后配置不变，无下载或授权行为。

## 验证

1. 两份隔离配置往返后可移植字段一致，敏感哨兵字符串未导出：
   - `crates/core/src/portable.rs` 单测 `roundtrip_between_two_isolated_configs_keeps_portable_fields`
     （源改 `hotkey` / `theme` / `max_results` / `hide_on_blur` / `cmd_aliases` / `hidden` →
     导出 → 在另一份默认 `Settings` 上预览并应用 → 可携带字段逐项相等，未导入任何密钥/路径）。
   - `export_whitelists_only_portable_fields_and_leaks_no_secrets`（埋哨兵
     `SECRET-SENTINEL-KEY`、`C:/SECRET/node.exe`、`C:/SECRET/dir`、`C:/SECRET/shots` →
     导出文本里一个都不出现；白名单字段都在）。
2. Windows 与 macOS 夹具互导，冲突和无效路径列出且不误绑：
   - `foreign_fixture_fields_are_listed_and_never_applied`（带 `extra_dirs` / `shot_dir` /
     `node_path` / `models` 的跨平台夹具：`non_portable_fields` 列出这几项；应用后
     `extra_dirs` 空、`shot_dir`/`node_path` 仍 None、`models` 空；缺插件只列 Unsupported）。
   - `preview_lists_add_overwrite_conflict_and_missing_plugins`（重复组合 → Conflict、缺插件 →
     Unsupported、别名为 Add）。
   - `apply_skips_conflicts_and_keeps_local_on_overwrite`（本机已有别名目标不同 → 保留本机不误绑；
     冲突热键跳过，第一个热键写入）。
3. 取消、损坏输入和模拟写入失败后配置不变，无下载或授权行为：
   - 取消：`cancel_leaves_settings_untouched`（预览是只读的，`hotkey` 与 `max_results` 不变）+
     `crates/app/src/portable.rs::cancel_does_not_call_apply_and_changes_nothing`。
   - 损坏输入：`rejects_unknown_high_version_and_malformed_files`（坏 JSON → Malformed、
     `version:99` → UnsupportedVersion、缺版本 → MissingVersion）。
   - 写入失败回滚：`crates/app/src/portable.rs::failed_write_leaves_settings_untouched`
     （写设置闭包返回 Err → 报错含「恢复原配置」、内存配置不变、备份文件已写）。
   - 热键失败回滚：`failed_rebind_rolls_back_configuration`（rebind 返回 Err →
     内存恢复旧值，且最后一次写入磁盘的是旧配置）。
   - 无下载/授权行为：`apply_import` 不触碰 `plugin-grants.json` 与任何网络能力（命令只读写
     settings / result-prefs / 备份文件）。
4. 回归与端到端（PowerShell 脚本实跑）：
   - `cargo test -p efto-core --offline portable`：7 passed；
     `cargo test -p efto-app --lib --offline portable::`：4 passed。
   - `test --workspace --offline`：app 208 / core 399 / jsrt 60，0 failed。
   - `node scripts/check-i18n.js`（726 keys）、`node --check frontend/settings.js`、
     `node scripts/check-frontend.js` 通过；`scripts/verify.ps1`：`ALL CHECKS PASSED`。
   - 未验证：真实 GUI 里「导出… / 导入…」的保存与打开对话框、预览行显隐与「应用导入」按钮；
     真机上跨 Windows ↔ macOS 的实际文件互导（以双份隔离 `Settings` 夹具代替）；未在 macOS 复跑。

## 开放问题

默认合并且保留本机冲突项，用户逐项决定覆盖。审批时可指定其他方案。
