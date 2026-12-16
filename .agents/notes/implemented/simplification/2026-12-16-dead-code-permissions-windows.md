# 清理 permissions.rs / windows.rs 的 never-used 告警

- **Date**: 2026-12-16
- **Status**: done
- **相关**: `crates/app/src/permissions.rs`、`crates/app/src/windows.rs`、`docs/verification.md`

## 根因

四个符号只在 macOS 分支被引用，但定义本身没加平台门，Windows 编译期就成了死代码：

- `permissions::request_screen_recording_once` / `REGRANT_HINT`：调用点全部在
  `#[cfg(target_os = "macos")]` 的截图捕获、窗口平铺与 macOS 剪贴板实现里；
  跨平台的 `request_screen_recording`（设置页命令用）不受影响。
- `windows::main_state` / `main_on_screen`：唯一调用点 `capture_after_hiding_main`
  在 `#[cfg(target_os = "macos")]` 块内，`#[cfg(not(target_os = "macos"))]` 那份占位实现永远没人调。

## 改法

- `request_screen_recording_once`、`REGRANT_HINT` 加 `#[cfg(target_os = "macos")]`：
  Windows 根本不需要这两个符号，不再编译，也不改变 macOS 行为。
- 删除 `windows.rs` 里 `main_state` / `main_on_screen` 的 `#[cfg(not(target_os = "macos"))]`
  占位实现；macOS 版本保留。将来非 macOS 真要用，编译器会直接报缺符号，而不是悄悄拿到
  `is_visible()` 的近似值。

## 验证

- `pwsh -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-app --lib"`
  → 149 passed / 1 ignored，**0 条编译告警**（此前 4 条 never used）。
- macOS 侧未在本机编译；改动只是给 macOS 专用符号补平台门、删无人调用的非 macOS 占位，
  macOS 分支的调用点与实现均未改动。
