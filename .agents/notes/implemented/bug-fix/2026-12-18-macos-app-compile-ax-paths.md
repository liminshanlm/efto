# 修复：macOS 上 efto-app 的 6 个编译错误（ax 路径与虚拟桌面尺寸类型）

- **Date**: 2026-12-18
- **Status**: done
- **相关**: `crates/app/src/detect.rs`、`crates/app/src/scroll.rs`、`crates/app/src/screenshot.rs`、`crates/app/src/tile.rs`（`tile::ax`）

## 现象

macOS 下 `cargo check -p efto-app --tests` 报 6 个错误（Windows 侧不受影响，`#[cfg(target_os = "macos")]` 门控）：

```
error[E0433]: cannot find `ax` in the crate root   --> detect.rs:603, 634
error[E0433]: cannot find `ax` in the crate root   --> scroll.rs:44, 187
error[E0308]: mismatched types                     --> screenshot.rs:948, 949
```

## 根因

1. `ax.rs` 是 `tile` 的子模块（`tile.rs` 里 `#[cfg(target_os = "macos")] #[path = "ax.rs"] pub(crate) mod ax;`），
   但 `detect.rs` 与 `scroll.rs` 的 macOS 代码路径写成了 `crate::ax::*`，应为 `crate::tile::ax::*`。
2. `screenshot.rs::virtual_desktop_rect` 的 macOS 实现签名返回 `(i32, i32, i32, i32)`，宽高两项却按
   `as u32` 构造（把 point 尺寸换算成物理像素），与 Windows 实现口径不一致。
3. 同一函数改完类型后，`scroll.rs::platform_target_at` 里 `r.width <= 0.0` 的浮点比较随
   `AXRect` 字段变成 `i32`（`tile::Rect`），需改为整数比较。

## 修法

- `detect.rs` 2 处、`scroll.rs` 2 处：`crate::ax::` → `crate::tile::ax::`。
- `screenshot.rs` 2 处：`as u32` → `as i32`，与函数签名及其他平台实现一致。
- `scroll.rs` 1 处：`r.width <= 0.0 || r.height <= 0.0` → `r.width <= 0 || r.height <= 0`。

## 验证

- `bash scripts/cargo.sh "check -p efto-app --tests"`：通过（exit 0）。
- `bash scripts/cargo.sh "test -p efto-app"`：180 passed，0 failed，2 ignored。
- 本次改动仅涉及 `#[cfg(target_os = "macos")]` 门控代码，Windows 编译路径不变。
