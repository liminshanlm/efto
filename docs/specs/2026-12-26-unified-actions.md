# 统一结果动作与插件扩展

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P1
- **相关**: [路线图分派索引](../todo.md) 第 8 项，前置编号 7、14，[架构](../architecture.md)

## 背景与问题

文件动作、窗口菜单与通用动作各有交互和执行分支。

## 目标与非目标

共享动作描述与调度，保留既有默认操作和专用快捷键。

## 行为约定

1. 以命名空间 ID、标题、适用类型、来源和所需能力描述动作。先接应用、文件、窗口和选区，内置在前，同组按稳定 ID 排序。
2. Enter 执行原默认动作，Tab 在支持的结果上展开菜单，Esc 退一级并恢复选中项。已有专用键位优先。

## 边界与失败态

插件通过清单声明动作，不运行插件做枚举。执行前复查目标、插件启用状态及权限，外部执行统一经 core/src/exec.rs。

## 涉及文件

- `crates/core/src/actions.rs`（**新建**：`TargetKind`、`ActionSource`、`Action`、`ActionRegistry`
  （`register`/`get`/`for_target`/`from_manifest`/`builtin`）、`RegisterError`、`is_valid_action_id`、
  `ExecCheck`、`check_execute`，9 个单测）
- `crates/core/src/lib.rs`（导出 `actions`）
- `crates/core/src/plugins/manifest.rs`（清单 `actions` 字段；`permissions_declared` 时同批加上）
- `crates/app/src/actions.rs`（**新建**：`registry_of` / `actions_for` / `find_action` / `recheck`，
  4 个单测）
- `crates/app/src/commands.rs`（`result_actions` / `result_action_check` / `result_action_run`）
- `crates/app/src/lib.rs`（模块声明 + 命令注册）
- `frontend/app.js`（文件菜单走 `result_actions('file')` 并追插件动作；窗口行 `Tab` 展开菜单、
  `Esc` 退一级并恢复原行；`placeMenu` 抽出）
- `frontend/locales/{zh-CN,en-US}.json`（6 个新 key）
- `plugin-sdk/efto.d.ts`（`EftoManifestAction` 清单动作类型）
- `docs/architecture.md`、`docs/plugin-development.md`、`docs/help.{zh-CN,en-US}.md`、`docs/macos-parity-todo.md`、`docs/todo.md`、`docs/verification.md`

未改动（原计划列出但不需要）：`frontend/actions.js`（通用动作菜单已按上下文类型工作，
这次统一的是结果动作的动作表）；`crates/core/src/plugins/manifest.rs` 的解析复用现有 `actions` 字段路径
（只加了字段）。

## 验收标准

1. 同一文件从搜索与文件缓冲打开时共有动作 ID 一致，原 Ctrl+Enter 可用。
2. 窗口菜单取消恢复原行，已关闭窗口明确报失效。
3. 重复 ID 拒绝注册，停用或撤权后旧菜单无法执行插件动作。

## 验证

1. 同一文件从搜索与文件缓冲打开时共有动作 ID 一致，原 Ctrl+Enter 可用：
   - `crates/app/src/actions.rs` 单测 `file_buffer_short_names_match_unified_action_ids`
     （`file_action` 接受的全部短名 open / open_with / reveal / copy_path / copy_file /
     add_buffer / delete / remove_buffer 在统一表里都有 `file.<短名>` 对应 ID；`file.add_buffer` 存在）。
   - `crates/core/src/actions.rs` 单测 `builtin_registry_has_the_documented_ids_and_order`
     （9 个文件动作 ID、6 个选区动作 ID、应用与窗口动作都在；同组按 ID 稳定排序）。
   - `Ctrl+Enter` 仍走 `fileAction(path, 'add_buffer')`（`app.js` 未改动这条分支），
     该短名在统一表里有对应 ID。
2. 窗口菜单取消恢复原行，已关闭窗口明确报失效：
   - `app.js`：`openRowMenu` 前把 `hits` 与 `active` 存进 `rowMenuRestore`；`Esc` 调
     `closeRowMenu(true)` 恢复列表与选中行；点菜单外只关菜单不恢复（`closeRowMenu(false)`）。
   - 已关闭窗口：`commands.rs` 的 `HitPayload::FocusWindow` 分支按 hwnd 重新取窗口信息，
     取不到就返回「该窗口已关闭或已不可见」（现有回归测试覆盖）。
   - `crates/core/src/actions.rs` 单测 `execute_recheck_covers_missing_stale_disabled_and_denied`
     的 `StaleTarget` 分支（`target_ok=false` → 「目标已失效」）；
     `crates/app/src/actions.rs` 单测 `recheck_reports_unknown_action_and_stale_target` 同栈验证。
3. 重复 ID 拒绝注册，停用或撤权后旧菜单无法执行插件动作：
   - `duplicate_id_is_rejected_builtin_and_plugin_alike`（内置与插件同名、插件之间同名都报
     `RegisterError::Duplicate`，消息含「重复」）、`id_format_and_targets_are_validated`。
   - 停用：`execute_recheck_covers_missing_stale_disabled_and_denied` 的 `PluginDisabled` 分支；
     宿主侧 `registry_of` 也跳过 `!d.usable()` 的插件（停用 / 平台不匹配 / 版本不兼容）。
   - 撤权：`check_execute` 的 `Denied` 分支 + `recheck` 用 `plugins::grants` 同一个 `verdict`；
     `manifest_actions_are_pure_data_and_carry_permission` 确认清单动作带 `permission`。
   - 只读清单不运行插件：`ActionRegistry::from_manifest` 是纯函数（测试直接用 JSON 调它）。
4. 回归与端到端（PowerShell 脚本实跑）：
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-core actions"`：9 passed；
     `test -p efto-app --lib actions`：4 passed。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：app 185 / core 357 / jsrt 60，0 failed。
   - `node scripts/check-frontend.js`、`node scripts/check-i18n.js`（693 keys）、`node --check frontend/app.js` 通过。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1`：`ALL CHECKS PASSED`。
   - 未验证：真实 GUI 下文件 / 窗口行的菜单展开与 Esc 恢复（需真 WebView2 手测）；
     插件声明的动作在真实插件上点选（本轮用单测与纯数据解析覆盖）；未在 macOS 复跑。

经 PowerShell 脚本跑适用测试和 scripts/verify.ps1，未验完不得标为 done。

## 开放问题

内置先行，插件接入依赖上下文和权限规格。审批时可指定其他方案。
