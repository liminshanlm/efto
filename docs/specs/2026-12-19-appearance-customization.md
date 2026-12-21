# 主题与外观自定义

- **Date**: 2026-12-19
- **Status**: approved（代码已落地；GUI 手测与 verify.ps1 待补，验收齐后改 done）
- **优先级**: P2
- **相关**: `docs/todo.md` §3 #6、`frontend/theme.js`、`frontend/style.css`、`crates/core/src/config.rs`

## 背景与问题

现在只有 `theme` 三档模式（跟随系统 / 深色 / 浅色），颜色、透明度、字号都写死在各页面的 CSS 里：
`style.css` 的 `--bg` alpha 固定 0.9，`--accent` 系列固定蓝，字号以像素写死在各处。
用户每天高频对着搜索框，个性化诉求无法满足；`docs/todo.md` 里「主题与外观自定义」是
Alfred 对标清单中唯一剩下的 P2。

本次只做三个参数，不做主题包、不做自定义 CSS、不做导入导出。

## 目标与非目标

**目标**：设置页新增「外观」分组，提供强调色、面板不透明度、界面缩放三个设置项；改完立即
生效并持久化，所有内置窗口（搜索框、设置、剪贴板、预览、截图、帮助等）套用同一套参数。

**非目标**：不做主题 JSON 导入导出；不做背景图 / 毛玻璃；不做字体族选择；不做插件窗口的
样式注入（插件保持自身样式）；不做逐窗口单独设置。

## 行为约定

1. 设置新增三个字段（`settings.json`）：
   - `appearance.accent_color`：`#rrggbb`，空表示使用内置强调色。
   - `appearance.panel_opacity`：整数 60–100（百分比），默认 90。
   - `appearance.ui_scale`：100 / 110 / 120，默认 100。
2. 解析规则沿用 `theme.js`：`<head>` 内同步脚本先读本地缓存打上属性避免首帧闪烁，随后
   调 `invoke('appearance_settings')` 与磁盘对齐。
3. 强调色由基色派生 `--accent` / `--accent-rgb` / `--accent-strong` / `--accent-hover` 四个
   变量，深色与浅色主题各算一套；`--bg` 的 alpha 替换为 `panel_opacity`（仅搜索框主面板）；
   `ui_scale` 写根元素 `html` 的 CSS `zoom`，截图/取色器/钉图/长图控制/便签等叠加窗口不缩放。
4. 设置页选择器：强调色为 `#rrggbb` 输入框 +「默认」按钮；透明度用滑块；缩放用三档分段按钮。
   任一改动走现有 `set_settings`，后端保存后广播 `settings:appearance`，已打开的窗口即时重画。
5. 不修改 `theme` 字段与现有三档模式的语义；外观参数与明暗模式正交。
6. 不透明度只作用于搜索框主面板：其余内置窗口带原生边框且不透明，CSS 改 alpha 不会透出桌面（2026-12-19 与用户确认）。

## 边界与失败态

- 强调色只接受 `#rrggbb`，非法值在保存时回退为空（即默认色），不静默写入 `settings.json`。
- `panel_opacity` 越界按 60–100 钳制，非数字回退 90；`ui_scale` 只接受 100/110/120，其他回退 100。
- 不自动做对比度校正；设置页色块旁给出可读性提示文字。
- `ui_scale=120` 时 520px 宽搜索框不得出现横向滚动条。
- 插件窗口不受此配置影响。

## 涉及文件

- `crates/core/src/config.rs`（`Appearance` 结构、默认值、`normalize_appearance` 与单测）
- `crates/app/src/commands.rs`（`appearance_settings` 命令、`set_settings` 的变更判定与广播）
- `crates/app/src/lib.rs`（命令注册）
- `frontend/theme.js`（读取并应用三个参数）
- `frontend/settings.html` / `settings.js` / `settings.css`（外观分组控件）
- `frontend/style.css`（变量改为可覆盖形式）
- `docs/help.zh-CN.md` / `docs/help.en-US.md`（设置项说明）
- `docs/macos-parity-todo.md`（追加同步行）

## 验收标准

1. 设置页可设置强调色、透明度、缩放；改完当前窗口立即生效，重启后保持。
2. 其它已打开的内置窗口通过广播即时跟随（如剪贴板窗口在改变强调色后切换主色）。
3. `settings.json` 中非法强调色/越界透明度/未知缩放在保存后被规范化，不落脏值。
4. 120% 缩放下搜索框无横向滚动，结果行可正常选择与回车。
5. 明暗模式与外观参数互不影响：切到浅色后自定义强调色仍按浅色色系派生。
6. 插件窗口样式不受影响。

## 验证

- `cargo test -p efto-core config::`：27 passed，含 `appearance_normalizes_invalid_values`、
  `appearance_missing_fields_use_defaults`。
- `scripts/cargo.ps1 -Cmd "build -p efto-app"` 通过；`cargo test -p efto-app` 149 passed（1 ignored）。
- `node scripts/check-i18n.js`（640 keys）、`node scripts/check-frontend.js`、`node --check frontend/{theme,settings}.js` 通过。
- 无头 Edge（file:// 页面 + mock IPC）核对：`data-theme=dark`、自定义 `#ff8800` 时根元素
  `--accent=#ff8800`、`--accent-rgb=255, 136, 0`、`--accent-strong=#ffa640`、
  `--accent-hover=#ffae52`、`--bg=rgba(17, 19, 26, 0.7)`、`zoom: 1.1`。
- 未做：`scripts/verify.ps1`；GUI 手测（切换三项、明暗切换、重启持久化、120% 窄窗不溢出）。

## 开放问题

1. 透明度是否要分「主面板」与「其它窗口」两档？已定：不分，只对搜索框主面板生效。
2. 缩放是否限制档位（100/110/120）还是允许任意百分比？已定：三档，避免布局在极端值下
   破版。
3. 强调色是否提供预设色板？已定：`#rrggbb` 输入框 +「默认」，不做预设色板。
