# Markdown 编辑模式左右滚动联动

- **Date**: 2026-12-05
- **Status**: done
- **优先级**: P1
- **相关**: `docs/specs/2026-12-05-markdown-responsive-and-toc.md`、
  `docs/specs/2026-12-05-markdown-source-highlight.md`、`plugins/markdown/*`

## 背景与问题

编辑模式是左源码右预览的分栏，两侧各自滚动：把左侧源码滚到第 60 行，右侧预览还停在开头，
想对照同一段只能手动再去滚右边。主流编辑器（Typora、MarkText、VS Code 预览）都做双向联动。

## 目标与非目标

目标：

- 编辑模式下滚左侧源码，右侧预览跟到同一处；滚右侧预览，左侧源码跟到同一处。
- 联动按「源码行 ↔ 渲染块」对应关系换算，而不是简单按滚动比例，图片、表格、代码块这类
  高度差异大的内容也不会漂移。
- 切进编辑模式时，把预览对齐到源码当前所在位置。

非目标：

- 文档模式 / 源码模式不涉及（只有一个窗格）。
- 不做光标所在段落的高亮描边（scrollspy 加粗目录条目不在此次范围）。
- 不改 `renderMarkdown(src)` 的默认输出：`data-line` 只在传 `{ lineMap: true }` 时附加。

## 行为约定

1. 渲染块带行号：`renderMarkdown(src, { lineMap: true })` 给每个顶层块（`p`/`h1`–`h6`/
   `blockquote`/`pre`/`ul`/`ol`/`table`/`hr`）加 `data-line="N"`，N 是该块起始的源码行号（1 起）。
2. 源码行位置可测：高亮层按源码行渲染成 `<span class="cline" data-line="N">`（`display: block`），
   于是每行在编辑器内的真实纵向偏移（含折行后的高度）都能用 `offsetTop/offsetHeight` 量到；
   空行放一个零宽空格以保持行高。
3. 换算公式：把两侧都折算到「源码行坐标」——编辑器的滚动位置换算成
   `行索引 + 行内比例`，预览的滚动位置先用相邻两个 `data-line` 块插值成同一坐标，
   再反算目标窗格的滚动值，取整后夹在 `[0, scrollHeight - clientHeight]`。
4. 联动是双向的：两侧 `scroll` 事件都参与；程序化赋值会记录「期望值」，另一侧收到与期望值
   一致的滚动事件时只同步高亮层、不再回推，避免互相打架。
5. 编辑模式下输入 -> 防抖重渲染后，按左侧当前行重新对齐一次预览，不跳回顶部。
6. 缓存：源码行偏移与预览块偏移在内容变化、窗口尺寸变化、切换模式后失效重算，
   滚动过程中只做算术，不读布局。
7. 只在 `data-mode="split"` 且两侧都可见时联动；文档/源码模式下事件处理器直接返回。

## 边界与失败态

- 源码为空：两侧都没有可映射的块，联动直接返回。
- 预览块比源码行少（如整篇一个 `p`）：用首尾块插值，最坏退化为比例联动，不报错。
- 只有一侧有映射（例如渲染器缺失）：跳过联动，两侧仍可各自滚动。
- 源码行数超过预览块覆盖范围：折算结果超过源码行数时夹到最后一行。
- 超长文档：偏移表 O(行数) 计算，只在失效时重算一次。

## 涉及文件

- `plugins/markdown/render.js`：`renderMarkdown(src, opts)` 支持 `lineMap`，给顶层块加 `data-line`。
- `plugins/markdown/highlight.js`：新增 `highlightLines(src)`（逐行返回 html 片段数组），
  `highlightMarkdown` 保留。
- `plugins/markdown/ui.js`：按行渲染高亮层、缓存行偏移与块偏移、双向 scroll 同步、
  进入 split / 重渲染后的对齐。
- `plugins/markdown/style.css`：`.cline` 行块样式、空行高度。
- `plugins/markdown/tests/render-test.js`：补 `lineMap` 开关用例（默认输出不变的回归）。
- `docs/verification.md`、`docs/macos-parity-todo.md`、`docs/help.zh-CN.md` / `help.en-US.md`。

## 验收标准

1. `node --check` 四份 JS 通过；`node plugins/markdown/tests/run-all.js` 全绿。
2. 不传 `lineMap` 时输出与改动前逐字符一致（既有 24 项渲染用例不改仍通过）；
   传 `lineMap` 时每个顶层块都有 `data-line`，值与源码行号一致。
3. 无头 Edge 探针：把编辑器滚到第 N 行，预览对应块的顶边与预览区顶部距离不超过
   该块高度的一半；再把预览滚回顶部，编辑器回到第 1 行附近（±1 行）。
4. 两侧来回滚各 5 次后不出现位置漂移或抖动（最终位置单调对应同一源码行）。
5. 编辑模式下输入文字触发的重渲染后，预览仍停在同一段而不是跳回顶部。
6. 真 efto 窗口目视：滚动任一侧，另一侧跟随。

## 验证

已跑：

1. `node --check` 四份 JS 通过；`node plugins/markdown/tests/run-all.js` → 2/2 个测试文件
   （`render-test.js` 27 项 + `highlight-test.js` 27 项）通过。
2. `render-test.js` 补 3 项：默认输出不含 `data-line`；`lineMap: true` 时 7 个顶层块的
   行号为 `h1:1,p:3,ul:5,table:8,blockquote:12,pre:14,hr:18`；去掉 `data-line` 后与默认输出逐字符相等。
3. 无头 Edge 探针（159 行文档、80 个顶层块，1400px 与 900px 两种窗口宽度）：
   - 编辑器滚到中部 → 预览跟到对应位置（`taTop 2133 → wrapTop 2370`，可见块行号 69）；
   - 预览滚到 0 → 编辑器回 0（`afterPreviewToTop.taTop = 0`）；
   - 预览滚到 60% → 编辑器跟随（`wrapTop 2921 → taTop 2629`）；
   - 同一位置来回滚 5 次，预览位置序列 `[2370,2370,2370,2370,2370]`，无漂移（900px 宽下同为 5 次一致）；
   - 输入触发防抖重渲染后 `wrapTop` 保持 2370，不跳回顶部。
4. 真 efto 窗口（1200×900）目视：切进编辑模式后两侧都从文档开头对齐（此前会被 `focus()`
   拽到文末）；向下滚动左侧源码到「附录 / 小节 A–D」，右侧预览停在同一批标题上。

没验证：

- 极长文档（>5000 行）首次建立偏移表的耗时。
- 在预览里点击链接、图片异步加载导致块高度变化后的重对齐（只在内容变化与窗口 resize 时失效缓存）。

## 开放问题

- 用滚动比例联动还是按块映射？**已定：按块映射**，比例联动在含表格/图片的文档里会明显漂移。
- 是否让光标所在段落同步高亮？**本次不做**。