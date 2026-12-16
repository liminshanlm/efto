# Markdown 插件 P0 阅读与编辑升级

- **Date**: 2026-12-16
- **Status**: done
- **相关**: `docs/specs/2026-12-16-markdown-p0-reading-upgrade.md`、`docs/verification.md`、
  `docs/macos-parity-todo.md`、`docs/help.zh-CN.md` / `help.en-US.md`

## 为什么

对照 Markview 后，markdown 插件只有最小渲染子集与全量重建的编辑体验：缺 GFM/Obsidian 常用语法、
代码不高亮不可复制、没有文内查找/阅读设置/TOC 跟随，大文档输入卡顿，工具栏插入破坏撤销栈，
外部修改只能人工重载。按已批准的 P0 spec 在插件前端内补齐阅读与编辑基础，不改宿主与 SDK。

## 改了什么

纯插件前端，宿主与 `plugin-sdk/efto.d.ts` 零改动：

- `render.js`：新增 `opts { anchors, codeHighlight, decorate }`（默认全 false，既有输出逐字符不变）。
  支持嵌套列表/任务/续行、嵌套引用、GitHub Alerts（未知类型按普通引用）、Setext 标题、脚注
  （引用上标去重、文末 `section.footnotes`、无定义保留文本、多定义取首个、无脚注不输出）、
  `==高亮==`、反斜杠转义、自动链接、表格 `\|` 与行内代码竖线、缺列补齐/多列截断、`~~~` 围栏、
  语言取 info 第一段、标题 GitHub 风格 id（保留中文、重名 `-1/-2`、空标题 `section-N`）、
  代码块语言头与复制按钮（`data-code-copy`），属性与脚注 id 均转义，先转义不解析原始 HTML。
- `code-highlight.js`（新增）：`highlightCode(code, lang)` 纯函数，覆盖 22 种语言，先转义后着色，
  未知/空/null 回退纯文本，任何输入不抛错；导出 `escapeHtml`。
- `editor-ops.js`（新增）：`handleEnter` / `handleTab` 纯函数，返回 `{value,start,end,from,to,insert}`
  或 `null`；覆盖无序/有序递增/任务续行、空项退出、非行尾/非折叠/非列表不接管、Tab/Shift+Tab。
- `highlight.js`：围栏支持任意缩进与 `~~~`，嵌套列表缩进行正确着色，行文本往返不变。
- `ui.js`：完整重写：
  - 预览用 `<template>` 顶层子节点按索引 `isEqualNode` 对账，只替换变化块；
  - 源码按行缓存 `raw/html/nodes`，只改变化行 `innerHTML`，行数增减修正 `data-line`；
    `> 200 KiB` 时跳 token 化输出转义 `.cline` 并写 `data-large=1`，预览防抖 120→400ms；
  - 查找条：文本节点内匹配（不跨标签），80ms 防抖、默认忽略大小写、上限 2000 条并提示
    「仅显示前 2000 条」、`mark.find-hit/.current`、Enter/Shift+Enter 循环、Esc/关闭清除并
    `normalize()`，重渲染时先清标记再按当前查询重跑；
  - TOC 条目 `data-toc-id`，scrollspy 取顶边距预览顶部 ≤24px 的最后一个标题；
  - 阅读设置：`efto.markdown.prefs.v1` 读取校验（损坏/越界回退默认）、写失败静默用内存态、
    CSS 变量 `--md-font-size/--md-measure/--md-line-height/--md-align`；
  - 编辑：`replaceSelection` 优先 `execCommand('insertText')` 保留撤销栈，失败才改 `.value`；
    工具栏/Enter/Tab 统一走它；1.5s 自动保存（有路径、非保存中、非 IME 组合态）成功提示
    「已自动保存」失败状态栏标红保留 dirty；外部变化未 dirty 自动重载并保留两侧滚动、
    提示「已自动重新加载」，dirty 保留横幅；
  - 复制优先 `host.copyText`，回退 `navigator.clipboard.writeText`，均失败 toast；成功短暂「已复制」；
  - 导出 HTML 传 `codeHighlight:true` 并带 token 配色样式。
- `index.html`：head 内联脚本首帧前读取偏好设置 `html[data-theme]` 与 CSS 变量，
  `auto` 优先 `host.isDarkMode()` 再回退 `prefers-color-scheme`，暴露 `window.__mdApplyPrefs`
  供 `ui.js` 覆盖并响应系统配色变化；新增设置面板与查找条 DOM；脚本顺序
  render → code-highlight → highlight → editor-ops → ui。
- `style.css`：`paper` 暖纸主题、`.paper`/`.markdown-body` 消费 CSS 变量、代码 token 深/浅/纸
  三套配色、`.code-head/.code-copy`、Alerts/脚注/mark、查找条与 `mark.find-hit`、设置面板
  （窄窗不溢出）、`.toc-item.active`；打印隐藏设置/查找/复制并清除查找高亮。
- 测试：`render-test.js` 扩至 60 项（原 27 项未改 + 新增 33 项）、`highlight-test.js` 31 项，
  新增 `code-highlight-test.js` 35 项、`editor-ops-test.js` 34 项。
- 文档：`docs/help.{zh-CN,en-US}.md` 同步；`docs/verification.md` 追加本轮证据；
  `docs/macos-parity-todo.md` 追加 macOS 同步行；`efto-plugin.json` 版本 `0.3.0` 并补描述。

## 踩到的坑

- **探针里 `new W(f).Event(...)` 语法错**：无头 Edge 报
  `TypeError: Please use the 'new' operator...`，改为先 `var win=W(f)` 再 `new win.Event(...)`。
- **自动保存覆盖外部修改**：探针测「dirty 时外部变化显示横幅」时，本地编辑 1.5s 后自动保存
  写回并清 dirty，轮询看到的是自己写的内容，导致用例假失败；测前先关闭自动保存。
- **复制文本不期望末尾换行**：`render` 的 `pre code.textContent` 与源码差一个换行，
  探针改为直接比对真实 `pre code.textContent`。
- **退出列表/空项判断**：续行必须在光标位于行尾且当前行是合法列表项时接管，选区非折叠不能动，
  否则会吞掉正常换行；这些反例都写进了 `editor-ops-test.js`。
- **`---` 二义性**：段落后紧跟 `---` 是 Setext h2，单独 `---` 仍是分割线；按是否有紧邻段落区分。
- **大文档防抖**：阈值用 `state.text.length`（UTF-16 字符数）而非字节数，与 spec 一致。

## 验证

- `node --check plugins/markdown/{main,ui,render,highlight,code-highlight,editor-ops}.js` 全过。
- `node plugins/markdown/tests/run-all.js` → 4/4 文件通过（60 + 31 + 35 + 34 项）。
- 无头 Edge 探针 52/52：设置持久化与首帧恢复、auto 跟随宿主明暗、380px 面板不溢出；
  查找计数/大小写/全词/元字符/清除/重渲染重跑；TOC active 跟随；预览节点引用复用；
  200 KiB 阈值降级与 400ms 防抖；自动保存、外部自动重载、dirty 横幅、复制文本与按钮反馈、
  原生 undo、列表续行。
- CLI：`plugins` 列出 `markdown v0.3.0`；`plugin-run markdown md "# hi" --json` 返回
  `[ui→page:seed]`。
- `pwsh -ExecutionPolicy Bypass -File scripts/verify.ps1` 退出码 0，`ALL CHECKS PASSED`。
- 未验证：真实 WebView2 目视观感、真实宿主 `copyText`/剪贴板回退与 IME 组合态自动保存、
  macOS 真机（见 `docs/verification.md` 与 `docs/macos-parity-todo.md`）。
