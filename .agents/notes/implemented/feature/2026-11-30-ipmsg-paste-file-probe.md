# ipmsg：输入框粘贴图片/文件、文件消息操作项、离线设备按 IP 复检

- **Date**: 2026-11-30
- **Status**: done
- **相关**: `docs/specs/2026-11-30-ipmsg-paste-file-probe.md`、`docs/verification.md`、
  `docs/plugin-development.md`、`docs/macos-parity-todo.md`、`2026-11-22-ipmsg-plugin.md`、
  `2026-11-22-ipmsg-ip-probe-file-transfer.md`

## 为什么这么改

三个诉求（粘贴图片/文件、文件消息可复制路径与定位、离线设备按 IP 复检）都落在插件里，
宿主零改动。关键是三个"看起来用宿主 API 就能做"的地方，实测都有边界：

1. **`efto.pasteImage()` 落的是固定文件名** `%TEMP%\efto\clipboard.png`。直接把这个路径丢给
   `/sendfile` 会踩一个很难复现的坑：文件可能还在 outbox 里等对方同意，下一条粘贴就把它覆盖了，
   对方最终收到的是第二张图。所以 main 侧落盘后再复制成
   `%TEMP%\efto-ipmsg\pasted-image-<yyyyMMddHHmmss>-<serial>.png`，`serial` 兜住同秒内的多次粘贴。
2. **webview 拿不到资源管理器复制出来的文件路径**。`clipboardData.files` 在 WebView2 里只给不透明
   `File` 对象，`efto.pasteImage` 只管位图。唯一可靠的路子是回服务端用 PowerShell 读 CF_HDROP
   （`clip.ps1`，`-STA` + WinForms `Clipboard.GetFileDropList`），只输出一行 JSON。
3. **剪贴板读取必须能明确失败**。`clip.ps1` 起不来、被 ExecutionPolicy 挡住、或被安全软件拦时，
   不能把"读不到"当成"剪贴板是空的"——那是两件不同的事。所以 `readClipboardFiles` 把
   stderr 原文透出，UI 显示"读取剪贴板失败：<原文>"。

离线复检不需要新协议：`service.js` 早就有 `/probe`（TCP `hello`，自定义端口）。缺的只是
"离线会话手里有没有 IP"。原本会话只存 `{name, messages}`，掉线后 `ip` 就丢了，所以：
`threads[id].ip` 在每次 `apply()` 时从在线 peer 抄最后一次已知 IP 并落 kv。没有 IP 的历史会话
不显示检测入口——不能凭空猜地址。

## 踩到的坑

- **安装副本不是拷贝，是目录联接**。`~/.efto/plugins` 是 `E:\workspace\efto\plugins` 的
  Junction，`Remove-Item -Recurse ~/.efto/plugins/ipmsg/tests` 直接把工作区里的 `tests`
  删了。教训：对安装目录做删除前先看 `LinkType`；同步安装副本这件事对插件根本不需要做。
- **沙箱里 Node 起不了子进程**（`spawn EPERM`，管道和 fd 两种 stdio 都试过）。这让
  `clip.ps1` 的端到端、以及"真起 service.js 验证 /clipboard 能拿到文件"都做不了。
  对策分两层：`main-test.js` 用 `vm` 在隔离上下文里跑 `node -e` 的代码文本（argv/stdout
  按宿主的语义构造），`clip-test.js` 把 `readClipboardFiles` 的源码切出来只替换 `execFile`。
  被测的仍是生产代码文本，只是宿主边界被替换——这一点必须在 verification 里写清。
- **`/probe` 的 addr 断言一开始写错了**：端口是测试里改写的 24399，断言却按 24299 匹配。
  测试替身改写端口后，断言必须跟着用常量而不是字面量。
- **插件目录不一定可写**。`service-test.js` 最初把运行目录放在 `tests/.run`，沙箱下
  `mkdir EPERM`。改成系统临时目录后既可写也不脏工作区。

## 顺手改掉的两个隐患

- 粘贴监听原来挂在 `document` 上：在侧栏"按 IP 查询"输入框里粘贴一个文件也会触发发文件。
  改成只挂在消息 textarea 上。
- `pasteBusy` 在 main 回复丢失（窗口被关、宿主忙）时会永久为 true，之后所有粘贴都静默失效。
  加了 20s 兜底：超时清标记并清 `pasteBusyId`。

## 无头渲染核对挖出的两个真问题

宿主窗口在本会话里渲染全黑（WebView2 起不来），于是改用无头 Edge 直接加载插件真实页面
（注入桩 `window.efto` 与 `fetch`、造两套会话数据）截图核对版式。这一步很值：

1. **文件气泡被长路径撑满**。`.bubble.has-file` 原本写 `max-width: 100%`，
   而 `.file-path` 是 `monospace` + `white-space: nowrap`——真实的临时目录路径有 80+ 字符，
   气泡直接顶到聊天区一半宽。改成固定 `320px` 上限后路径按既有 `text-overflow: ellipsis` 截断。
2. **侧栏「检测」按钮点不中**。`renderPeers()` 原先每 800ms `innerHTML = ''` 整表重建，
   而离线行的「检测」按钮靠 `:hover` 从 `width: 0` 展开——重建会清掉 hover 状态，
   按钮闪闪缩缩，用户实际上很难点中。改成按行签名（name|ip|online|待同意|未读）复用 DOM，
   签名不变就保留原节点。**第一版改漏了"换节点时摘掉旧节点"**，截图里立刻出现重复行，
   补 `removeChild` 后正常；`render-test.js` 里专门留了「不留旧副本」用例守住这个坑。
3. **消息区同样在整段重建**。`renderMessages()` 每次调用都 `innerHTML = ''` 且无条件
   `scrollTop = scrollHeight`。轮询 800ms 一次，意味着：往回翻历史的人每隔 0.8 秒被拽回底部，
   正在选中消息文字的人选区被清掉，缩略图每回来一张也重排一次。改成按签名短路
   （会话 id + 条数 + 末条时间 + 待发条数 + 在线状态），并记住"是否贴在底部"再决定跟随；
   缩略图走 `applyThumb` 只补对应那张 `<img>`。写 `messages-test.js` 时又抓到签名漏了在线状态，
   导致"对方当前离线"的空会话提示不刷新——补进签名后通过。

教训：这类"每帧重建列表"的写法，只有在用鼠标真 hover、真滚动、真选中文字，或至少做好
DOM 引用断言与滚动位置断言时才会暴露。单看代码是看不出来的。

## 验证到哪一步

```
node --check plugins/ipmsg/{main,service,ui}.js            OK
node plugins/ipmsg/tests/run-all.js                        6/6 文件，102 项全 PASS
clip.ps1 实机（SetFileDropList 放两个文件）                 读回两条完整路径
无头 Edge 渲染真实页面（深色/浅色 × 在线/离线）              版式已核对，三处问题已修
cli plugins                                                ipmsg v0.3.0 被识别，无 problems
```

**没验证**：宿主窗口里真实 `Ctrl+V`（沙箱起不了子进程，`/clipboard` 只能验到"明确报错"）、
截图粘贴的端到端观感、侧栏「检测」按钮的真实鼠标点击手感（截图用的是等效 CSS 类）、
点「检测」后设备挪回在线列表的视觉变化、同 IP 不同 hostname 的会话迁移。
这些需要在能起 GUI 且不被沙箱限制的会话里补。