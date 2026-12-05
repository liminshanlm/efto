# Markdown 源码语法高亮（透明输入层 + 着色层）

- **Date**: 2026-12-05
- **Status**: done
- **相关**: `docs/specs/2026-12-05-markdown-source-highlight.md`、`docs/verification.md`、
  `docs/macos-parity-todo.md`、`docs/help.zh-CN.md` / `help.en-US.md`

## 为什么

编辑模式与源码模式编的是同一份源码，textarea 只能显示纯文本，`#`、`-`、`**`、`` ` ``
跟正文一个颜色，长文里很难分清结构。用户要求按主流编辑器的做法给源码着色。

## 改了什么

纯插件前端，宿主零改动：

- 新增 `highlight.js`：纯函数 `highlightMarkdown(src) -> html`，逐行识别结构标记、行内识别
  强调/代码/链接，输出只含 `<span class="tok-*">`，先转义再拼标签（与 `render.js` 同一安全基线）。
  代码块用 `inFence` 状态机：围栏行整行 `tok-fence`/`tok-lang`，围栏内每行整行 `tok-block`。
- `index.html`：`#editorPane` 内加 `.editor-wrap`，里面是高亮层 `<pre id="highlight">` 与
  `<textarea id="editor">`；脚本顺序 `render.js` → `highlight.js` → `ui.js`。
- `style.css`：`.editor-wrap` 相对定位；高亮层与 textarea 共用同一组字体/行高/内边距/
  `tab-size`/`white-space: pre-wrap`/`overflow-wrap: anywhere`；textarea 文字透明、背景透明、
  `caret-color: var(--text)`，选区半透明；`tok-*` 令牌深/浅两套配色。
- `ui.js`：`paintHighlight()` 在 `input`、`switchMode`、`applyDoc`、`afterInsert` 时重绘；
  `scroll` 事件里同步 `scrollTop/scrollLeft`。
- 新增 `tests/highlight-test.js`：27 项，含 13 组「去标签后与原文逐字符一致」的往返校验。

## 踩到的坑

- **`<pre>` 不把末尾换行算成空行，textarea 算**。首版两层 `scrollHeight` 差一行（965 vs 940），
  滚到文档末尾时文字与高亮错位。`paintHighlight()` 在源文以 `\n` 结尾时给高亮层补一个 `\n`，
  两层高度完全一致（900px 宽 965/965，620px 宽 989/989）。
- **探针里点「新建文档」会弹 `window.confirm`**，无头 Edge 把它当阻塞对话框，整轮探针挂死
  （一次跑到 180s 超时被转后台）。探针改为直接改 `textarea.value` 并派发 `input`。
- **`open-computer-use` 的 `Select` 二次调用会报 "could not be verified"**，但选择其实已生效
  （页面已切到编辑模式）；报错后重读状态即可，不要重复点击。
- 真窗口验证前必须清 `%LOCALAPPDATA%\app.efto.launcher\EBWebView\Default\Cache`，
  否则加载的还是旧 `style.css`/`ui.js`。

## 验证

- `node --check plugins/markdown/{highlight,ui,render,main}.js` 通过；
  `node plugins/markdown/tests/run-all.js` → 2/2 个测试文件（24 + 27 项）通过。
- 无头 Edge 探针：两层 rect 重合、字体与内边距逐项相等、textarea 文字透明而光标可见、
  229 字符文档生成 35 个令牌、折行高度一致、清空后令牌 0、滚动同步。
- 真 efto webview（release + `EFTO_PLUGIN_DIRS` + 清缓存）目视：源码模式与编辑模式左栏
  的标记色、标题色、代码色、链接色均正确（截图 `.screenshots/markdown-highlight-900.png`）。
- 未验证：输入法组词过程中的同步；超大文件（>2000 行）的重绘耗时。