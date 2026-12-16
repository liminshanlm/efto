# 钉图窗口滚轮缩放与透明度

- **Date**: 2026-12-16
- **Status**: done
- **相关**: `docs/specs/2026-12-16-pin-window-zoom-opacity.md`、
  `crates/app/src/commands.rs`、`frontend/pin.{html,js}`、`docs/architecture.md`

## 为什么这么改

钉图原来只能一次性显示或靠 CSS transform 缩放（会模糊/裁切）；改为宿主同步改物理窗口尺寸，
并用 CSS opacity 做透视底层的透明度调节。

## 关键做法

- `commands.rs`：`pin_window_size(w, h, scale)` 把原图物理像素 × zoom（zoom 夹 0.3–4，0.1 对齐，
  最小 16×16）；`validate_pin_scale` 拒绝 NaN/≤0；`pin_zoom(id, scale)` 同步改窗口宽高，
  左上角不动并在超出当前显示器工作区时往左上夹紧；窗口已关闭时返回错误（迟到调用不产生可见错误）。
- 前端 `pin.js`：滚轮缩放（0.1 步长）、`+`/`-`/`0` 键盘等价；`Ctrl+滚轮` 或 `Ctrl+↑/↓` 把根元素
  透明度在 0.2–1.0 间调淡；窗口 `transparent(true)` 透出底下真实界面；缩放与透明度都是会话态。
- 后续接入 i18n 词典（`pinw.*` / `pin.*`）。

## 验证程度

- `cargo test --workspace` 通过，含 `pin_window_size_clamps_and_aligns`
  （0.3/1.0/4.0、越界夹紧、1.26→1.3、极小图 ≥16×16、`validate_pin_scale` 非法值）。
- `node --check frontend/pin.js`、`check-i18n.js` 通过。
- **未验证**：真机 GUI 滚轮缩放尺寸同步、透明度观感、键盘等价、关窗清理与迟到调用。
