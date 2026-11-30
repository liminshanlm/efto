# ipmsg：输入框粘贴图片/文件、文件消息可复制路径与定位、离线设备按 IP 复检

- **Date**: 2026-11-30
- **Status**: done
- **优先级**: P1
- **相关**: `2026-11-22-ipmsg-plugin.md`、`2026-11-22-ipmsg-ip-probe-file-transfer.md`、
  `docs/plugin-development.md`（长驻服务模式）、`docs/macos-parity-todo.md`

## 背景与问题

`plugins/ipmsg` 现在只能通过输入框打字和「文件」按钮（`efto.pickFiles()`）发起内容，
有三处不够用：

1. 聊天工具里最常用的动作是直接 `Ctrl+V` 把截图或资源管理器里复制的一个/多个文件发出去，
   现在必须先去点按钮、在对话框里找路径。
2. 收到的文件只有一条纯文本回执（`收到文件：x.png（12.3 KB）\n已保存到 D:\...`），
   要拿路径得手动选中剪贴、要在资源管理器里看还得自己拼目录。
3. 设备列表里离线设备的 IP 只在它在线时才可见，人走了/OFF 之后没有任何复检入口；
   而 `service.js` 早就有按 IP 的 `hello` 探测（`/probe`），只是 UI 没接到离线项上。

## 目标与非目标

目标：

- 输入框内 `Ctrl+V` 能粘贴剪贴板位图与剪贴板里的文件（单选/多选），走既有文件传输通道发送。
- 收到的文件消息提供「复制路径」「在资源管理器中打开」；图片消息显示缩略图，点缩略图即定位文件。
- 离线设备（列表行与聊天头部）能一键按 IP 复检，成功即恢复在线并可直接发消息。

非目标：

- 不改宿主：不新增 `efto.*` 能力，不碰 Rust 侧，不需要重新编译 `efto.exe`。
- 不改传输协议：图片/文件都还是 `file-offer` + 字节流，不引入图片专用消息类型。
- 不做拖拽注入（`cmds[].type=over` 宿主未实现），拖拽仍走 UI 的 `onFileDrop`。
- 不做剪贴板里「网页上的图片 URL」抓取，只处理位图与本地文件。

## 行为约定

1. **粘贴入口**：焦点在消息输入框时按 `Ctrl+V`，且剪贴板满足以下任一条件才拦截；否则保留
   textarea 的默认文本粘贴行为。
   - 剪贴板 `types` 含 `Files`（资源管理器复制的文件）→ 按文件粘贴，保留原文件名与原路径；
   - 否则 `items` 里有 `image/*`（截图、画图工具复制的位图）→ 按图片粘贴，由
     `efto.pasteImage()` 落成临时 PNG，再复制为插件自己的独立文件名后发送。
2. **粘贴的多文件按现有队列逐个发**：一个文件一条消息，顺序与剪贴板顺序一致。
3. **没有选中联系人时粘贴**：提示「请先选择联系人」，不发任何字节。
4. **图片落盘命名**：复制到 `%TEMP%\efto-ipmsg\pasted-image-<yyyyMMdd-HHmmss>.png`。
   不复用 `%TEMP%\efto\clipboard.png`——那是固定名，下一条粘贴会覆盖上一条，
   而文件可能还在 outbox 里等对方授权。
5. **文件消息的操作项**：消息气泡下方给「复制路径」与「在资源管理器中打开」两个动作；
   收到的文件（`inbox.file`）与本地发出的文件都提供。点击复制用宿主 `efto.copyText`，
   定位用 `efto.shellShowItemInFolder`。
6. **图片缩略图**：消息若带文件且扩展名属 `png/jpg/jpeg/webp/gif/bmp`，气泡内先占位再异步
   取图；缩略图取不到（文件已被移动/过大）就不显示图，只留文件名与操作项。
7. **离线设备复检**：离线设备行（hover 显形）与聊天头部「检测在线」都调用既有
   `/probe {ip}`；成功则该设备回到在线列表，失败按 `probe` 返回的原文提示。
8. **离线设备的 IP 来源**：会话记录里持久化该设备最后一次已知 IP；没有 IP 的离线会话
   不显示检测入口（历史数据没有地址，不能凭空猜）。

## 边界与失败态

- 剪贴板为空、只有文本、只有 HTML 片段：不拦截，交回 textarea。
- 剪贴板里的文件在粘贴瞬间已被移走：该条明确提示「文件不存在或无法读取」，不发。
- PowerShell 不可用或读剪贴板超时：提示「读取剪贴板文件失败」并保留文本粘贴不生效的原状，
  不静默当成功。
- `efto.pasteImage()` 在 CLI 宿主不可用：错误原文透出，不改写成「操作失败」。
- 消息服务未启动时粘贴：与点「发送」一致，提示「消息服务尚未启动」。
- 收到的文件后来被删除：定位动作由宿主报错，用 toast 透出，不静默。
- 缩略图超过宿主 `imagePreview` 的大小上限：返回空字符串，按"取不到"处理。

## 涉及文件

- `plugins/ipmsg/ui.js`：粘贴监听、文件消息渲染与操作项、缩略图请求与缓存、
  会话 IP 持久化、离线检测入口。
- `plugins/ipmsg/main.js`：`clip-image` / `clip-files` / `thumb` 三条 UI 请求的处理。
- `plugins/ipmsg/clip.js`（新增）：被 `efto.node.run` 调用的两个小工具——复制图片、
  读剪贴板文件列表（经 PowerShell 读 CF_HDROP）。
- `plugins/ipmsg/service.js`：文件回执消息带上结构化 `file {path,name,size}`。
- `plugins/ipmsg/index.html` / `style.css`：聊天头部检测按钮、文件块与缩略图样式。
- `plugins/ipmsg/efto-plugin.json`：版本号与描述。
- `docs/verification.md`、`docs/macos-parity-todo.md`。

## 验收标准

1. 复制一个位图（截图）后进插件、焦点在输入框按 `Ctrl+V`：剪贴板位图落成独立 PNG 并发出，
   消息里出现缩略图，路径在 `%TEMP%\efto-ipmsg\` 下且两次粘贴文件名不同。
2. 资源管理器里复制 2 个文件后粘贴：两条消息按顺序发出，文件名与原文件一致。
3. 只复制纯文本时按 `Ctrl+V`：textarea 正常粘贴文本，不触发发文件。
4. 收到文件后消息气泡有「复制路径」「在资源管理器中打开」；复制得到落盘的完整路径，
   定位能在资源管理器里选中该文件。
5. 图片消息显示缩略图；文件被删后缩略图不显示，其余信息仍在。
6. 让设备离线（关掉对端服务）后：列表行 hover 出现「检测」、聊天头部出现「检测在线」；
   重新启动对端后点检测 → 设备回到在线、可直接发消息；IP 不可达时有明确失败提示。
7. `node --check` 四个 JS 通过；既有单机端到端脚本（含文件收发的 19 项）仍全 PASS。

## 验证

见 `docs/verification.md`「局域网消息插件 ipmsg」小节的「输入框粘贴、文件消息操作项、离线按 IP 复检」
一段。`plugins/ipmsg/tests/run-all.js` 一次跑完 6 个测试文件、102 项判据：

| 验收标准 | 证据 |
| --- | --- |
| 1 位图粘贴落成独立 PNG | `main-test.js`：两次 `clip-image` 得到不同文件、第一次未被覆盖、落在 `%TEMP%\efto-ipmsg`、文件名带 `pasted-image-` |
| 2 多文件粘贴按序发 | `ui-test.js`：`clipboardHasFiles` 识别 `Files`；`clip-test.js`：过滤失效路径后按序返回；`service-test.js`：`/sendfile` 落盘字节一致 |
| 3 纯文本不拦截 | `ui-test.js`：`clipboardHasFiles({types:['text/plain']}) === false`、`clipboardHasImage` 对文本 item 为 false |
| 4 文件消息复制路径 / 定位 | `service-test.js` 证明回执带 `file.path`；`render-test.js` 守住列表 DOM 复用（离线检测入口依赖 hover 不被轮询清掉）；无头 Edge 截图核对了两个动作按钮的版式；真实点击未在宿主窗口复测 |
| 5 缩略图与失效降级 | `main-test.js`：存在→data URL、缺失→空串无异常、二次命中缓存；截图核对了两套主题下的缩略图与文本文件降级版式 |
| 6 离线复检 | `service-test.js`：不广播的对端初始不在 `peers`，`/probe` 后 `online:true`，非法 IP 明确报错；`ui-test.js`：离线会话保留最后 IP、无 IP 会话不给入口；`render-test.js`：离线行渲染出「检测」按钮、在线行与无 IP 行都不渲染 |
| 7 `node --check` + 既有端到端 | 四个 JS 全部通过；`service-test.js` 覆盖原文件收发链路（`file-offer` → 落盘 → 回执） |

`clip.ps1` 另做过实机验证：用 `Clipboard::SetFileDropList` 放两个真实文件后运行脚本，
输出 `{"files":["...a.txt","...b.txt"],"error":""}`。

界面版式用无头 Edge 加载插件真实 `index.html` + `style.css` + `ui.js`（注入桩 `window.efto`
与 `fetch`）分别核对了深色/浅色 × 在线/离线四种组合，期间发现并修掉三处缺陷：
文件气泡被长路径撑满、侧栏列表整表重建导致 hover 的「检测」按钮点不中（含一版漏摘旧节点
造成的重复行）、消息区每次轮询整段重建导致滚动位置与文字选区被清掉（含签名漏带在线状态
导致离线提示不刷新）。详见 `docs/verification.md` 同名小节。

## 开放问题

- 剪贴板里存的是「网页图片链接」（HTML `<img src>`）：本次按非目标不处理，只有文本被粘贴。
- 一次粘贴超过 20 个文件：沿用 outbox 上限语义，超出部分随队列裁剪，不额外提示
  （与现有「暂存上限 20」一致）。