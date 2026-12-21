# Markdown 文档模式 YAML Front Matter 展示错乱

- **Date**: 2026-12-21
- **Status**: done
- **相关**: `plugins/markdown/render.js`、`plugins/markdown/style.css`、`plugins/markdown/ui.js`、
  `plugins/markdown/tests/render-test.js`、`docs/help.zh-CN.md`、`docs/help.en-US.md`、
  `docs/verification.md`（2026-12-21 条目）

## 现象

带 YAML Front Matter 的 Markdown 文件在文档模式下：首行 `---` 显示为分割线，整段 YAML 被渲染成
超大粗体标题（`---` 触发 Setext h2），长描述挤成一段没有换行，元信息完全不可读。

## 根因

`render.js` 没有 frontmatter 识别：`---` 先命中 `isHr` 输出 `<hr>`，收集段落后遇到闭合 `---`
又命中 Setext 规则，把多行 YAML 交给 `headingHtml`；`inline()` 不把换行转 `<br>`，浏览器把
空白折叠成空格，于是变成一条粗体长标题。

## 改法

- `render()` 在脚注预处理前调用 `detectFrontmatter`：仅当首行是 `---` 且后面有闭合 `---`/`...`
  时截出 YAML 正文（保留行号，把原行置空，后续块 `data-line` 不变）。
- `parseYamlBody` 轻量解析常见 YAML：键值标量、单/双引号（含跨行引号）、`|`/`>` 块标量、
  行内 `[a, b]` 与块列表 `- a`、一层缩进映射、注释；遇到任何无法识别的顶层行返回 `null`，
  整体降级为 `<pre class="fm-raw">` 原文展示，不吞内容。空/仅注释 frontmatter 不输出卡片。
- 输出 `<section class="frontmatter">` + `dl.fm-list` 键值卡片：列表渲染为 `span.fm-tag` 标签，
  嵌套映射渲染为子行，块标量用等宽 `pre-wrap`；所有值只经过 `esc()`，不解析 Markdown 强调。
- `style.css` 新增 `.frontmatter` / `.fm-*` 样式全部走主题变量；`ui.js` 的 `EXPORT_CSS`
  同步一份浅色样式，导出 HTML 与预览一致。

## 验证

- `node plugins/markdown/tests/run-all.js`：4/4 文件通过，render-test 69 项（新增 9 项 frontmatter）。
- 无头 Edge 以 900px 宽渲染含 frontmatter 的真实样例，深色与护眼主题截图核对卡片排版；
  与截图同源的 YAML 经 `renderMarkdown` 探测不再输出 `<h2>`/`<hr>`，标题行号为 11。

## 未验证

- 真实 WebView2 窗口与 < 400px 窄窗的手测；macOS 侧手测（已登记 `docs/macos-parity-todo.md`）。
