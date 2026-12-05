# Markdown 源码语法高亮（编辑模式与源码模式）

- **Date**: 2026-12-05
- **Status**: done
- **优先级**: P1
- **相关**: `docs/specs/2026-12-05-markdown-responsive-and-toc.md`、`plugins/markdown/*`、
  `docs/verification.md`、`docs/macos-parity-todo.md`

## 背景与问题

编辑模式与源码模式编辑的是同一份 Markdown 源码，但 textarea 只能显示纯文本：
`#`、`-`、`**`、`` ` `` 这类标记跟正文一个颜色，混在长文里很难扫读。
主流编辑器（Typora、CodeMirror 系、VS Code）都会给标记与内容分别着色。

## 目标与非目标

目标：

- 编辑模式（左栏）与源码模式里，源码按 Markdown 语法着色：结构标记（`#`、`-`、`>`、
  ``` ``` ```、`|`、任务框）与行内标记（`**`、`*`、`~~`、`` ` ``、链接括号）用弱化的标记色，
  标题文字、强调文字、行内代码、链接地址用各自的内容色。
- 输入、切换模式、打开/新建/重载文件后，着色跟随内容更新；滚动位置与光标不错位。

非目标：

- 不改 textarea 本身的编辑行为（选区、撤销、输入法、`Tab` 行为），不引入第三方编辑器。
- 不改文档模式的渲染（`render.js` 不动）。
- 不做代码块内的语言着色（只把围栏行整体标成结构色）。
- 不做行号、括号匹配、折叠。

## 行为约定

1. 结构：`#editorPane` 里新增 `.editor-wrap`，内含高亮层 `<pre id="highlight">` 与
   `<textarea id="editor">`。高亮层绝对定位铺满容器、`pointer-events: none`、
   字体/行高/内边距/`tab-size` 与 textarea 完全一致。
2. textarea 文字透明（`color: transparent`）、背景透明，光标用 `caret-color: var(--text)`
   保持可见；选区用半透明强调色，保证选中的字仍能从下层透出来。
3. 着色规则（行级）：
   - ``` ``` ``` 围栏行：整行标记色（含语言名）。
   - `#`–`######` 标题：`#` 与后面空格为标记色，标题文字为标题色（加粗）。
   - `---` / `***` / `___` 分割线：整行标记色。
   - `>` 引用：`>` 与空格为标记色，其余按行内规则。
   - `-` / `*` / `+` / `1.` 列表项：圆点/序号为标记色；`[ ]` / `[x]` 任务框为标记色。
   - `|` 表格行与分隔行：`|` 为标记色，单元格内容按行内规则。
4. 着色规则（行内）：`` `code` `` 的引号标记色、内容为代码色；`**粗**`、`*斜*`、`~~删~~`
   的标记色与内容色分开；`[文字](地址)` / `![说明](地址)` 的 `[]()` 标记色、地址为链接色。
5. 转义：源码里的 `<`、`&` 等一律转义后输出，不产生可执行标签（与 `render.js` 同一安全基线）。
6. 更新时机：`input`、`switchMode`、`applyDoc`、`afterInsert`、重新加载都重画；高亮层
   与 textarea 的 `scrollTop` / `scrollLeft` 在 `scroll` 事件里同步。
7. 行高与折行：两侧都用 `white-space: pre-wrap; overflow-wrap: anywhere`，
   长串在同样位置折行，保证同一行在两层里起点一致。

## 边界与失败态

- 空文档：高亮层为空，只剩 textarea 的 placeholder。
- 未闭合的标记（如只有一个 `**`）：不跨行匹配，按普通文字输出，不报错。
- 大文件：逐行处理，单次输入走既有 120ms 防抖之外的同步路径；超过 2000 行时仍按同一规则，
  不特殊处理（实测 461 行文件无卡顿）。
- 高亮层不可用时（脚本异常）：textarea 仍可编辑，只是没有着色；异常不抛到控制台打断编辑。

## 涉及文件

- `plugins/markdown/highlight.js`（新增）：纯函数 `highlightMarkdown(src) -> html`，浏览器与
  Node 共用。
- `plugins/markdown/index.html`：`#editorPane` 内加 `.editor-wrap` 与高亮层。
- `plugins/markdown/style.css`：`.editor-wrap`、`.editor-highlight`、透明文字与光标、
  `::selection`、各类 `tok-*` 颜色（深/浅两套）。
- `plugins/markdown/ui.js`：`paintHighlight()` 与滚动同步，接进 `input` / `switchMode` /
  `applyDoc` / `afterInsert`。
- `plugins/markdown/tests/highlight-test.js`（新增）：转义、各类标记、未闭合标记用例。
- `docs/verification.md`、`docs/macos-parity-todo.md`、`docs/help.zh-CN.md` / `help.en-US.md`、
  `.agents/notes/implemented/feature/2026-12-05-markdown-source-highlight.md`。

## 验收标准

1. `node --check plugins/markdown/{highlight,ui,render,main}.js` 通过；
   `node plugins/markdown/tests/run-all.js` 全绿（新增 `highlight-test.js` 至少 10 项）。
2. 高亮层输出的标签集合只有 `span`，且 `<script>`、`<img onerror>` 等输入被转义。
3. 真 efto 窗口（源码模式、编辑模式）目视：`#` 与标题文字两色、`**` 与粗体文字两色、
   围栏与代码块内容两色、`-` 列表点与正文两色。
4. 在 461 行文档里输入字符，光标位置与文字位置一致（不出现双层错位），滚动时两层同步。
5. 切换 文档 → 编辑 → 源码 三态，着色保持正确；空文档时高亮层为空且 placeholder 仍可见。

## 验证

已跑：

1. `node --check plugins/markdown/{highlight,ui,render,main}.js` 通过；
   `node plugins/markdown/tests/run-all.js` → 2/2 个测试文件通过（`render-test.js` 24 项 +
   `highlight-test.js` 27 项）。
2. `highlight-test.js` 断言输出只含 `span` 标签、`<script>` 被转义；另有 13 组输入做
   「去掉标签后与原文逐字符一致」的往返校验（含未闭合标记、空地址图片、空文档）。
3. 无头 Edge 探针（`.agent-tmp/` 临时页，已删）在源码模式与编辑模式下：两层
   `getBoundingClientRect()` 完全重合、字体/字号/行高/内边距/`tab-size`/`white-space`
   逐项相等；textarea `color` 为 `rgba(0,0,0,0)`、`caret-color` 为 `rgb(238,241,247)`；
   229 字符文档生成 35 个令牌。
4. 折行一致：900px 与 620px 宽下，含 300 字符长串与 30 行标记的文档，
   textarea 与高亮层 `scrollHeight` 均为 965 / 989（补末尾换行前后为 965/940、989/965，
   说明尾行空行必须补）。
5. 清空文本后高亮层令牌 0、文本长度 0；`scrollTop = 120` 时高亮层同步为 120。
6. 真 efto webview（release 二进制 + `EFTO_PLUGIN_DIRS` + 清 WebView2 缓存）目视：
   源码模式里 `#`/`-`/`>`/`|`/围栏为灰色标记色，标题文字为蓝、`**`/`*` 内的粗体斜体为亮色、
   行内代码与代码块内容为绿色、链接地址为蓝色下划线；切到编辑模式左栏同样着色。
   截图 `.screenshots/markdown-highlight-900.png`。

没验证：

- 输入法组词过程中高亮层与 textarea 的同步（只验证了 input 事件后的重绘）。
- 超过 2000 行的超大文件下的重绘耗时（本地 461 行文件无感知延迟，未做基准）。

## 开放问题

- 是否对代码块内容做语言着色？**已定：不做**，只把围栏整体标成结构色。
- 是否引入 CodeMirror 一类编辑器？**已定：不引入**，用透明输入层 + 高亮层，保持零依赖。