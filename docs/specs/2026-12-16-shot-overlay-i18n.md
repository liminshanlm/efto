# 截图覆盖层 / 取色器 / 钉图窗口的界面文案走词典

- **Date**: 2026-12-16
- **Status**: done
- **优先级**: P0
- **相关**: `frontend/screenshot.{html,js}`、`frontend/color-picker.{html,js}`、`frontend/pin.{html,js}`、
  `frontend/i18n.js`、`scripts/check-i18n.js`、`docs/specs/2026-12-16-pin-window-zoom-opacity.md`

## 背景与问题

设置页、搜索框、帮助页都已走 `frontend/locales/*.json` 词典，但三个"覆盖层/浮窗"页面是硬编码中文：

- `frontend/screenshot.html` 的提示条、8 个工具按钮 `title`、长图提示全部是写死的中文
  （`frontend/screenshot.html:164`、`:166-189`），且页面**没有**引入 `i18n.js`。
- `frontend/screenshot.js` 里 `showError('请先拖拽选择一块区域')`、`hint.textContent = '拖动滚动条滚动页面 …'`
  （`frontend/screenshot.js:472`、`:508`、`:512`、`:535`、`:554`、`:919`）同样是字面量。
- `frontend/color-picker.html:6` 的 `<title>efto 颜色提取器</title>`、`:118` 的提示条，以及
  `frontend/color-picker.js` 的错误文案，同样写死。
- `frontend/pin.html:6` 的 `<title>efto 钉图</title>`、`frontend/pin.js:24` 的"钉图参数缺失"、
  `:34` 的"读取钉图失败："，同样写死。

结果是：界面切成 en-US 后，截图、取色、钉图三个窗口仍然全中文，与其它页面不一致。这不是"缺几个翻译"，
而是这几页从未接入统一的词典与守卫——`scripts/check-i18n.js` 的 `htmlFiles`（`:57`）只扫
`index.html / settings.html / help.html`，`jsFiles`（`:69`）只扫 `app.js / settings.js`，
所以这三页的硬编码从来没被检查过。

## 目标与非目标

目标：

1. 截图覆盖层（含长图态所有提示）、颜色提取器覆盖层、钉图窗口的**全部**用户可见文案改走
   `frontend/locales/{zh-CN,en-US}.json`，语言跟随 `settings.language`（与设置页同一判据）。
2. `check-i18n.js` 把这三页（HTML + JS）纳入扫描，使"新加一句中文而不进词典"直接门禁失败。
3. 词典尚未加载完成时不显示任何文案，避免英文界面下先闪一行中文。

非目标（本次不做）：

- 不改任何交互行为、布局、配色、按钮顺序。
- 不改插件窗口（`plugins/*` 自带文案，属插件自己的多语言）。
- 不做第三种语言；不动的繁体/日文等（仓库词典只有 zh-CN / en-US）。
- 不给钉图加新能力（缩放/透明度见 `2026-12-16-pin-window-zoom-opacity.md`）。

## 行为约定

1. 三个页面都在 `<head>` 里按 `theme.js` → `i18n.js` 的顺序引入（与 `settings.html:7-8` 一致），
   `<html lang>` 由 `i18n.js` 的 `start()` 覆写。
2. 每处文案的归属：
   - 截图覆盖层：`shot.*` 前缀。工具按钮 title 用 `shot.tool.<tool>`，形如 `矩形 ({n})`，按钮上的
     快捷键数字由 `tf('shot.tool.' + tool, { n: idx })` 在 i18n ready 之后写入——静态 HTML 里
     只留空的 `data-i18n-title` 键名，避免出现"英文界面 + 中文括号里的数字"混排。
     `shot.tool.` 这个动态前缀登记进 `check-i18n.js` 的 `DYNAMIC_PREFIXES`（现有只登记了 `main.group.`）。
   - 颜色提取器：`picker.*` 前缀。
   - 钉图：`pinw.*` 前缀。用 `pinw` 而不是 `pin`，避免与既有 `settings.tool.*`、`main.*` 之外可能
     新增的 `pin.*`（钉图管理类文案）撞名。
3. 三页 `<title>` 也走词典（`<title data-i18n="shot.title">efto 截图</title>` 这种写法，
   `i18n.js` 的 `apply()` 用 `textContent` 覆写，对 `<title>` 有效）。这样 `check-i18n.js` 把这三页
   纳入扫描后，`<title>` 里的中文才不是漏网的例外。
4. 首帧不闪文案：`#hint` 初始带 `hidden`，`i18n.js` 的 `ready` 落定后由页面脚本填文案并去掉
   `hidden`。同理，工具按钮的 `title` 在 ready 之前保持空字符串（空 title 不弹提示，不闪中文）。
5. JS 里的动态文案（错误提示、长图进度、已拼接行数标签）统一走 `window.eftoI18n.tf(...)`，
   带变量的用 `{n}` / `{px}` 占位符，词典两份必须占位符一致（`check-i18n.js` 第 2 条已守）。
6. 语言切换不需要热更新：这三页都是用完即关的临时窗口，下次打开自然读到新语言。

## 边界与失败态

| 场景 | 表现 |
| --- | --- |
| 词典加载失败（`fetch` 400/断链） | `i18n.js` 已回落 `zh-CN` 兜底词典；两首都失败时显示 key 名（现有行为），不显示空白 |
| `ui_language` 调用失败 | `i18n.js` 回落到 `zh-CN`；覆盖层照常可用 |
| i18n 未就绪时用户已开始拖选 | 选区、遮罩、标注照常工作；提示条仍隐藏，不出现中文 |
| 英文文案比中文长（工具 title、提示条） | 提示条是单行胶囊、有 `max-width` 约束，超长省略；不改布局结构 |
| 语言包缺 key | `t()` 打到 `console.warn` 并回落兜底词典；门禁 `check-i18n.js` 已把缺 key 变成失败 |

## 涉及文件

- `frontend/screenshot.html`（引 `theme.js`/`i18n.js`、`data-i18n` / `data-i18n-title`、`#hint` 初始 hidden）
- `frontend/screenshot.js`（`applyI18n()`：静态属性填文案 + 工具 title 循环；错误/长图文案改 `tf`）
- `frontend/color-picker.html` / `color-picker.js`（同上）
- `frontend/pin.html` / `pin.js`（同上）
- `frontend/locales/zh-CN.json` / `en-US.json`（新增 `shot.*` / `picker.*` / `pinw.*` 键）
- `scripts/check-i18n.js`（`htmlFiles` 加三页、`jsFiles` 加三份 JS、`DYNAMIC_PREFIXES` 加 `shot.tool.`）
- `docs/architecture.md`（截图一节补一句：覆盖层文案走同一词典）
- `docs/macos-parity-todo.md`（同一份前端，登记"已具备，待 mac 手测"）
- `.agents/notes/implemented/feature/2026-12-16-shot-overlay-i18n.md`

## 验收标准

1. 语言设为 en-US 后打开截图：提示条、8 个工具按钮的悬浮提示、长图提示、错误提示全部为英文，
   页面里不出现任何中文字符。
2. 语言设为 en-US 后打开颜色提取器与任意钉图窗口：标题、提示条、错误提示全部为英文。
3. 语言为 zh-CN 时上述文案与改动前逐字一致（不因接入词典而改中文措辞）。
4. 英文界面下打开覆盖层，页面加载到 i18n ready 之间不出现中文闪烁（首帧提示条不可见）。
5. `node scripts/check-i18n.js` 通过，且两语言 key 数一致；故意在 `screenshot.html` 加一句裸中文
   会让该脚本以非零退出（守卫真的在守这三页）。
6. `node --check frontend/screenshot.js`、`node --check frontend/color-picker.js`、
   `node --check frontend/pin.js`、`node scripts/check-frontend.js` 全部通过。
7. 截图/取色/钉图的既有交互（框选、标注、复制、保存、钉图关闭）不受影响。

## 验证

实现后按本表逐条填证据；未填证据的条目视为未完成。

| # | 验收标准 | 证据 |
| --- | --- | --- |
| 1 | en-US 下截图覆盖层无中文 | 静态：`check-i18n.js` 扫描 `screenshot.html/js` 且 `en-US.json` 615 keys 与中文一致；**未做真机 GUI 英文截图** |
| 2 | en-US 下取色器与钉图无中文 | 静态：`check-i18n.js` 已含 `color-picker` / `pin` 的 HTML 与 JS，`pinw.*`/`picker.*`/`pin.*` 英文键齐；**未做真机 GUI 英文截图** |
| 3 | zh-CN 文案与改动前逐字一致 | **未做前后截图对照**；词典中文键保持原措辞，`check-i18n.js` 两份词典 key 一致 |
| 4 | 无中文闪烁 | **未做连续抓帧**；三页首帧隐藏提示的实现已落地，待真机确认 |
| 5 | i18n 门禁覆盖三页并生效 | `node scripts/check-i18n.js` 通过（615 keys）；临时副本向 `screenshot.html` 注入 `<div>裸中文注入测试</div>` 后退出码 1，报 `screenshot.html:232 有未走词典的中文: 裸中文注入测试` |
| 6 | 前端静态检查全过 | `node --check frontend/{screenshot,color-picker,pin,long-controls}.js`、`node scripts/check-frontend.js` 全通过 |
| 7 | 既有交互不回归 | **未做真机 GUI 回归** |

## 开放问题

| # | 问题 | 结论 | 理由 |
| --- | --- | --- | --- |
| 1 | 工具 title 里的快捷键数字怎么办 | 键名带 `{n}`，ready 后用 `tf` 写入 | 静态 `data-i18n-title` 不支持占位符；数字写死会在英文界面出现中文括号 |
| 2 | 钉图前缀用 `pin` 还是 `pinw` | `pinw` | 与将来的钉图管理类文案（`pin.*`）分开，避免命名空间混淆 |
| 3 | 是否顺手把 `note.html` 也接入 | 不做 | 本次范围是截图链路三页；便签另开 |
| 4 | 语言切换时是否热更新已打开的覆盖层 | 不做 | 三页都是短生命周期窗口，下次打开自然生效 |
