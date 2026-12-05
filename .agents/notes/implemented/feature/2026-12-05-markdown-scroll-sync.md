# Markdown 编辑模式左右滚动联动

- **Date**: 2026-12-05
- **Status**: done
- **相关**: `docs/specs/2026-12-05-markdown-scroll-sync.md`、`docs/verification.md`、
  `docs/macos-parity-todo.md`、`docs/help.zh-CN.md` / `help.en-US.md`、
  `docs/specs/2026-12-05-markdown-source-highlight.md`

## 为什么

编辑模式左源码右预览，两侧各滚各的：左侧滚到第 60 行，右侧还停在开头，对照同一段只能
手动再滚一次。主流编辑器都做双向联动。

## 改了什么

- `render.js`：`renderMarkdown(src, opts)` 支持 `{ lineMap: true }`，给每个顶层块加
  `data-line`（源码行号，1 起）。默认不传时输出与改动前逐字符一致（既有 24 项用例不改仍通过）。
- `highlight.js`：抽出 `highlightLines(src)` 返回逐行 html 数组，`highlightMarkdown` 改为拼接。
- `ui.js`：
  - `paintHighlight()` 把每行包成 `<span class="cline" data-line>`，空行给零宽空格撑高度。
  - `contentOffset(el, scroller)` 用 `rect` 差值 + `scrollTop` 求内容坐标，`lineTops()` /
    `blockTops()` 各自按首项归零，避免上内边距把「第 1 行」顶到 22px。
  - `editorToLine` / `lineToPreviewScroll` / `previewToLine` / `lineToEditorScroll` 四个换算，
    相邻两个锚点之间线性插值，结果走 `clampScroll` 夹在可滚动范围内。
  - `expect.editor` / `expect.preview` 令牌：程序化赋值后，另一侧收到等值滚动事件时不再回推。
  - 两侧 `scroll` 事件双向驱动；`schedulePreview` 重渲染后按当前行重新对齐；
    `switchMode` 切进 split 时先把两侧归零再对齐。
- `style.css`：`.cline { display: block }`。
- `tests/render-test.js`：补 3 项 lineMap 用例（默认无属性、行号正确、去除属性后等价）。

## 踩到的坑

- **两层各自有内边距**：编辑器 `padding-top: 22px`，预览窗格与 `.paper` 各有一段。
  直接用 `offsetTop` 时「第 1 行」并不对应 `scrollTop = 0`，表现是预览滚到顶、编辑器还剩 22px。
  改为按首行/首块归零。
- **`switchMode` 里 `editorEl.value = ...` + `focus()` 会把光标放到文末**，两侧被一起拽到
  文档末尾（真窗口实测截图就是这个现象）。切模式时显式 `scrollTop = 0` 再重算。
- `node --check plugins/markdown/{a,b,c}.js` 在大括号写法下被 PowerShell 当成参数列表报
  `Missing argument in parameter list`；要逐个文件跑。

## 验证

- `node --check` 四份 JS 通过；`node plugins/markdown/tests/run-all.js` → 2/2 个文件
  （`render-test.js` 27 项 + `highlight-test.js` 27 项）通过。
- 无头 Edge 探针（159 行 / 80 块，1400px 与 900px 两档）：编辑器滚中部 → 预览 `wrapTop 2370`、
  可见块行号 69；预览滚 0 → 编辑器 0；预览滚 60% → 编辑器 `taTop 2629`；来回 5 次位置序列
  完全相同；输入重渲染后仍停在 2370。
- 真 efto 窗口（1200×900）：切编辑模式两侧从开头对齐，向下滚左侧到「附录 / 小节 A–D」，
  右侧预览停在同一批标题。
- 未验证：极长文档首次建表耗时、图片异步加载改变块高后的重对齐。