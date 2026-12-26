# 多显示器定位与焦点恢复

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P1
- **相关**: [路线图分派索引](../todo.md) 第 6 项，前置编号 无，[架构](../architecture.md)

## 背景与问题

多屏混合缩放下需要可预测的唤起位置和取消行为。

## 目标与非目标

只调整启动器主窗口，不改变截图、贴图及独立插件窗口。

## 行为约定

1. 设置提供沿用现状、跟随指针、跟随前台窗口、固定显示器。唤起前记录前台窗口和目标屏。
2. 按目标屏工作区及 DPI 换算并限制窗口边界，固定屏失联临时回退主屏，重新连接后恢复偏好。

## 边界与失败态

仅主动取消且焦点仍属启动器时尝试恢复原窗口。用户主动切走、原窗口失效或成功启动应用时不抢焦点。

## 涉及文件

- `crates/core/src/placement.rs`（**新建**：`MonitorPlacement` / `Monitor` / `physical_size` /
  `clamp_into_work_area` / `pick_monitor` / `compute_placement` / `should_restore_focus`，8 个单测）
- `crates/core/src/lib.rs`（导出 `placement`）
- `crates/core/src/config.rs`（`monitor_placement` / `fixed_monitor` / `restore_focus_on_cancel`
  与 `normalize_monitor_placement`）
- `crates/app/src/mainplacement.rs`（**新建**：`collect_monitors` / `cursor_pos` / `foreground_target` /
  `plan_main_placement` / `apply_placement` / `maybe_restore_focus`，2 个单测）
- `crates/app/src/windows.rs`（`show_main` 唤起前记录前台并定位；`hide_main_with` 按动作来源恢复焦点；
  `hide_main_cancelled`；`toggle_main` 再按热键算取消；2 个源码守卫测试）
- `crates/app/src/winproc.rs`（`window_rect` / `info_by_pid`）
- `crates/app/src/commands.rs`（`cancel_main` 命令；`SettingsPatch` 三个字段）
- `crates/app/src/lib.rs`（注册 `cancel_main`、模块声明）
- `frontend/app.js`（Esc 隐藏改调 `cancel_main`）
- `frontend/settings.html` / `frontend/settings.js`（启动器分组：显示器下拉 + 固定屏编号 + 恢复焦点开关）
- `frontend/locales/{zh-CN,en-US}.json`（9 个新 key）
- `docs/architecture.md`、`docs/help.{zh-CN,en-US}.md`、`docs/macos-parity-todo.md`、`docs/todo.md`、`docs/verification.md`

## 验收标准

1. 双屏 100%/150% 含负坐标，逐种模式唤起均可直接输入且不越界。
2. 拔插固定屏可回退并恢复，单屏沿用原布局。
3. Esc 返回原应用，点击第三方窗口或启动新应用后焦点不被抢回。

## 验证

1. 双屏 100%/150% 含负坐标，逐种模式唤起均可直接输入且不越界：
   - `crates/core/src/placement.rs` 单测：`each_mode_picks_expected_monitor`（主屏 1920×1080@100% + 左副屏 2560×1440@150% 于 x=-2560；`pointer`/`foreground` 在各屏，副屏按 150% 算 780×480 居中 `-2560+(2560-780)/2`；`current` 返回 None 不动）、`physical_size_scales_with_dpi`（1.0→520×320、1.5→780×480）、`clamp_centers_in_work_area_and_never_leaves_it`（负坐标副屏结果仍在工作区内；窗口大于工作区时左上对齐）、`placement_never_overflows_on_extreme_coordinates`（-100000 偏移不溢出）。
   - 界面可输入：窗口只在唤起时 `set_position`，随后 `w.show()` + `set_focus()`，输入框聚焦逻辑未改（`focusInput`），窗口位置不遮挡输入（居中在工作区内）。
2. 拔插固定屏可回退并恢复，单屏沿用原布局：
   - `fixed_monitor_falls_back_to_primary_and_returns_when_back`（编号 1 命中；只剩主屏时 `monitor_index 0` 且 `fell_back=true`；只余副屏时取第一块；重新连接后回到编号 1 且 `fell_back=false`）。
   - `single_screen_behaves_like_current`（单屏 pointer/foreground 结果与居中一致）。
   - `mainplacement::tests::fixed_mode_helper_matches_setting`。
3. Esc 返回原应用，点击第三方窗口或启动新应用后焦点不被抢回：
   - `focus_restores_only_on_cancelled_with_our_focus_and_known_target`（Cancelled+焦点仍属我们+有目标 pid → true；Other/Launched/焦点不在/无目标 → false）。
   - `crates/app/src/windows.rs` 源码守卫 `hide_main_with_only_restores_focus_on_cancel`（按 `FocusAction::Cancelled` 判定，且 `maybe_restore_focus` 在 `w.hide()` 之后）、`hide_main_notifies_page_before_hiding`（`main:hide` 在隐藏之前，已改指 `hide_main_with`）。
   - `mainplacement::tests::restore_focus_never_attempts_without_target_pid`。
4. 回归与端到端（PowerShell 脚本实跑）：
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-core placement"`：8 passed；`test -p efto-app --lib mainplacement`：2 passed；`test -p efto-app --lib windows`：7 passed。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：app 167 / core 326 / jsrt 59，0 failed。
   - `node scripts/check-frontend.js`、`node scripts/check-i18n.js`（668 keys，2 languages）、`node --check frontend/{app,settings}.js` 通过。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1`：`ALL CHECKS PASSED`。
   - 未验证：真实双屏 100%/150% 下的唤起位置与焦点恢复（需真 GUI 与多显示器环境手测）；未在 macOS 复跑。

经 PowerShell 脚本跑适用测试和 scripts/verify.ps1，未验完不得标为 done。

## 开放问题

默认沿用现状，避免升级改变已有习惯。审批时可指定其他方案。
