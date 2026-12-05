# Markdown 插件：文档模式随窗口重排 + 侧边悬浮目录

- **Date**: 2026-12-05
- **Status**: done
- **优先级**: P1
- **相关**: `plugins/markdown`（`index.html` / `style.css` / `ui.js` / `render.js`）、
  `docs/verification.md`、`docs/help.zh-CN.md`、`docs/macos-parity-todo.md`

## 背景与问题

两个来自实机截图的问题：

1. **文档模式不随窗口重排。** `.paper` 用固定 `max-width: 780px` + `padding: 52px 60px`，
   表格、行内代码、长链接、`<pre>` 都不允许断行。窗口收窄后版心被挤到极窄而内边距不变，
   长内容撑出横向滚动条，正文看起来"排版没跟着窗口变"。
2. **没有文档目录。** 长文档只能靠滚动找章节。期望在文档边缘有一个小图标，
   鼠标移上去展开目录结构，点条目跳到对应章节。

## 目标与非目标

目标：

- 文档模式（以及编辑模式右侧的预览栏）在 420px–2560px 的窗口宽度内，正文随窗口宽度
  重排，不出现横向滚动条；宽窗时版心按比例加宽，1400px 封顶。
- 文档边缘提供一个只在有标题时出现的目录图标，悬停展开目录，点击条目滚动到对应标题。

非目标：

- 不引入 Markdown 的额外语法（不动 `render.js` 的解析规则）。
- 不改导出 HTML 与打印的排版规则（导出件在浏览器里自带滚动，属于另一套样式）。
- 不做目录的滚动高亮（scrollspy）、折叠、搜索；只做"列出来 + 跳过去"。
- 不改宿主（`crates/app`）：全是插件前端。

## 行为约定

### 一、重排

1. 版心宽度：`.paper` 宽 `92%`、`max-width: 1400px`——窄窗时占可用宽度九成，宽窗/全屏时
   一路加宽到 1400px 封顶；内边距用 `clamp()`（左右不小于 20px、上限 72px），
   `.preview-wrap` 的外层内边距同样 `clamp()`。
2. 窗口窄于版心时，版心取可用宽度，**不出现横向滚动条**：段落、列表、引用、标题
   一律 `overflow-wrap: anywhere`。
3. 长链接、行内代码、纯长英文串在任意位置断行，不再溢出。
4. 代码块：`<pre>` 仍保留原有底纹与圆角，但 `white-space: pre-wrap; overflow-wrap: anywhere`，
   超长行在窗口内折行，不出现横向滚动条。
5. 表格：`width: 100%` + 单元格 `word-break: break-word`，窄窗口下单元格内文字折行，
   单行变高，不横向溢出。列宽按内容自动分配（`table-layout: auto`）。
6. 图片保持 `max-width: 100%`，高度自适应。
7. 编辑模式（split）右侧预览套用同一套规则；左侧 textarea 行为不变。
8. 源码模式只有 textarea，不受影响。

### 二、目录

9. 图标位置：**贴在文档（`.paper`）右边缘上**、垂直居中，一个 32×32 的图标按钮——
   按钮右半边在文档留白里、左半边压住版心边线，宽度方向的一半伸出卡片边缘。
   位置由 `layoutToc()` 按「预览栏右边界 − 文档右边界 − 16px」实时算出，窗口缩放、
   split 分栏、版心变宽都要重算（`resize` 事件 + `ResizeObserver`）。悬浮在内容之上，
   不占版心宽度。仅预览可见时出现——文档模式、编辑模式的右栏都显示，源码模式不显示。
10. 显示条件：当前渲染结果里存在至少一个 `h1`–`h4`。没有标题（含空文档、空状态页）时不显示图标。
11. 展开：鼠标移入图标即展开目录面板；移出图标与面板区域后收起。点击图标也能展开/收起，
    键盘可聚焦（`Tab` 到达后 `Enter` 展开）。`Esc` 收起。
12. 面板内容：按文档中出现顺序列出 `h1`–`h4`，层级用缩进体现（h1 顶格，h2/h3/h4 每级 +12px）。
    条目标题取渲染后的纯文本；过长单行省略显示，悬停显示全文 `title`。
13. 跳转：点击条目，预览栏滚动到该标题（标题顶边距预览栏顶部约 12px），焦点不抢走 textarea。
14. 目录随内容更新：切换模式、重新渲染（编辑模式下输入触发的防抖渲染、重新加载文件、
    打开新文件）后重建；重建时若目录已展开且结构未变，保持展开。

## 边界与失败态

- 没有标题：图标 `hidden`，不占位、不响应鼠标。
- 标题重复：允许重复条目，跳转以 DOM 顺序各自对应（不生成 id、不用 hash）。
- 预览内容为空或仍在空状态：同上，图标隐藏。
- `render.js` 未加载（渲染失败）：目录为空、图标隐藏，既有报错路径不变。
- 屏幕极窄（< 420px）：版心占九成后两侧留白不足，图标退化为贴预览栏最右侧（`right: 0`），
  面板最大宽度取 `min(260px, 可用宽度 - 24px)`，仍不得横向溢出。
- 打印：图标与面板 `display: none`。

## 涉及文件

- `plugins/markdown/index.html`：预览栏内加目录按钮与面板容器。
- `plugins/markdown/style.css`：版心/内边距 `clamp()`、断行规则、目录样式、打印隐藏。
- `plugins/markdown/ui.js`：构建目录、`layoutToc()` 贴边定位（`resize` + `ResizeObserver`）、
  悬停/点击/`Esc` 交互、跳转、渲染后刷新。
- `docs/help.zh-CN.md`：Markdown 一节补两句（随窗口重排、目录）。
- `docs/verification.md`：本节改动与实测证据。
- `docs/macos-parity-todo.md`：追加一行（纯插件前端，macOS 需实测悬停展开）。
- `.agents/notes/implemented/feature/2026-12-05-markdown-responsive-and-toc.md`：施工账本。

目录依赖真实 DOM（`querySelectorAll`、`textContent`），仓库没有 jsdom，所以不为它单写
`tests/toc-test.js`；目录行为由无头 Edge 探针在真实 DOM 上断言。

## 验收标准

1. `node --check plugins/markdown/{ui,render,main}.js` 通过；`node plugins/markdown/tests/run-all.js`
   全绿（既有 24 项）。
2. 无头 Edge 加载静态页，在窗口宽度 640 / 1280 / 1920 / 2560 下：
   - `document.documentElement.scrollWidth <= clientWidth + 1`；
   - `.preview-wrap` 的 `scrollWidth <= clientWidth + 1`；
   - 所有 `.paper` 后代的 `getBoundingClientRect().right <= .paper rect.right + 1`；
   - 版心宽度：预览栏可用宽度 ≤ 1520px 时取 88%（`92%` 减去预览栏内边距），
     超过时固定 1400px。
   测试文档需含长 URL、长无空格串、5 列宽表格、60 字符代码行。
3. 同一次实测中：含 h1–h4 的文档出现目录图标、点开后条目顺序与层级符合约定 12；
   无标题文档图标不可见（`hidden` 或尺寸为 0）。
4. 图标贴边：预览可见时 `tocBtn.getBoundingClientRect().right - paper.right` 恒为 +16px
   （按钮左半边压住版心边线），且图标不越出 `.preview-wrap`；窗口缩放与切到 split 后仍成立。
   面板展开后其右边缘落在版心内（`panel.right <= paper.right`），不越出预览栏。
5. 编辑模式（`data-mode="split"`）下右侧预览同样通过第 2、4 条的溢出与贴边检查。
6. 打印样式下 `.toc` 不渲染：`@media print` 已隐藏，静态页加打印模拟不出现图标。
7. `cli plugins` 仍能发现 `markdown`；`cli plugin-run markdown md "# hi" --json` 仍返回
   `[ui→page:seed]`。

## 验证

逐条对应：

1. `node --check plugins/markdown/main.js` / `ui.js` / `render.js` 全过；
   `node plugins/markdown/tests/run-all.js` → 24 项通过（1/1 个测试文件）。
2. 无头 Edge 探针（innerWidth 616 / 1256 / 1896 / 2536）：
   `docOk` / `wrapOk` 四档全 true（`outOfPaper: []`、`innerScroll: []`）；版心宽度
   542 / 1105 / 1400 / 1400，即 88% 与 88% 与封顶 1400px。压到 520px 宽的真窗口截图见
   `.screenshots/markdown-toc-640.png`。
3. 同一探针：`tocCount: 6`，条目为 `lv-1 WeKnora 概览` / `lv-2 安装` / `lv-3 表格` /
   `lv-4 代码` / `lv-4 小节 A` / `lv-2 附录`；`openedHidden: false`、`ariaExpanded: "true"`；
   点第三条后 `scrollTopAfterJump: 685`（616 宽）/ 478，`jumpTargetTop: 18 / 44`、
   `panelHiddenAfterJump: true`。无标题页 `{"tocHidden":true,"tocCount":0}`。
4. 贴边：innerWidth 616 / 756 / 1256 / 1896 / 2536 五档下 `gap`（按钮右边界 − 文档右边界）
   恒为 16px，`insideWrap: true`；`midGap: 0`（按钮垂直中心与预览区中心重合）；
   面板 `panelInsideWrap: true`、`panelRight` 落在版心内（如 1280 宽时 1156 ≤ 1180）。
   split 模式五档 `gap` 同样恒为 16px。
5. split 模式四档版心 264 / 316 / 540 / 831 / 1125，`outOfPaper: []`、`innerScroll: []`。
6. `printRuleOk: true`（四档一致）——`@media print` 的 `.toc-rail` 规则为 `display: none`。
7. `cli plugins` 仍列出 `markdown v0.1.0`（backend / ui / cmds 正常）；
   `cli plugin-run markdown md "# hi" --json` → `ok: true`，`lines` 含
   `[ui→page:seed] {"text":"# hi"}`。

完整证据（含无头 Edge 启动与 UIA 点击的踩坑）见 `docs/verification.md`
「Markdown 文档模式随窗口重排 + 侧边悬浮目录（2026-12-05）」
与 `.agents/notes/implemented/feature/2026-12-05-markdown-responsive-and-toc.md`。

## 开放问题

- 表格是否需要"超宽表格允许横向滚动"？**已定：不允许**，按用户选择一律折行，不出现横向滚动条。
- 目录是否常驻展开？**已定：不常驻**，悬停展开，点击也可展开，`Esc` 收起。