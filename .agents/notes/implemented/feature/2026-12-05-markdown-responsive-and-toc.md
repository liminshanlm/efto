# Markdown 文档模式随窗口重排 + 侧边悬浮目录

- **Date**: 2026-12-05
- **Status**: done
- **相关**: `docs/specs/2026-12-05-markdown-responsive-and-toc.md`、`docs/verification.md`、
  `docs/macos-parity-todo.md`、`docs/help.zh-CN.md`

## 为什么

实机截图两处问题：文档模式内容不随窗口收放（固定 780px 版心 + 固定 60px 内边距，
长链接/长代码/宽表格撑出横向滚动条）；长文档没有目录，只能靠滚动找章节。

## 改了什么

只动插件前端，宿主零改动：

- `style.css`
  - `.preview-wrap` / `.paper` 的内边距改 `clamp()`（左右最小 20px），版心宽 `92%` +
    `max-width: 1400px`：窄窗占可用宽度九成，宽窗/全屏一路加宽到 1400px 封顶。
  - `.markdown-body` 加 `overflow-wrap: anywhere`；`<pre>` 从 `overflow-x: auto` 改为
    `white-space: pre-wrap` + 断行；表格单元格 `word-break: break-word`。
  - 新增 `.toc-rail` / `.toc-btn` / `.toc-panel` / `.toc-item`：图标 32×32、贴文档右边缘、
    面板 260px、`max-height: min(60vh, 420px)` 自带滚动；`@media print` 里与顶栏一起 `display: none`。
- `index.html`：预览栏内加 `#tocRail`（含 `#tocBtn`、`#tocPanel`）。
- `ui.js`：`renderPreview` 末尾 `rebuildToc()`——按 DOM 顺序取 `h1..h4` 生成条目、按级别缩进，
  无标题时 `hideToc()`；`layoutToc()` 用「预览栏右边界 − 文档右边界 − 16px」实时写
  `rail.style.right`，`resize` 事件与 `ResizeObserver` 各触发一次，保证缩放/分栏后仍贴边；
  `switchMode` 在预览不可见时 `hideToc()`；`mouseenter/mouseleave` 展开与收起，
  点图标切换、点条目 `jumpToHeading` 后收起、`Esc` 收起。

## 踩到的坑

- **`table-layout: fixed` 会让探针误判"表格没问题"**。fixed 下单元格不变宽，表格确实不溢出，
  但列宽被平均分配、内容挤成竖排。第一版为了"绝对不横向溢出"用了 fixed，视觉上比原样更差；
  最终用默认的 `auto` + `word-break: break-word`，实测 616–2536px 各档宽度都不溢出。
- **无头 Edge 在这个沙箱里要先放开访问**：默认策略下 `msedge.exe` 起不来
  （`platform_channel.cc` 拒绝访问、`\\.\pipe\LOCAL\...` denied）。加 `--no-sandbox` 仍不够，
  需要 `danger-full-access`；另外 `file://` 页面读自身样式表的 CSSOM 需要
  `--allow-file-access-from-files`，否则 `document.styleSheets[0].cssRules` 抛 SecurityError
  （表现为 `@media print` 断言恒为 false）。
- **`get_app_state` 的 `text_limit` 不接受小数**，写 `120` 会报 "must be a positive integer"。
- **`open-computer-use` 的坐标点击在 WebView2 上会被前台锁挡下**
  （"Click target process/window changed"）；改用 `perform_secondary_action` 的
  `Expand` / `Invoke` 直接驱动 UIA，目录展开与跳转都能实测。
- **`max-width: 780px` 顶着窗口放大**：第一版只处理了"窄窗"，全屏时版心还是 780px，
  正文缩在中间——用户第二次截图就是这个。改成宽 `92%` + `max-width: 1400px`，
  窄窗九成、宽窗加宽到 1400px 封顶。
- 调试实例默认从 `~/.efto/plugins`（是指向工作区 `plugins/` 的 Junction）还是 exe 同级目录
  取插件取决于哪里先命中：`target/release/plugins` 是旧副本，会用旧前端。验证时要
  `EFTO_PLUGIN_DIRS=E:/workspace/efto/plugins` 起进程。
- **纯 CSS 量不出"版心右边缘"**。`.paper` 有 `margin: 0 auto`，`right` 是相对预览栏算的，
  用 `calc()` 拼不出它相对窗口的位置。第一版让 rail 按 `right: 0` 贴预览栏，用户截图指出
  图标落在窗口滚动条边上而不是文档边上。改为每次布局后用 `getBoundingClientRect()` 量出
  版心右边界，写 `rail.style.right`；窗口 `resize` 与预览栏 `ResizeObserver` 各触发一次。
- **WebView2 会继续用磁盘缓存里的旧 `style.css`**。`crates/app/src/protocol.rs` 的响应带了
  `Cache-Control: no-cache`，但实测改完 CSS 重启进程后页面仍是旧样式，清
  `%LOCALAPPDATA%\app.efto.launcher\EBWebView\Default\Cache` 才生效——一度被误判成"改动没写对"。

## 验证

- `node --check plugins/markdown/{main,ui,render}.js` 通过；`node plugins/markdown/tests/run-all.js`
  24 项通过（`render.js` 未改动）。
- 无头 Edge 探针（`.agent-tmp/` 临时页，已删）在 innerWidth 616 / 756 / 1256 / 1896 / 2536 下：
  `scrollWidth == clientWidth`、`#previewWrap` 同宽、`.paper` 后代无越界、`pre/table/code` 无内部
  横向滚动；版心 542 / 1105 / 1400 / 1400（88% → 88% → 封顶 1400px）；切到 split 后右栏
  （308 / 628 / 948 / 1268）同样通过。
- 目录：6 个条目顺序与层级正确（h1→h4 缩进）；点「小节 A」后 `#previewWrap.scrollTop=685`
  （616 宽）/ 478 ×3，目标标题距预览区顶部 18 / 44px；面板点击后收起；无标题文档
  `#tocRail` 隐藏、条目 0。
- 贴边：五档宽度下「按钮右边界 − 文档右边界」恒为 16px（按钮左半边压住版心边线），按钮完整
  落在预览栏内、垂直中心与预览区中心偏差 0px；面板右边缘落在版心内（1280 宽时 1156 ≤ 1180）。
  切 split 后同为 16px。
- 真 efto webview（release 二进制 + `EFTO_PLUGIN_DIRS` 指向工作区、清过 WebView2 缓存）实测：
  796px 窗口下目录图标贴在文档右边缘、UIA `Expand` 后列出条目、`Invoke`「代码」跳到代码块；
  压到 520px 宽时表格与长链接折行、无横向滚动条、图标随版心内收；
  放大到 1900×1000 时版心跟到 1400px（截图 `.screenshots/markdown-toc-640.png`、
  `markdown-wide-1920.png`、`markdown-toc-edge-1920.png`）。
- 未验证：打印预览的实际分页（只断言了 `@media print` 里 `.toc-rail` 为 `display: none`）；
  macOS WKWebView 的悬停展开（见 `docs/macos-parity-todo.md`）。