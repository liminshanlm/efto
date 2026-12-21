# 主题与外观自定义（强调色 / 主面板不透明度 / 界面缩放）

- **Date**: 2026-12-19
- **Status**: done
- **相关**: `docs/specs/2026-12-19-appearance-customization.md`、`frontend/theme.js`、`crates/core/src/config.rs`

## 改了什么

- `crates/core/src/config.rs`：新增 `Appearance { accent_color, panel_opacity, ui_scale }` 与
  `Settings::normalize_appearance`（非法色清空、透明度夹 60–100、缩放只认 100/110/120），
  加载与保存都走一遍；单测覆盖默认值、越界与缺失字段。
- `crates/app/src/commands.rs` / `lib.rs`：新增 `appearance_settings` 命令；`set_settings` 增加
  `appearance` 补丁，变更时广播 `settings:appearance`。
- `frontend/theme.js`：启动时读缓存 + 调 `appearance_settings` 对齐；强调色派生
  `--accent/--accent-strong/--accent-hover/--accent-rgb`（深浅两套）；`--bg` alpha 只改搜索框主面板；
  `ui_scale` 写 `html` 的 `zoom`，截图/取色器/钉图/长图控制/便签等叠加页不缩放。
- 各页面 CSS：把写死的 `rgba(120,162,255,…)` / `rgba(59,111,224,…)` 换成
  `rgba(var(--accent-rgb), …)`，并补 `--accent-rgb` 令牌。
- `frontend/settings.{html,js}` + `locales/*`：外观分组三个控件（强调色输入框 +「默认」、透明度滑块、缩放三档），改动即时生效，不依赖底部保存。
- `docs/help.{zh-CN,en-US}.md`、`docs/macos-parity-todo.md` 同步。

## 踩到的坑

- 除搜索框外，其余内置窗口带原生边框且不透明，CSS 改 alpha 不会透出桌面；已与用户确认只对主面板生效。
- `mix()` 原本按标量算亮度，目标色是数组会得到 NaN；已改成按通道混合。
- `.settings.html` 的外观控件不要用 `class="btn small"`——设置页没有 `.small` 类，已改回 `.btn`。

## 验证

- `cargo test -p efto-core config::` 27 passed；`cargo test -p efto-app` 149 passed（1 ignored）。
- `node scripts/check-i18n.js`、`node scripts/check-frontend.js`、`node --check` 通过。
- 无头 Edge + mock IPC：自定义 `#ff8800`、70%、110% 时根元素变量与 `zoom` 符合预期。
- 待补：`scripts/verify.ps1` 与真 GUI 手测。
