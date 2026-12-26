# 主窗口多显示器定位与焦点恢复（第 6 项）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-monitor-focus.md`、`docs/architecture.md`（主窗口多显示器定位与焦点恢复）、`docs/verification.md`（主窗口多显示器定位与焦点恢复）

## 做了什么

- `crates/core/src/placement.rs`（新建）：`MonitorPlacement`（current/pointer/foreground/fixed）、
  `Monitor`（矩形 + 工作区 + scale + primary）、`physical_size`、`clamp_into_work_area`、
  `pick_monitor`、`compute_placement`、`should_restore_focus` / `FocusAction`。8 个单测。
- `crates/core/src/config.rs`：`monitor_placement` / `fixed_monitor` / `restore_focus_on_cancel`
  （默认 current / 0 / true）+ `normalize_monitor_placement`（非法值回落、编号限 0..15）。
- `crates/app/src/mainplacement.rs`（新建）：`collect_monitors`（tauri Monitor → core 几何，
  用 primary_monitor 位置匹配主屏）、`cursor_pos`、`foreground_target`、`plan_main_placement`、
  `apply_placement`（固定屏回退记日志）、`maybe_restore_focus`。
- `crates/app/src/windows.rs`：`show_main` 显示前记录前台 pid 与中心点并定位；
  `hide_main_with(app, action)` 统一隐藏路径（`main:hide` 仍先推）、按动作来源决定是否恢复焦点；
  `hide_main_cancelled`；`toggle_main` 再按热键算取消；`FOCUS_TARGET_PID` 记录。
- `crates/app/src/winproc.rs`：`window_rect`（IsWindow + !IsIconic + GetWindowRect）、`info_by_pid`。
- `crates/app/src/commands.rs`：`cancel_main` 命令；`SettingsPatch` 三个字段。
- 前端：Esc 隐藏改调 `cancel_main`；设置页启动器分组加显示器下拉 + 固定屏编号 + 恢复焦点开关；
  9 个词典 key。

## 坑

- `hide_main` 原来同时是「失焦隐藏 / 启动条目 / Esc」三种路径，无法区分是否主动取消。
  抽出 `hide_main_with(app, action)`，`FocusAction` 由三个调用方显式传；旧测试
  `hide_main_notifies_page_before_hiding` 用 `split("pub fn hide_main(")` 定位函数体，
  函数体改到 `hide_main_with` 后必须同步改指（否则守卫假通过）。
- "焦点是否仍属启动器"必须在**隐藏之前**取：`is_focused()` 在 `hide()` 之后必然为 false，
  放在 `run_on_main_thread` 闭包里取会把所有取消都判成不恢复。
- `Monitor` 结构不能 derive `Eq`（含 `f64` scale），只 derive `PartialEq`。
- `placement` 模块在 config 里用时需要显式 `use crate::placement::MonitorPlacement;`。

## 验证

- `cargo test -p efto-core placement`：8 passed；`cargo test -p efto-app --lib mainplacement`：2 passed；
  `cargo test -p efto-app --lib windows`：7 passed。
- `cargo test --workspace`：app 167 / core 326 / jsrt 59，0 failed。
- `scripts/verify.ps1` ALL CHECKS PASSED；`check-frontend`、`check-i18n`（668 keys）通过。

## 未验证

- 真实双屏 100%/150% 混合缩放的唤起位置与可输入性（需真实多显示器）。
- 真实 GUI 焦点恢复（Esc 后前台回到原应用）与失焦不抢焦点。
- macOS 多屏手测。
