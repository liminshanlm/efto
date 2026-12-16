# Markdown 插件 P0：阅读与编辑基础升级

- **Date**: 2026-12-16
- **Status**: done
- **优先级**: P0
- **相关**: `plugins/markdown/*`、`docs/specs/2026-12-05-markdown-scroll-sync.md`、
  `docs/specs/2026-12-05-markdown-source-highlight.md`、
  `docs/specs/2026-12-05-markdown-responsive-and-toc.md`、`docs/help.zh-CN.md`

## 背景与问题

对照 Markview 后，当前 markdown 插件停留在「基础预览 + 简单编辑」：渲染只覆盖 RFC 风格的
最小子集（无嵌套列表、脚注、警示块、标题锚点等），预览代码块不高亮也不能复制，没有文内
查找、阅读设置、TOC 当前章节跟随；编辑时每次击键全量重建预览与源码高亮，大文档会卡；
工具栏直接改 `textarea.value` 会破坏撤销栈，外部修改只能轮询后人工点重新加载。

本次把单纯插件前端内可完成的阅读/编辑基础补齐，**不改宿主（`crates/app`）**。需要新宿主
能力的本地图片、文件夹/库浏览、文件监视、PDF 导出继续留给 P1。

## 目标与非目标

目标：

- 渲染器补齐常用 GFM/Obsidian 语法：嵌套列表与任务、嵌套引用、GitHub Alerts、Setext 标题、
  脚注、`==高亮==`、表格转义容错、代码围栏 `~~~` 与语言标签、标题锚点。
- 预览代码块按语言做轻量语法高亮，并提供复制按钮；导出 HTML 复用同一套高亮样式。
- 预览支持文内查找（Ctrl+F，区分大小写/全词、上/下一个、计数、Esc 清除）；TOC 跟随滚动高亮
  当前章节。
- 提供阅读设置面板（主题、字号、版心宽度、行距、对齐、自动保存），设置持久化并在首帧前生效。
- 编辑体验修补：工具栏操作保留撤销栈；列表回车续行、Tab/Shift+Tab 缩进；自动保存；
  外部修改在未编辑时自动刷新并保留阅读位置。
- 性能：预览按顶层块 DOM 对账、源码高亮按行增量更新；大文档降级。

非目标：

- 不改宿主，不新增插件 API/SDK 契约；不做本地图片渲染（相对路径仍受 `efto://` 限制）、
  文件夹/库浏览、多标签、PDF/PNG 导出、文件监视事件、粘贴/拖入图片。
- 不引入第三方 Markdown 解析库（无打包器、保持离线与先转义的安全基线）；代码高亮为
  内置轻量实现，不追求全覆盖。
- 不改变现有默认渲染输出语义：新增能力通过 `renderMarkdown` 选项按需开启，保证既有
  24 项渲染用例不改仍通过。段落内软换行仍输出 `<br>`（保持现状）。
- 不支持原始 HTML、脚本、Obsidian wikilink/嵌入、数学公式、Mermaid（后续单独立项）。

## 行为约定

### 一、渲染能力（`render.js`，纯函数、无 DOM 依赖）

1. 入口 `renderMarkdown(src, opts)` 新增选项：`anchors`（给标题生成 id）、`codeHighlight`
   （用 `code-highlight.js` 高亮围栏代码）、`decorate`（给代码块加语言头与复制按钮，仅预览）。
   全部默认 `false`，不传时既有语法输出与改动前逐字符一致（`lineMap` 语义不变）。
2. 嵌套列表：按缩进解析嵌套的无序/有序/任务列表；列表项可包含续行与嵌套块；紧凑列表仍输出
   `<ul><li>a</li>...</ul>`（不额外包 `<p>`），保持既有用例。
3. 嵌套引用：`>` 递归解析；GitHub Alerts `> [!NOTE|TIP|IMPORTANT|WARNING|CAUTION]` 输出
   `blockquote.alert.alert-<type>` 并带标题；未知类型按普通引用处理。
4. Setext 标题：段落后紧跟 `===`/`---` 识别为 h1/h2；单独 `---` 仍是分割线。
5. 脚注：`[^id]` 引用渲染为带锚点的上标链接；`[^id]: 内容` 定义从原位移出，文末统一输出
   `section.footnotes` 列表（含返回链接）。重复引用同一 id 复用编号。
6. 行内：`==高亮==` → `<mark>`；代码段内不解析；支持反斜杠转义常用标记；自动链接
   `<https://...>` 生成安全链接。
7. 表格：支持 `\|` 转义竖线与行内代码中的竖线；数据行缺列补空、多列截断；对齐语义不变。
8. 代码围栏：支持 ```` ``` ```` 与 `~~~`，info string 取第一段作为语言；未闭合围栏仍延伸到
   文末；默认输出与现状一致。
9. 标题锚点（`anchors: true`）：按 GitHub 风格生成 id（小写、空白转 `-`、保留中文、去标点），
   重复标题追加 `-1`、`-2`；空标题回退 `section-N`。预览内点击 `#id` 链接滚动到对应标题。
10. 安全基线不变：原文先转义、不解析原始 HTML；`javascript:/vbscript:/data:` 链接降级为文本；
    脚注 id、标题 id、语言名、链接地址均做属性转义。

### 二、代码块高亮与复制

11. 新增纯函数模块 `code-highlight.js`：`highlightCode(code, lang)` 返回带 `tok-*` 类名的 HTML，
    未知语言或不传语言时返回转义后的纯文本；覆盖常见语言（js/ts/jsx/tsx/json/html/xml/css/
    scss/rust/python/go/java/c/cpp/bash/sh/powershell/sql/yaml/markdown），先转义后着色，
    任何输入不抛错、文本往返一致。
12. 预览（`codeHighlight:true, decorate:true`）代码块显示语言标签与「复制」按钮；复制内容为
    代码块原始文本（含空白与未显示部分），优先 `host.copyText`，失败回退
    `navigator.clipboard.writeText`，都失败明确 toast 报错；成功按钮短暂变「已复制」。
13. 导出 HTML 使用 `codeHighlight:true`（不加复制按钮），并附带对应的 token 配色样式。

### 三、文内查找与 TOC 跟随

14. `Ctrl+F` 在预览可见（文档模式或编辑模式右侧）时打开查找条；源码模式下提示先切到含预览
    的模式。查找条含输入框、计数 `n/m`、区分大小写、全词、上一个/下一个、关闭按钮。
15. 搜索按预览 DOM 的文本节点匹配（不跨行内标签拼接），不区分大小写为默认；输入防抖 80ms；
    结果上限 2000 条，超出提示「仅显示前 2000 条」；无结果显示 `0/0`。
16. 命中包 `<mark class="find-hit">`，当前项加 `current` 并滚动到预览可见区域中部；
    `Enter`/`Shift+Enter` 或按钮切换当前项并循环；`Esc` 或关闭按钮清除所有标记。
17. 预览重渲染时先清除标记，若查找条仍开着则按当前查询重新执行；不修改文档内容与滚动联动
    的 `data-line` 结构（标记只包在文本节点内部）。
18. TOC 条目绑定标题 id；预览滚动时高亮当前章节（最后一条顶边不超过预览顶部 24px 的标题），
    切换模式/重渲染后保持一致。

### 四、阅读设置与主题

19. 顶栏新增设置按钮，打开阅读设置面板；选项：
    - 主题：`auto`（跟随 efto 明暗，默认）/ `light` / `dark` / `paper`（暖纸护眼）；
    - 字号：15 / 17 / 19 px（默认 15）；
    - 版心宽度：标准 780px / 宽 1000px / 铺满（默认标准，铺满仍保留两侧留白）；
    - 行距：紧凑 1.65 / 标准 1.85 / 宽松 2.1（默认标准）；
    - 对齐：左对齐（默认）/ 两端对齐；
    - 自动保存：开（默认）/ 关。
20. 设置持久化到 `localStorage` 键 `efto.markdown.prefs.v1`；损坏、缺字段、越界值回退默认值；
    存储不可用（隐私模式/配额）时仍应用本次会话并静默忽略写入失败。
21. 主题在首帧前由 `index.html` 内联脚本读取并设置 `html[data-theme]`，避免闪白；
    `auto` 模式跟随 `efto.isDarkMode()` 与 `prefers-color-scheme` 变化，其余模式覆盖应用主题。
22. 排版通过 CSS 变量作用在 `.paper` 上（`--md-font-size` / `--md-measure` /
    `--md-line-height` / `--md-align`），不影响顶栏、状态栏与导出 HTML 的既有样式。

### 五、编辑基础

23. 工具栏与快捷键插入统一走 `replaceSelection`：优先
    `document.execCommand('insertText', false, text)` 以保留原生撤销栈，失败才回退直接改
    `.value`；插入后仍触发 dirty/高亮/预览更新。
24. 编辑器内回车续列表（纯函数模块 `editor-ops.js`）：光标在 `-`/`*`/`+`、`1.` 递增、任务
    `- [ ]` 项行尾时，回车自动补同类前缀；空列表项回车清除该前缀（退出列表）；选区非折叠
    或不在列表项时不接管。
25. `Tab` 对选中行缩进 2 空格、`Shift+Tab` 反缩进最多 2 空格；无选区时 `Tab` 在当前行
    光标处插入 2 空格；`Shift+Tab` 行首无缩进时不改内容。
26. 自动保存：开启时，编辑后空闲 1.5s 且已有路径、未在保存中、非输入法组合态则静默写回；
    成功更新 dirty/lastDisk 并显示「已自动保存」，失败保持 dirty 并在状态栏报错（不弹
    toast 循环重试）；无路径的新文档不自动保存。`Ctrl+S` 始终立即保存。
27. 外部修改检测保持 2s/10s 轮询：检测到磁盘内容变化时，未 dirty 且未保存则自动重新加载，
    保留预览与编辑器滚动位置并提示「已自动重新加载」；dirty 时沿用现有横幅由用户选择
    重新加载/忽略。

### 六、性能

28. 预览更新改为 DOM 对账：把新 HTML 放进 `<template>`，与现有顶层子节点按索引用
    `isEqualNode` 比较，只替换变化的块、增删尾部差异，未变化的块保持原 DOM 实例。
29. 源码高亮改为按行增量：缓存上一帧每行原文与节点，只更新内容变化的行；行数变化时按需
    增删节点并修正后续 `data-line`，不重建整层 `innerHTML`。
30. 大文档阈值 200 KiB（按 `state.text.length` 字符数）：超过时源码层跳过 token 着色（仍输出
    转义纯文本 `.cline` 以维持行映射），编辑模式预览防抖从 120ms 放宽到 400ms；预览代码块
    高亮仍开启，但单个代码块超过 100 KiB 时跳过 token 化，仅转义显示。

## 边界与失败态

- 渲染器面对空串、`null`、未闭合标记、极端嵌套、超长单行、非法 UTF-16 均不抛错、不死循环；
  原输入的 HTML 一律转义。
- 脚注无定义时保留为普通文本；多个定义只取第一个；脚注节无脚注时不输出空容器。
- 查找条在空预览、空查询、全词模式下含正则元字符的查询均按字面量处理，不抛错；清除标记后
  预览 DOM 恢复原样（不残留空 `<mark>`）。
- 设置面板在窄窗（<420px）下不横向溢出；`localStorage` 抛错时使用内存态。
- 自动保存失败不静默成功：状态栏标红；外部自动重载失败沿用轮询静默重试。
- 复制失败明确提示；代码高亮遇到未知语言回退纯文本。

## 涉及文件

- `plugins/markdown/render.js`：语法扩展与新选项、标题 id、脚注、表格容错、代码块装饰。
- `plugins/markdown/code-highlight.js`（新增）：多语言 token 高亮纯函数。
- `plugins/markdown/editor-ops.js`（新增）：列表续行、行缩进纯函数。
- `plugins/markdown/highlight.js`：适配嵌套列表缩进行（不破坏既有文本往返）。
- `plugins/markdown/ui.js`：预览对账、源码增量、查找条、TOC scrollspy、设置面板与主题/排版、
  编辑操作 undo、自动保存、外部自动重载、大文档降级。
- `plugins/markdown/index.html`：设置/查找条 DOM、首帧主题脚本、加载新脚本、语言标签。
- `plugins/markdown/style.css`：主题（含 paper）、settings/find/code-head/alert/footnote/mark
  样式与 token 配色、响应式收窄。
- `plugins/markdown/efto-plugin.json`：版本 `0.2.0 → 0.3.0`，描述补充新能力。
- `plugins/markdown/tests/render-test.js`（追加用例）、`highlight-test.js`（追加用例）、
  `code-highlight-test.js`（新增）、`editor-ops-test.js`（新增）。
- `docs/help.zh-CN.md`、`docs/help.en-US.md`：Markdown 一节同步新行为与快捷键。
- `docs/verification.md`、`docs/macos-parity-todo.md`、`.agents/notes/implemented/feature/`。
- `plugin-sdk/efto.d.ts`：无宿主 API 变更，不动。

## 验收标准

1. `node --check plugins/markdown/{main,ui,render,highlight,code-highlight,editor-ops}.js` 全过；
   `node plugins/markdown/tests/run-all.js` 全绿，且既有 `render-test.js` / `highlight-test.js`
   原有用例不改仍通过。
2. 渲染新增用例通过：嵌套列表/任务、嵌套引用、Alerts（合法与未知类型）、Setext、脚注去重
   与文末节、`==highlight==`、反斜杠转义、表格转义竖线与行列补齐、`~~~` 围栏、`anchors`
   标题 id 与重名后缀、`codeHighlight` token 化与转义；默认选项下既有输出不变。
3. 代码高亮用例：文本去标签反转义后与源码逐字符一致（多语言+恶意 HTML+未知语言+空输入），
   只产出允许的 span/转义文本。
4. 编辑操作用例：无序/有序/任务项回车续行、空项退出、非列表不接管、Tab/Shift+Tab 选区缩进。
5. 无头 Edge 探针（静态页 + 驱动脚本）：设置修改后 `data-theme`/字号/版心/行距变化且
   `localStorage` 可恢复；`Ctrl+F` 查找计数正确、上下切换、Esc 清除标记；TOC 随滚动切换
   active；预览更新后未变化块的 DOM 节点引用保持不变；大文档阈值触发源码降级。
6. `cli plugins` 发现 markdown `0.3.0`；`cli plugin-run markdown md "# hi" --json` 仍返回
   `[ui→page:seed]`。
7. 帮助文档、verification、macos-parity-todo 与 Agent Note 已同步更新。

## 验证

1. **语法与全量单测**：`node --check plugins/markdown/{main,ui,render,highlight,code-highlight,editor-ops}.js`
   全部通过；`node plugins/markdown/tests/run-all.js` 输出 `4/4 个测试文件通过`：
   `render-test.js` 60 项、`highlight-test.js` 31 项、`code-highlight-test.js` 35 项、
   `editor-ops-test.js` 34 项。原有 `render-test.js` 27 项与 `highlight-test.js` 原有用例未修改且通过。
2. **渲染新增用例**：`render-test.js` 覆盖嵌套无序/有序/任务列表与续行、嵌套引用、GitHub Alert
   NOTE/WARNING 与未知类型按普通引用、Setext h1/h2 与单独 `---` 仍为分割线、脚注上标去重/文末
   小节与返回链接/定义移出原文/无定义保留/多定义取首个/无脚注不输出空容器、`==高亮==`、反斜杠
   转义、自动链接与属性转义、表格 `\|` 与行内代码竖线及缺列补空/多列截断、`~~~` 围栏、info
   第一段取语言、默认围栏输出不变、anchors 中英文 id/重名 `-1`/空标题 `section-N`/不传不输出、
   codeHighlight token 化与转义、decorate 语言头与复制按钮、无语言装饰、极端嵌套/超长单行不抛错；
   默认选项输出与原 27 项逐项一致。
3. **代码高亮用例**：`code-highlight-test.js` 35 项，22 种语言与恶意 HTML/未知/缺少/空/null/空白
   输入去标签反转义后与源码逐字符一致；未知语言无 span、js 产出关键字/字符串/注释/数字 token、
   token 类名均为 `tok-[a-z]+`、极端入参不抛错。
4. **编辑操作用例**：`editor-ops-test.js` 34 项，覆盖无序/`*`/`+`/缩进/有序递增（9→10）/任务
   续行（已勾选续为未勾选）、空无序/有序/任务项退出、非列表/非行尾/非折叠/空串/无空格不接管、
   无选区 Tab 插入 2 空格、无选区 Shift+Tab 反缩进最多 2 空格与行首无缩进不改、选区 Tab/Shift+Tab
   整行缩进与反缩进、选区结束在下一行行首不缩进下一行、操作形状可替换。
5. **无头 Edge 探针（临时静态服务器 + 桩 `window.efto` + iframe 驱动）**：
   `PROBE: 52/52 passed`。
   - 设置：选 `paper` 后 `data-theme=paper`、字号 17px、版心 1000px、行距 35.7px(2.1)、
     align justify；偏好写入 `efto.markdown.prefs.v1`，新 iframe 恢复且 UI 选中态正确；
     `auto` 跟随 `host.isDarkMode()` 深/浅；380px 下设置面板 `scrollW=318 clientW=318` 无溢出。
   - 查找：`1/4` 计数与 4 个 `mark.find-hit`，next/Enter/Shift+Enter/prev 循环；大小写 `1/1`；
     全词 `1/1` 对比默认 `1/6`；正则元字符 `(foo` 得 `0/0`；关闭清除 mark；重渲染重跑 `1/5`；
     Esc 清除且正文完整。
   - TOC：`data-toc-id` 为 `top,second,third`；滚到第二标题后 active=1（scrollTop=1577）；顶部 active=-1。
   - 对账：未变 H1 与段落 DOM 引用复用，尾部块替换且内容更新。
   - 大文档：224000 字符、`data-large=1`、tok 节点 0、`.cline` 8002 行、首尾 `data-line` 正确、
     `<b>` 转义；输入后 220ms 预览未更新、420ms 后更新。
   - 额外：打开文件后 1.5s 自动保存写入并清 dirty、状态「已自动保存」；未 dirty 外部变化自动
     重载并提示「已自动重新加载」；dirty 显示横幅；`host.copyText` 收到与 `pre code.textContent`
     相同的文本且按钮显示「已复制」；工具栏粗体包裹后原生 undo 恢复 `abc`；Enter 续行为 `- item\n- `。
6. **CLI**：`./target/debug/efto-cli.exe plugins` 输出含 `markdown v0.3.0`；
   `./target/debug/efto-cli.exe plugin-run markdown md "# hi" --json` 输出
   `{"enter_error":null,"errors":0,"events":[],"flush_error":null,"lines":["[ui] cli 模式无窗口，已忽略","[ui→page:seed] {\"text\":\"# hi\"}"],"logs":[],"ok":true,"running":true,"stopped":true}`。
   另 `pwsh -ExecutionPolicy Bypass -File scripts/verify.ps1` 退出码 0，末尾 `ALL CHECKS PASSED`。
7. **文档与 note**：`docs/help.zh-CN.md` / `docs/help.en-US.md` 的 Markdown 一节已同步渲染扩展、
   代码高亮复制、查找、阅读设置、编辑操作、自动保存与外部自动重载；`docs/verification.md` 追加
   「Markdown 插件 P0 阅读与编辑升级」实测与未验证边界；`docs/macos-parity-todo.md` 追加 macOS
   同步行（状态 `待同步`）；新增 Agent Note
   `.agents/notes/implemented/feature/2026-12-16-markdown-p0-reading-upgrade.md`。

未验证项：真实 WebView2 窗口内目视观感、真实宿主 `copyText`/剪贴板失败回退、IME 组合态自动保存
与 macOS 真机，详见 `docs/verification.md` 与 `docs/macos-parity-todo.md`。

## 开放问题

- 渲染器自研扩展还是引入第三方解析库？**默认：自研扩展**，理由：仓库要求离线纯静态、无打包器，
  且需保持先转义与精确控制 `lineMap`/选项兼容。
- 自动保存默认开关？**默认：开启（可设置关闭）**。
- 大文档阈值？**默认：200 KiB**。
- 图片粘贴/拖入、本地图片、文件夹浏览、文件监视、PDF 导出？**本次不做**，需要宿主能力与
  授权模型，列入 P1 单独立 spec。
