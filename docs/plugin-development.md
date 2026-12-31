# 插件开发指南（第一阶段）

面向第一次写 efto 插件的人。约定：**本文只写实际实现了的东西**，未实现的会明确标注。

## 1. 目录与清单

插件只有一个清单：`efto-plugin.json`，运行时只暴露 `efto.*`（UI 页面里是 `window.efto`）。

```
my-plugin/
  efto-plugin.json 清单（必需）
  main.js | main.ts  后端逻辑（可选）
  index.html       UI 页面（可选）
  preload.js       UI 前置脚本（可选，第一阶段仅识别、不执行）
  logo.png         图标（新建插件必须提供：正方形透明底，建议 256×256）
```

清单最小可用形式：

```json
{
  "name": "my-plugin",
  "version": "1.0.0",
  "main": "main.js",
  "ui": "index.html",
  "platform": [{ "os": "win32" }],
  "cmds": [
    { "type": "input", "label": "我的插件", "cmd": "my" },
    { "type": "over",  "label": "处理文件", "platform": [{ "os": "win32" }] }
  ]
}
```

| 字段 | 说明 |
| --- | --- |
| `name` | 插件 id（必填，全局唯一，重复时后加载者被忽略） |
| `main` | 后端入口。写 `main.js` 但目录里只有 `main.ts` 时，宿主自动回退到 `.ts` 并提示 |
| `ui` / `index` | UI 页面，默认探测 `index.html` / `dist/index.html` / `ui/index.html`（两个字段等价） |
| `platform` | 插件级平台限定 `[{ "os": "win32" }]`（`win32` / `darwin` / `linux`），不写表示全平台。不匹配的插件仍出现在 `cli plugins`（标注"不支持当前平台"），但不进搜索、不能被唤起，运行入口报 `unsupported_platform` |
| `cmds[].type` | `input`（关键字后接输入） / `over`（内容覆盖） / `regex` / `word`；未知值按 `input` 处理，不会报错 |
| `cmds[].cmd` | 触发词，缺省等于 `label`；两者都可作为搜索关键字 |
| `cmds[].platform` | 同插件级 `platform`，只限定这一条 cmd 的可见性 |
| `fileTypes` | 可打开的扩展名数组，例如 `["md", "markdown"]`。宿主统一成小写、去掉前导点，用于系统「打开方式」与 `efto.exe --open-file` 路由；不写表示不参与 |
| `engines.efto` | 宿主版本要求，例如 `">=0.1.0"`。只支持单条比较 `>=` `>` `<=` `<` `=`（省略操作符等价 `=`，可写 `x.y` 缺省段按 0）；`^`/`~`/`||` 等写法会被判为不兼容并报错。不写表示不限制。**不满足时插件仍出现在 `cli plugins`（标注"宿主版本不匹配"），但不进搜索、不能被唤起**，`plugin-run` 报 `host_version_mismatch` |
| `permissions` | 需要的宿主能力，例如 `["network", "clipboard"]`。**不写 = 旧版插件（待审）**：受控能力一律被拒绝，直到在清单里声明并在 设置 → 插件 里确认。显式写 `[]` = 声明"不需要任何受控能力"（不是待审）。通过来源校验的自带插件**默认开放**其声明范围，不用手动确认。未知取值会**直接让清单解析失败** |
| `actions` | 结果动作声明（spec 2026-12-26-unified-actions），宿主**只读清单不运行插件**：`[{ "id": "file.shred", "title": "彻底删除", "targets": ["file"], "permission": "exec" }]`。用户执行时 `onPluginEnter` 收到 `code = "action:<id>"`、`payload` 为目标载荷。`id` 必须全局唯一（与内置或其它插件重复会被拒绝注册） |
| `accepts` | 接受哪些跨插件传递的内容类型（`text` / `file` / `image`，spec 2026-12-26-plugin-pipeline）。空/不写 = 不接受任何传递（不会出现在「下一步」候选里）。未知取值会让清单解析失败 |

### 轻量串行工作流（`efto.workflow`，官方插件 `workflows`）

把 1–10 个**固定目录里的文本变换**按顺序组合 —— 首版不做分支、循环、定时或任意脚本。

```ts
const st = efto.workflow.state();   // { catalog: [...], max_steps: 10, workflows: [...] }
efto.workflow.save({               // 校验不过会抛错，且不写入
  name: '整理文本', trigger: 'zw',
  steps: [
    { action: 'wf.trim', input: { kind: 'constant', text: '  hello  ' } },
    { action: 'wf.upper', input: { kind: 'previous' } }
  ]
});
const out = efto.workflow.run('整理文本');   // { steps, ok, output, failed_at?, cancelled }
```

可编排目录：`wf.upper`（转大写）/ `wf.lower`（转小写）/ `wf.trim`（去首尾空白）/
`wf.json.pretty`（格式化 JSON，非法 JSON 即失败）/ `wf.length`（统计字数）。

规则：**模型、校验与执行都在宿主**（`core/src/workflow.rs`）——
- 保存时校验名字/触发词/同名冲突/保留词/步数 1–10/未知动作/**自引用**/第一步用 `previous`/空常量；
  任一条不过就报错**且不写入**。
- 运行前**逐步复核权限**（`workflow.*` 归 `context` 权限）；**失败、撤权或取消立即停**：
  后续步骤不执行、不重试、不回滚（首版步骤无副作用）。
- 落盘 `~/.efto/workflows.json`；插件只做界面，不自己执行步骤。
- 编辑入口：设置 → 工作流（`frontend/settings.html` 的 `#page-workflows`），或插件空状态自动切到该页
  （空状态调用 `efto.broadcast('settings:page', 'workflows')`，设置窗口监听后显示并切页）。
  编辑器只对已保存版本试运行；`workflow_state` 带 `template`（`wf.trim → wf.json.pretty`）；
  `workflow_replace` 可带 `previous_name` 完成改名。

### 跨插件显式内容传递（`efto.pipeline`）

单步、手动：插件 A 提交一个带类型的结果 → 用户从「下一步」里选接收方 B → B 领取**一次**。
**不自动串联，不开放任意插件互调。**

```ts
// 生产者 A：提交文本（或 file / image 的路径引用）
const offer = efto.pipeline.offer({ type: 'text', text: '要交给下游的内容', label: '翻译结果' });
efto.output([{ title: '翻译结果', copy: '要交给下游的内容', offerId: offer.id }]);

// 接收者 B（清单里写 "accepts": ["text"]）：
const got = await efto.pipeline.take(Number(info.payload));   // → { type: 'text', text: '要交给下游的内容' }
```

规则：

- **接收方必须先声明** `accepts`；不匹配的插件不会出现在 `receivers` 里，硬要 `take` 会报
  「没有声明接受 X 类型」。
- **一次性引用**：有效期 60 秒；`take` 成功后引用立即消失，再次领取报「不存在」。
  取消、过期、生产者被停用/卸载都会让引用失效（挂起的 `take` 拿到明确错误）。**禁止跨插件重放**：
  不是用户选定的接收方去领会被拒绝。
- **文本上限 1 MiB**；文件 / 图片传的是**路径引用**，不复制、不移动、不改写原件，且路径必须是
  用户挑选/拖入过的，或插件目录内的（否则报「路径未获授权」）。
- **正文不进日志**：宿主只记 id / 类型 / 字节数；前端拿到的状态也不含正文。
- 权限：`pipeline.offer` / `pipeline.take` 需要清单声明 `context` 权限并获批。

#### 下一步菜单与接收入口（冻结契约，spec 2026-12-27-pipeline-next-menu）

用户在结果上按 `Tab` 打开「下一步」：只列出兼容（`accepts` 含该类型）、已启用且**有后端 `main`**
的接收方，以及来源插件与标签。↑↓ 选择、Enter 或点击确认、Esc 取消（引用按 ID 失效）并恢复来源结果；
没有候选时菜单说明原因（没有已启用且接受该类型的插件 / 没有可继续提交的内容 / 当前内容来自其他插件）。

- **唤起入口**：用户选定接收方后，宿主先复核来源可用、接收方可用且非自身、`accepts` 含该类型、
  接收方的 `context` 权限获批，再做 `pipeline_bind`，按既有插件生命周期（必要时启动 isolate、有 UI 则开窗）
  **只唤起目标一次**：`onPluginEnter(info)` 收到 `info.code === "pipeline:take"`、
  `info.payload` 为引用 ID 的十进制字符串（如 `"3"`）。**菜单与唤起都不传正文或路径**。
- 接收方在 `info.code === "pipeline:take"` 时自己调用 `efto.pipeline.take(Number(info.payload))`
  领取**一次**：`{type:'text', text}` / `{type:'file', path}` / `{type:'image', path}`。
  若接收方先调用了 `take` 挂起等待，用户选定后宿主直接结算，**不会**再触发 `pipeline:take`。
- 重复选定同一接收方（双击 / 重复点击）只唤起一次；已交给其他接收方的引用不能再改交。
- **释放与提示**：过期（60 秒）、权限不足 / 撤权、未声明 `accepts`、来源或接收方停用、接收方没有后端
  入口、唤醒启动失败，都会**释放对应引用**（挂起的 `take` 立刻拿到明确错误），并在主窗口提示原因；
  日志只写引用 id / 类型 / 字节数，**不写正文与路径**。
- **事件**：每次 offer 创建、绑定、消费、取消、过期、停用释放，宿主向主窗口发 `pipeline:changed`：
  `{ event: "offer"|"bind"|"consumed"|"cancel"|"expire"|"drop"|"release", offer_id, reason, state }`；
  `state` 为 `{ offer_id, from, from_name, kind, label, bytes, age_secs, remaining_secs, ttl_secs, bound_to, launched, receivers }`
  （**永不含正文与路径**），引用不存在时为 `null`。offer ID 绑定到**来源插件**（`pipeline_next(plugin)`），
  不会用当前全局最新值顶替。

### 插件权限（`permissions`）

宿主能力有授权边界（不是 OS 沙箱，见 `docs/specs/2026-12-26-plugin-grants.md`）。
清单里按能力列出，取值与受控入口：

| 权限 | 受控入口 |
| --- | --- |
| `network` | `efto.ai.chat` / `efto.ai.ocr` / `efto.ai.models` |
| `exec` | `efto.exec` / `efto.node.run` / `efto.python.run` / `efto.hosts.save`（含提权写 hosts）/ `efto.hosts.path` / `efto.hosts.read` |
| `file` | `efto.file.read/write/saveAs`（UI 侧）、`efto.shellOpenPath` / `shellShowItemInFolder` / `openExternal` / `efto.redirect`（url 模式） / `efto.imagePreview`（按路径读盘，含本地图片预览） |
| `clipboard` | `efto.copyText` / `pasteText` / `pasteImage` / `sendToFocusWindow` |
| `context` | 从宿主接收上下文（选区 / 默认输出） |
| `ui` | `efto.ui.showList` / `showForm`（弹宿主共享视图窗口） |

规则：

- **执行端统一拒绝**未声明、未授权、已撤销三种情况，错误文案各不相同（「未在清单声明」/
  「尚未授权」/「内容已变化需重新确认」），JS 通道与 UI IPC 通道走**同一张能力表**。
- **可信自带插件**。安装位置与内嵌清单匹配、官方签名更新已确认或显式登记开发目录时，默认开放清单声明的权限，包括新增权限。用户撤销和禁用的权限仍保留。无法核对旧版声明时只保留已授部分，提示复核。
- **开发目录**。用 `efto-cli plugin-trust ai-chat E:\workspace\efto\plugins\ai-chat` 信任当前生效的单个插件。
  绑定保存在本机 `~/.efto/trusted-development.json`，按真实路径和构建清单 ID 校验。上层目录联接可以使用，但改指其他位置后信任失效。
  只登记完全受自己控制的目录，能修改该目录的人也能添加新的权限声明。修改源码后重载插件。
  用 `efto-cli plugin-trust ai-chat --revoke` 移除目录信任。该命令不删除已有手动授权。如需停用全部权限，请用 `efto-cli plugin-grant ai-chat --revoke`。
- 第三方和未通过校验的副本按 **插件 ID + 内容摘要** 授权。仅名称相同不享受默认权限。
- 旧插件（清单里**没写** `permissions` 字段）进入待审状态，设置页给出迁移说明
  （`declared_present=false`），不会静默全放行。
- **撤销压过默认开放**：撤销会在 `plugin-grants.json` 里留一条 `revoked` 标记（跨内容摘要保持），
  随附插件撤销后重启仍保持撤销，直到重新确认（`plugin-grant <id> --permissions …` 或设置页确认）
  才恢复；第三方插件撤销同理。
- **非交互 CLI 不弹窗、不挂起**：无授权直接返回明确错误并提示去设置页确认或用
  `efto-cli plugin-grant <id> --permissions a,b` 批准。
- 授权管理：设置 → 插件 的「权限」区块逐项勾选后「确认授权所选范围」/「撤销授权」；
  CLI 为 `plugin-grant`（无参数列出全部，含 `default_granted` 随附身份、`default_open`
  此刻实际默认开放、`pending_review` / `revoked` 字段；`--permissions` 批准，`--revoke` 撤销）。
  `trust_source` 显示来源。已授权时可撤销，待审时提供确认入口。
- 不受控的通道（明确列出）：DB / KV、`efto.output`、`notify`、`ui.showUI` / `ipcMessage` /
  `postMessage`、`module.resolve`、`search.setItems`、`broadcast`、`getPath` 等 —— 这些默认放行，
  其中的原生能力（exec / node / python / hosts / 文件读写 / AI）**已经**按上表受控。

### 用插件打开文件（系统「打开方式」）

插件声明 `fileTypes` 后，Windows 上设置 → 插件 里该插件会出现「注册到「打开方式」」按钮
（macOS 没有这套注册表机制，宿主 `assoc::register` 明确报错，设置页按
`platform_info.features.file_assoc` 隐藏按钮，只保留「可打开 .md」这类说明）：

- 写入 `HKCU\Software\Classes\efto.<name>`（默认值 = 显示名、`DefaultIcon`、`shell\open\command`），
  并在每个 `.md` 等的 `OpenWithProgids` 下登记 `efto.<name>`；**免管理员、不改默认程序**，
  「取消注册」只删 efto 自己写的项。
- 注册的命令行是 `"<efto.exe>" --open-file "%1" --plugin "<name>"`。用户从资源管理器选中后：
  - 已运行实例由单实例机制接管，不会开第二个进程；
  - 宿主按 `--plugin`（缺省时按扩展名）找到插件，以 `cmd = "open-file"`、`payload = 文件绝对路径`
    调用 `onPluginEnter`。
- 插件侧判断 `info.code === 'open-file'`，用 `info.payload` 拿到路径；再按自己的 UI 协议
  把路径推给页面（markdown 插件用 `efto.ipcMessage('open-file', { path })`，并在 `init` 握手时补发一次）。
  宿主会把该路径**自动授权给这个插件**（等同拖入），所以插件的 `efto.file.read/write` 能直接读写它。
  插件 UI 窗口会被显式提到前台并激活（跨进程唤起时 Windows 前台锁会拦下普通的 `show/focus`）。

```js
efto.onPluginEnter((info) => {
  if (info.code === 'open-file') {
    efto.showUI({ title: 'Markdown', width: 1120, height: 760 });
    efto.ipcMessage('open-file', { path: String(info.payload) });
    return;
  }
  // 普通触发词…
});
```

### 打包与分发

插件目录本身就是分发包：`scripts/package-plugins.ps1` 会把 `plugins/<name>/` 压成
`dist/plugins/<name>-<version>.zip`（zip 根是插件目录，不是 `plugins/` 这一层）。安装有两条路：

- 设置 → 插件 → 导入，选 zip（宿主会深度优先收集包内所有插件根，支持单个包带多个插件）；
- 直接解压到 `~/.efto/plugins/<name>/`，或用 `EFTO_PLUGIN_DIRS` 指向你的开发目录。

升级时同名目录覆盖即可；用户目录的同名插件优先于 exe 同级 `plugins/`。

### 没有 UI 时怎么反馈

- **有输出**：调用 `efto.output(rows)`，结果内联到搜索框下方列表（与文件检索行一样），**搜索框不收起**。
- **没输出**：只做通知/复制等副作用（例如 `efto.showNotification`），宿主在等待窗口结束后**收起搜索框**。

```js
exports.onPluginEnter = ({ payload }) => {
  efto.output([
    { title: '复制时间戳', subtitle: String(Date.now()), copy: String(Date.now()) },
    { title: '打开项目目录', subtitle: 'D:\\work', open: 'D:\\work' }
  ]);
};
```

行格式：`{ title, subtitle?, copy?, open? }`，`copy` / `open` 至少给一个；单次最多 50 行，任何一行不合法都会整批报错。
`copy` 行单击即复制；`open` 行双击打开。

### 放在哪里才会被找到

按顺序搜索这些目录：

1. `settings.json` 里的 `plugin_dirs`
2. 环境变量 `EFTO_PLUGIN_DIRS`（`;` 分隔，开发时用这个最方便）
3. `~/.efto/plugins`（默认，也是设置页"导入插件"的落点）

目录本身是插件、或它的**一层/两层子目录**是插件，都会被识别（支持 monorepo 的 `packages/xxx` 布局）。改动后按 `Alt+R` 重建索引，或到设置页点"重建索引"。

## 2. 运行模型

- 每个插件一个线程、一个 V8 isolate、一个 context。插件死循环只会拖住它自己。
- `main.js` 里**没有 DOM**，也不是 Node：`require('fs')` / `process` / `Buffer` 都不存在。裸模块名会直接报错并给出解释。
- **模块格式是 CommonJS**：入口与被 `require` 的模块都在函数作用域里执行，因此写
  `require('./lib/x')` / `exports.f = ...` / `module.exports = {...}`，**不要**写 `import`/`export`。
  检测到 ESM 语法会直接报一条带你该怎么做的消息（而不是让 V8 抛 `Illegal...`）：
  ```
  main.ts 用了 ESM 的 import 语法。插件入口与被 require 的模块都在 CommonJS 作用域里执行：
  请把 `import x from './a'` 改成 `const x = require('./a')` …
  ```
- 相对路径 `require('./lib/x')` 可用，扩展名按 `.js .mjs .cjs .json .ts .mts .cts` 与 `index.*` 顺序解析；
  被 require 的 `.ts` 同样由宿主转译，`.json` 自动包成 `module.exports = {...}`。
- 有 `index.html` 时，UI 是**另一个 webview 窗口**，通过 `efto://` 协议从插件目录加载页面，SDK 由宿主注入（页面里不需要引任何 script）。

```
UI 页面 ──efto.ipcMessage(name,data)──▶ 宿主 ──▶ main.isolate(onMainMessage)
UI 页面 ◀──────efto.onMessage(name, cb)─────宿主──────efto.ipcMessage / broadcast
```

## 3. API

插件只有 `efto.*`（没有其他全局对象，写了会直接 ReferenceError）。

```js
exports.onPluginEnter = ({ payload }) => {};
exports.onMainMessage = (msg) => {};
efto.showNotification('hi');
efto.output([{ title: '42', copy: '42' }]);
```

`efto.onXxx(cb)` 与 `exports.onXxx = cb` 两种写法都支持，会被合并登记，同一个事件可以有多个处理函数。

### 已实现的能力

| 分类 | API | 备注 |
| --- | --- | --- |
| 生命周期 | `onPluginEnter` `onPluginOut` `onMainMessage` `onMessage` `onWindowHide/Show` | `Enter` 的 `payload` 是关键字之后的输入；`code === 'open-file'` 时是待打开的绝对路径 |
| **内联输出** | `efto.output(rows)` | 行格式见第 1 节，调用后搜索框保持可见 |
| 存储(旧) | `kv.get/set/remove/all/keys/size/clear` | KV，值为任意 JSON |
| 存储(新) | `db.put/get/remove/bulkGet/bulkPut/allDocs/info/changes/changeEmitter` | 文档形式（`_id`/`_rev`），底层就是上面那套 KV，`_rev` 自动递增 |
| 外部程序 | `exec({ name, args, timeoutMs })` → Promise | 只认白名单名字（目前 `es`），详见下方“efto 扩展” |
| **脚本运行时** | `efto.node.run({ code, args?, timeoutMs? })` / `efto.python.run(...)` → Promise | 解释器需在 设置 → 运行时 配置并检测通过 |
| 窗口 | `showUI/hideUI` `showMainWindow/hideMainWindow` `setSubTitle` `closeWindow` | UI 类能力全部异步投递，绝不阻塞主线程 |
| **hosts** | `efto.hosts.path()` / `read()` / `save({ text, encoding? })` → Promise | 写 Windows hosts，保存走 UAC 提权并自动备份 |
| **大模型** | `efto.ai.chat({ messages, model?, temperature?, maxTokens?, timeoutSecs?, stream?, onDelta?, webSearch?, readUrl? })` → Promise / `efto.ai.models()` | 调用 设置 → 模型 里的（默认）模型，OpenAI 兼容接口；`onDelta` 接收流式增量；`webSearch`/`readUrl` 开启 DeepSeek 服务端联网 |
| **OCR** | `efto.ai.ocr({ path, purpose?, model? })` → Promise | 调 DeepSeek OCR 识别 PDF / Word / PPT / 图片，返回逐页文字 |
| **搜索项** | `efto.setSearchItems([{ title, cmd }])` | 把插件自己的数据挂到启动器搜索；回车后 `cmd` 作为 `info.code` 回传；宿主落盘，重启后仍可搜；传 `[]` 注销 |
| 跳转 | `redirect(label, opts)` / `redirects` | 带 `url` 交给系统浏览器 |
| 系统 | `copyText` `showNotification` `shellOpenPath` `shellShowItemInFolder` `openExternal` `getPathByName` `quit` | `pasteText` / `pasteImage` / `imagePreview` 可用（Windows 剪贴板与本地图片；`pasteImage` 返回临时 PNG 路径，`imagePreview` 返回 data URL） |
| 环境 | `platform` `version` `locale` `dbPath` `isWindows/isMacOS/isLinux` `isDarkMode()/isLightMode()` `getPathForFile` | `platform` 取宿主真实平台（`win32` / `darwin` / `linux`，与清单 `platform.os` 同值），`isWindows/isMacOS/isLinux` 等价于 `platform === 'win32'/'darwin'/'linux'`；`platform` 与三个判定在 main 与插件 UI 页面均可用。main 侧 `version` 为宿主版本、`locale` 为当前界面语言 |
| 通信 | `ipcMessage(name, data)`：UI→main 用 `efto.ipcMessage`，main→UI 用 `efto.ipcMessage`；`broadcast(channel, data)`（跨插件） `sendToDefaultOutput` | |
| 定时器 | `setTimeout` `setInterval` `clearTimeout/Interval` | 由宿主调度，微任务在每轮事件后推进 |
| 日志 | `console.log/warn/error/...` | 进宿主日志，`RUST_LOG=debug` 可见 |

### 未实现（会返回明确错误，不会静默失败）

桌面快捷方式创建、`node_modules`、`createWorkflow`、`over`（拖拽文件注入）、`db` 的复制/冲突合并语义。

### efto 扩展：`efto.exec`

让插件执行外部程序。白名单按平台生效（`core/src/exec.rs`，平台门在参数拦截之后，
保证边界语义跨平台可测）：`es`（Everything CLI，仅 Windows）与 `mdfind`（Spotlight，
仅 macOS）。系统工具类条目走固定绝对路径、免钉 sha256（系统升级会换二进制），
且按条目限制参数形状（mdfind 只允许 `[-name, 查询词]`）；其余条目必须钉摘要。

> 现状说明：**目前没有一方插件在用它**。首个使用者（Everything 文件检索）已改成
> 内置搜索源（结果内联在下拉框），执行器下沉到 `core/src/exec.rs`，内联源与这个能力共用同一套
> 白名单/摘要/参数约束。保留该能力是因为它已被 12 个测试覆盖，也是后续"需要跑外部工具"的
> 插件的基础；如果确定不需要，删掉 `host.rs` 里的 `("efto","exec")` 分支即可。

```js
const r = await efto.exec({
  name: 'es',                       // 只认白名单名字，目前只有 'es'
  args: ['-n', '30', '-csv', '-no-header', '-full-path-and-name', query],
  timeoutMs: 5000                   // 默认 3000，上限 15000，超时 kill
});
// r = { ok:true, code, stdout, stderr, path, truncated }
```

宿主侧的四层约束（`crates/app/src/exec.rs`，JSON 边界在 `host.rs::exec_capability`）：

1. **白名单**：`name` 只认表里的键。`path` / `command` / `shell` / `cwd` / `env` / `file`
   这些字段**一律拒绝** —— 能指定路径就等于绕过白名单。
2. **sha256 锁定**：按"数据目录 → PATH → Everything 安装目录"顺序找，
   **逐个校验摘要**，用第一个匹配的。都不匹配就报错并列出期望/实际摘要，绝不"降级执行"。
   为什么这么严：按名字去 PATH 里找 `es.exe`，任何能往 PATH 目录写文件的人就等于拿到任意代码执行。
3. **参数不经 shell**：数组直接进 CreateProcess，`;` `&` `|` `>` 拼不出额外语义。
4. **参数级拦截**：白名单只回答"能跑哪个程序"，没回答"能让它干什么"。es 自己就能
   `-export-csv <路径>` 写任意文件、`-set-run-count` 改 Everything 的库、`-save-settings` 落配置，
   这些对只读检索没用，所以直接拒；并且**归一化后再比**（es 允许省略选项内部连字符，
   `-exportcsv`、`/export-csv` 都得挡住）。`-n` 上限 500，输出上限 1MB，超时 kill。

另外：**子进程输出按控制台代码页解码**。实测 es.exe 在 zh-CN 机器输出 GBK 而不是 UTF-8，
中文路径直接 `from_utf8_lossy` 会变成替换字符，所以走 `GetConsoleOutputCP()`/`GetACP()`
+ `MultiByteToWideChar`。

换 es 版本时：跑 `powershell -File scripts/fetch-es.ps1 -Force`，把打印出来的 exe 摘要
填回 `exec.rs` 的 `ALLOWLIST`，再 `cargo test -p efto-app --lib exec`。

### efto 扩展：`efto.node` / `efto.python`

让插件用本机的 Node.js / Python 执行一段脚本。解释器**只能**在 设置 → 运行时 里配置，
检测通过后所有插件都能调用；插件无法指定或替换解释器路径。
路径留空时，efto 启动会自动从系统 PATH 里探测可用的 `node` / `python` 并写回设置，
之后仍可在设置页改成别的解释器。macOS 上还会在 PATH 之后补查 `/opt/homebrew/bin`、
`/usr/local/bin`（从 Finder / Dock 启动的 app 拿不到 shell 的 PATH），设置页的安装引导
也按平台改写成 Homebrew / `python3` 的说法。

```js
const r = await efto.node.run({
  code: 'console.log(process.argv.slice(1).join(","))',
  args: ['a', 'b'],     // 追加在脚本之后，作为 argv
  timeoutMs: 10000      // 默认 10s，上限 60s
});
// r = { runtime: 'node', ok: true, code: 0, stdout, stderr, path, truncated }

await efto.python.run({ code: 'print(1 + 1)' });
```

行为约定：

- 以 `node -e <code>` / `python -c <code>` 执行，不落临时文件；参数数组不经过 shell。
- 工作目录是插件根目录；stdin 关闭，stdout/stderr 各截断到 1MB，超时会 kill 并报错。
- 参数里出现 `path` / `interpreter` / `program` / `command` / `shell` / `cwd` / `env` / `file`
  一律拒绝：能自己指路径就等于绕过设置。
- 未配置或检测失败时**明确报错**，不会降级去找 PATH 上的同名程序。
- 只写名字（如 `node`）时由 CreateProcess 从 PATH 解析；建议在设置里填完整路径。
- 注意：脚本非零退出时宿主仍可能返回 `ok: true`（它只表示进程被拉起并能取到结果），
  插件需要自己检查 `res.code` 与 `stderr`，不能只看 `res.ok`。

#### 带原生依赖的推理（参考 `plugins/ocr` 离线引擎）

插件可以把推理脚本作为**源码字符串**（如 `ocr-node.js` / `ocr-python.js` 的 `exports.SOURCE`）
交给 `node.run` / `python.run`，同时把模型和原生依赖放进插件目录，宿主零改动：

- **cwd 固定为插件根目录**（宿主在 `host.rs` 里设置），因此脚本里的相对路径（模型文件）、
  Node 的 `require('<包名>')`（命中 `<插件根>/node_modules/`）都能按预期解析。
- **Python 必须每次显式插搜索路径**：`python -c` 的 `sys.path[0]` 是空串，**不含 cwd**。
  约定写成 `sys.path.insert(0, os.path.abspath('vendor'))`，不要假设当前目录已在 `sys.path`。
- **stdout 只输出纯 ASCII JSON**（取最后一行解析即可）：Node 用 `JSON.stringify`（非 ASCII 会转成
  `\uXXXX`），Python 用 `json.dumps(..., ensure_ascii=True)`；错误也按 JSON 返回，不要把日志混进 stdout。
- **单次超时上限 60 s**；首次加载原生库与模型可能耗时 1–3 s，先做一次预热并单独计时，
  单图超时从预热之后开始算，避免冷启动被误判超时。
- **模板里避免行首 `import `**：插件宿主在转译 JS 时按行扫描 ESM 关键字，多行模板字符串里
  若出现行首 Python `import` 会被误判为 ESM。插件用字符串拼接或模板插值隔开（`${'import'}`）。
- **原生依赖与模型不进仓库**：`tools/ocr-models/`（下载/校验脚本 `scripts/fetch-ocr-models.ps1`）
  与 `plugins/ocr/node_modules/`、`vendor/` 均 gitignore；`scripts/package-plugins.ps1` 打包 `ocr`
  时按平台注入裁剪后的 `onnxruntime-node` 原生库（win-x64 需同时带 `DirectML.dll`，
  darwin-arm64 带 `libonnxruntime.<ver>.dylib`）与四个模型文件，并执行 64 MiB / 5000 条目的硬校验。
  开发仓库的 Python 分支使用 `plugins/ocr/vendor`（onnxruntime + numpy + Pillow 超过 64 MiB，
  不随发布 zip 分发；Python 打包路径需用户环境已有对应依赖）。
- 参考实现：`plugins/ocr/offline.js`（引擎三态 `local`/`model`/`auto`、探针缓存、预热与错误归类）、
  `ocr-node.js` / `ocr-python.js`（推理源码）、`table.js`（行/列聚类与 TSV/CSV）。

#### 长驻服务推荐模式（插件自带，无需改宿主）

`efto.node.run` 是一次性执行（有超时、会被 kill），不能直接监听端口。需要常驻服务时，
推荐让插件自己拉起一个 detached 的 Node 子进程，UI 走本地回环 HTTP：

1. `main.js` 调 `efto.node.run({ code: bootstrap })`，bootstrap 里用
   `spawn(process.execPath, ['service.js', token], { detached: true, stdio: ['ignore', fd, fd] })`
   起同目录的 `service.js`，再 `unref()`。孙进程不会被宿主的超时 kill 波及。
2. `service.js` 监听 `127.0.0.1` 上的 HTTP 控制口（令牌放查询串，POST 用
   `content-type: text/plain` 规避 CORS 预检），真正的网络协议都写在 Node 里。
3. UI 直接 `fetch('http://127.0.0.1:<port>/...?t=<token>')`，不经过 main 转发。
4. 生命周期：bootstrap 先探测旧实例避免重复启动；UI `pagehide` 用
   `navigator.sendBeacon('/stop')`；服务端再加一道空闲自退兜底。

参考实现：`plugins/ipmsg`（UDP 发现 + 按 IP 探测 + TCP 文本/文件传输 + 首次通信授权）与
`plugins/file-share`（只读 HTTP 文件共享，数据口 5421 / 控制口 5422）。
注意这类插件**依赖本机 Node**：未安装或设置里未检测通过时，UI 必须明确提示
"需要 Node"并给出重试入口，不能静默失败。

> 剪贴板文件列表（资源管理器「复制」出来的 CF_HDROP）在 webview 里拿不到真实路径：
> `clipboardData.files` 只给不透明对象，`efto.pasteImage` 只管位图。ipmsg 的做法是服务端
> `execFile('powershell.exe', ['-STA', '-File', 'clip.ps1'])` 读一次剪贴板并输出一行 JSON
> （见 `plugins/ipmsg/clip.ps1`）。脚本参数只走 `-File`，用户数据不拼进脚本文本；
> 读不到或脚本报错必须回 `ok:false` + 原文，不许静默当"剪贴板为空"。

> 旧版的宿主能力 `efto.share` 已删除；文件共享的 HTTP 服务与路径校验现在都在
> `plugins/file-share/service.js` 里，宿主不再持有监听套接字。

### efto 扩展：`efto.hosts`

读写 Windows hosts 文件（`%SystemRoot%\System32\drivers\etc\hosts`）。
插件进程里没有 `fs`，读写、校验、备份和提权全部在宿主完成。

```js
const doc = efto.hosts.read();
// doc = { path, backup, text, encoding: 'utf8' | 'ansi', bytes }

// 编辑 doc.text 后保存；会弹一次 UAC（用户取消会 reject）
const r = await efto.hosts.save({ text: doc.text, encoding: doc.encoding });
// r = { ok, path, backup, bytes }
```

行为约定：

- **编码跟随读取结果**：读取时先试 UTF-8，失败按系统 ANSI 代码页（zh-CN 上是 GBK）解码；
  保存时沿用同一编码。ANSI 无法表示的新字符会明确报错，不会写成 `?`。
- **保存前校验**：每行必须是 `IP 主机名...`，IP 支持 IPv4 / IPv6（含 `%` 作用域后缀）；
  `#` 开头且紧跟合法 IP 的行按"已禁用条目"校验。任何一行不合法都整份拒绝，错误带行号。
- **备份**：写入前把当前文件复制到同目录 `hosts.efto.bak`（覆盖上一次），再写临时文件并原子替换。
- **UAC**：保存时用 `ShellExecuteExW(verb="runas")` 拉起 `efto.exe hosts-apply <request>`，
  不需要 efto 本身以管理员身份运行。用户点"否"会立刻返回"已取消"，不是超时。
- **安全边界**：提权子进程只接受 `~/.efto/uac/` 下的请求文件，目标固定为系统 hosts，
  请求里没有"写哪个文件"的字段 —— 避免变成"点一下 UAC 就能以管理员写任意文件"。
- Windows 与 macOS 可用：macOS 读写 `/etc/hosts`，保存走 osascript 管理员授权拉起同一个
  `hosts-apply` 提权子进程（请求文件/校验/原子写的安全边界两边共用）；其它平台调用
  path/read/save 明确报"当前平台不支持：hosts"。

示例插件：`plugins/hosts`（条目编辑 + 原文编辑，保存时自动备份）。

### efto 扩展：`efto.setSearchItems`

把插件自己的数据挂进启动器搜索（`setSearchItems` / `removeSearchItem`）。
清单里的 `cmds` 是静态的；运行时新增的数据（例如用户自己加的网站）用这个接口。

```js
// 每次变化后整量同步；title 是搜索结果标题，cmd 回传给 onPluginEnter
efto.setSearchItems([
  { title: '我的博客', cmd: '我的博客' },
  { title: '团队文档', cmd: '团队文档' }
]);

efto.onPluginEnter(({ code }) => {
  // code 就是上面登记的 cmd
});

// 全部注销
efto.setSearchItems([]);
```

行为约定：

- **匹配**：标题与输入完全相等 > 标题前缀 > 标题包含（双向），分高者优先；
  同一条数据与插件清单里的 cmd 同时命中时取分高的那条。
- **回车**：结果是普通的插件结果，回车按 `cmd` 唤起插件，`info.code` 即 `cmd`。
- **持久化**：宿主把条目写到 `~/.efto/plugin-search/<插件id>.json`，重启后无需插件启动也能搜到；
  插件下次启动/改动后再次同步即可覆盖。
- **边界**：空标题/空 cmd 丢弃；同一 `cmd` 只留第一条；最多 200 条；插件未装载时调用会明确报错。

### efto 扩展：`efto.ai`

调用 设置 → 模型 里配置的大模型。只支持 OpenAI 兼容的
`POST {base_url}/chat/completions`，OpenAI / DeepSeek / Kimi / 通义 /
Ollama / LM Studio 都适用。未配置模型时**明确 reject**，不会静默返回空串。

```js
// 不传 model 用默认模型；也可以传配置里的 id、显示名或底层模型名
const r = await efto.ai.chat({
  messages: [
    { role: 'system', content: '只输出译文' },
    { role: 'user', content: 'hello' }
  ],
  temperature: 0,
  maxTokens: 512,      // 可选
  timeoutSecs: 60      // 可选，5 ~ 300，默认 60
});
// r = { content, reasoning, model, modelId, modelName, finishReason, usage }

// 流式：传 onDelta 即自动开启（也可以显式 stream: true）。
// delta = { text?, reasoning? }，最终仍 resolve 完整结果。
const r2 = await efto.ai.chat({
  messages: [{ role: 'user', content: '写一段自我介绍' }],
  onDelta: (delta) => {
    if (delta.text) efto.ipcMessage('delta', delta); // 转发给插件 UI，边生成边显示
    if (delta.reasoning) efto.ipcMessage('reasoning', delta);
  }
});

// 图片输入（模型需支持读图，例如 gpt-4o、qwen-vl）：
// image.path 是插件进程拿到的本机绝对路径，由宿主读盘并转成 data URL。
await efto.ai.chat({
  messages: [{
    role: 'user',
    content: [
      { type: 'text', text: '识别图片里的文字' },
      { type: 'image', path: 'D:\\shots\\a.png' }
    ]
  }]
});

efto.ai.models();
// { default, models: [{ id, name, model, base_url, has_api_key }] }

// DeepSeek 联网：搜索与网页抓取都在服务端完成，客户端不执行工具。
// 需要模型名是 deepseek-flash，且 base_url 指向 DeepSeek。
const r3 = await efto.ai.chat({
  messages: [{ role: 'user', content: 'DeepSeek 最近发布了什么？' }],
  webSearch: true,   // deepseek_web_search
  readUrl: true,     // deepseek_read_url（自动读取消息里的链接）
  onDelta: (delta) => {
    if (delta.toolEvent) efto.ipcMessage('tool', delta.toolEvent); // 正在搜索/阅读
    if (delta.text) efto.ipcMessage('delta', delta);
  }
});
// r3.annotations = [{ type: 'url_citation', url_citation: { url, title, start_index, end_index } }]
// r3.serverToolCalls = [{ index, calls: [{ type, kind, action, status, sources, page }] }]

// DeepSeek OCR：文件只在宿主侧读盘并上传，插件拿不到字节，也不会进入对话上下文。
const ocr = await efto.ai.ocr({ path: 'D:\\reports\\q3.pdf' });
// ocr = { id, purpose, pageCount, fileName, pages: [{ index, text, finishReason }] }
```

行为约定：

- **地址与密钥只能来自设置**：插件不能传 `base_url` / `api_key`，宿主也不读这些字段 ——
  否则任何插件都能拿到用户的密钥。
- `messages[].role` 只接受 `system` / `user` / `assistant`。
- `messages[].content` 可以是字符串，也可以是内容数组：`{ type: 'text', text }` /
  `{ type: 'image', path }`，其它 `type` 一律明确报错。图片只支持
  png / jpg / jpeg / webp / gif / bmp，单张上限 10MB；宿主读盘失败、格式不支持、文件为空
  都会带下标报错。
- HTTP 非 2xx、响应缺少 `choices[0].message.content`、内容为空都会 reject，
  错误里带状态码与服务端 `error.message`。
- 默认模型由 `settings.json` 的 `default_model` 决定；列表非空时后端保证它指向现存模型。
- `webSearch` / `readUrl` 是 DeepSeek 的服务端工具，只有 DeepSeek 端点支持，且推荐
  `deepseek-flash`；请求会显式带上 `tools: [{ type: 'deepseek_web_search' }]` /
  `[{ type: 'deepseek_read_url' }]`。其它网关会由服务端返回错误，宿主原样带出。
  流式时 `onDelta` 还会收到 `{ toolEvent }`（`call_started` / `call_completed`），
  最终结果额外带 `serverToolCalls` 与 `annotations`（引用链接）。
- `ai.ocr` 只支持 DeepSeek 的 `POST /v1/tools/ocr`：单文件上限 100MiB、总时长 180 秒，
  支持 PDF / Word / PowerPoint / PNG / JPEG / WebP / GIF / BMP / TIFF。文件不会存到
  Files API，也不会自动进入对话；需要模型基于它回答时，由插件自己把返回文字拼进 messages。

示例插件：`plugins/translate`（`翻译 <文本>` / `fy <文本>`，自动中英互译，结果内联展示）、
`plugins/ocr`（选图/拖图后识别文字、表格、公式；支持插件自带的 PP-OCRv6 离线识别与在线默认模型，
离线需在 设置 → 运行时 配置 Node.js 或 Python，实现见上文「带原生依赖的推理」）、
`plugins/api-manager`（Postman 风格 API 管理：集合 / 环境变量 / 历史；UI 与命令共用同一工作区，
命令结果带 `EFTO_API` 前缀，见插件目录的 README）。

## 4. UI 页面写法

页面里直接用注入好的 SDK：

```html
<script>
  efto.onMessage('greet', (data) => { render(data); });
  document.querySelector('#copy').onclick =
    () => efto.ipcMessage('copy-greet', { text: current });
  efto.db.get('k').then(v => console.log(v));   // UI 侧走 IPC，返回 Promise
</script>
```

UI 侧的文件相关能力：

- `efto.pickFiles()` → `Promise<string[]>`：原生多选文件框，取消返回空数组。
- `efto.onFileDrop(cb)` / `efto.onFileDrag(cb)`：系统文件拖拽。前者在松手时给绝对路径
  `cb(paths)`；后者给 `cb(true/false)` 用于高亮拖拽区（走 Tauri 的拖拽事件，HTML5 `drop` 拿不到真实路径）。
- `efto.shellShowItemInFolder(path)`：在资源管理器中定位文件。
- `efto.file.read(path)` / `efto.file.write(path, text)` / `efto.file.saveAs(name, text)`：
  受限文本文件读写。只放行用户通过原生选择框选中、或系统拖进插件窗口的路径；`saveAs`
  由用户选路径，保存成功后同样加入放行集合。只处理 UTF-8 文本（读取时去 BOM），
  单文件上限 8 MiB，目录 / 非 UTF-8 / 超限都会明确报错；写入是原子替换。
  `saveAs` 取消时返回 `null`。宿主侧边界见 `docs/architecture.md` 的「插件文本文件读写」。

主题：`efto.isDarkMode()` / `efto.isLightMode()` 是**函数**，不是布尔属性。插件窗口跟主窗口
用同一套主题设置（跟随系统 / 浅色 / 深色）：宿主建窗口时按设置锁定窗口主题，设置变更时也会
同步已打开的插件窗口。页面在 `<head>` 里据此写 `document.documentElement.dataset.theme`；
要在窗口打开期间跟随切换，监听 `matchMedia('(prefers-color-scheme: dark)')` 的 `change`
事件重画（一方插件 `file-share` / `ai-chat` / `hosts` / `ocr` / `quickweb` / `text-beautify`
都已这样处理）。

注意 main 侧与 UI 侧的 `efto.db` **形态不同**：main 里是同步返回值，UI 页面里是 Promise（跨进程必须异步）。这是本项目刻意的设计，别在 UI 里写 `var v = efto.db.get(k)` 然后直接用。

### 声明式列表与表单（不需要 HTML 页面）

简单交互（选一项 / 填几个字段）不必自己维护页面、键盘和主题：纯 TS/JS 后端直接调
`efto.ui.showList` 与 `efto.ui.showForm`，宿主会打开共享视图窗口（继承主题、语言与界面缩放），
确认后把结果交回插件：

```ts
const picked = await efto.ui.showList({
  title: '选择动作',
  items: [
    { id: 'open', title: '打开', subtitle: '用默认程序打开' },
    { id: 'copy', title: '复制' }
  ]
});                 // 'open' | 'copy' | null（取消）

const values = await efto.ui.showForm({
  title: '新建条目',
  fields: [
    { id: 'name', label: '名称', type: 'text', required: true, default: '' },
    { id: 'enabled', label: '启用', type: 'boolean', default: true },
    { id: 'mode', label: '模式', type: 'radio', options: ['a', 'b'], default: 'a' }
  ]
});                 // { name: string, enabled: boolean, mode: string } | null（取消）
```

规则（校验在宿主 `core/src/plugin_view.rs`，错误会以 Promise reject 返回）：

- 列表每项 `id` 必须唯一且非空、`title` 必须非空；表单字段 `type` 只支持
  `text` / `boolean` / `radio`，`radio` 必须有非空 `options`（字符串或 `{ value, label }`）。
- `default` 类型必须匹配（text 给字符串、boolean 给布尔、radio 给某个选项的 value）；
  重复 id、未知类型、非法默认值一律明确报错。
- 必填（`required: true`）缺失或空值会阻止提交，并在窗口内提示，窗口不关闭。
- 所有文本都按**纯文本**渲染（不解析 HTML、不执行标签），标签只会原样显示。
- 取消（Esc、取消按钮、关闭窗口）返回 `null`；同一时刻宿主只保留一个视图请求，
  新的请求会让旧的先结算为 `null`（旧窗口的提交不会串到新请求上）。
- 键盘：列表 ↑↓ / Tab 移动、Enter 确认、Esc 取消；表单 Tab 切换字段、Enter 确认、Esc 取消；
  输入法组合期间的 Enter 不会提交。

## 5. TypeScript

`main.ts` 由宿主用 SWC **原地剥类型**，不需要 tsc/构建步骤。支持：类型注解、`interface`、`type`、泛型、`as`、非空断言、`import type`（会被删除）、可选参数与默认值。

**不支持**（会报错并提示"请预编译"）：`enum`、带运行时值的 `namespace`/`module`、装饰器、`export =`/`import =`、JSX/TSX。
另外注意：`import type` 可以（纯类型，被删掉），`import { x } from './a'` 不行（这是运行时的 ESM 加载，见上一节）。

```ts
// 用 const 对象代替 enum（推荐写法）
const Mode = { Auto: 'auto', Sec: 's' } as const;
type Unit = typeof Mode[keyof typeof Mode];

// lib/format.ts —— 被 require 的模块也写 CJS
function mul(n: number): number { return n * 2 }
exports.mul = mul;
```
```ts
// main.ts
var f = require('./lib/format');
exports.onPluginEnter = (info: { payload?: unknown }) => {
  efto.showNotification(String(f.mul(Number(info.payload ?? 0))));
};
```

把 `plugin-sdk/efto.d.ts` 拷进插件目录（或 `tsconfig.json` 的 `include` 里指向它），编辑器就有完整提示。

## 6. 调试

**从零开始一个插件（不需要 Node）**：

```powershell
efto-cli plugin-init my-plugin              # 生成清单 / main.ts / README / efto.d.ts / logo.png
efto-cli plugin-check my-plugin --json      # 校验清单 + TS 转译（enum 等会报错并定位文件）
efto-cli plugin-dev my-plugin               # 监听改动，校验通过才替换实例
```

- `plugin-init` 拒绝覆盖非空目录（一个字节都不改），目录名会归一化成插件名
  （`--id 名字` 可覆盖）。生成的 `main.ts` 只用类型注解与 `interface` —— 宿主只做**类型剥离**，
  所以 `enum` / 带值 `namespace` / 装饰器 / 参数属性 / JSX 都会被明确拒绝（改用 const 对象）。
- `plugin-dev` 把连续保存合并成一轮：指纹变了才重建，`manifest` 或 `transpile` 阶段失败
  会**保留最后可用版本**并打印可定位的行列；通过后 `stop` 旧实例再 `start` 新实例
  （替换后活动实例恒为 1）。退出（Ctrl+C 或 `--wait-ms N`）立刻停止监听。
- `plugin-check` 的退出码：0 通过、1 有问题、2 参数错误、3 目录不存在。

**不启动 GUI 就能跑插件**——这是本项目内置的验证通道，插件作者可以用它在 CI 里测 main 逻辑：

```powershell
$env:EFTO_PLUGIN_DIRS = "D:\my-plugins"
.\target\debug\efto-cli plugins                       # 看发现了什么、清单有什么问题
.\target\debug\efto-cli plugin-run my-plugin my-keyword "负载内容"
.\target\debug\efto-cli search chrome                 # 顺带验证索引
```
`plugin-run` 会启动插件后端、投递一次 `onPluginEnter`、等待 400ms 收集事件，然后打印能力调用回显
（`[notify]` / `[copy]` / `[ui-msg:xxx]`）与错误，非零退出码表示有 `Error` 事件——可直接接进 CI。

异步能力没有显式期限时，看门狗默认等待上限为两分钟（`DEFAULT_CAP_TIMEOUT_MS = 120_000`）；请求自带
`timeoutMs` / `timeout_ms` / `timeoutSecs` / `timeout_secs` 时沿用其期限与既有余量。该默认值与 CLI 的
`--wait-ms`（收集总时长）及 `--timeout-ms` 无关。连续执行 JS 的默认上限仍是三秒，空闲等待不计入。

- 异步链路（`efto.node.run` / `efto.ai.chat`）默认等不到结果，用 `--wait-ms N` 放大预算；
  `--json` 输出 `{ok, running, events, logs, lines, errors, stopped, enter_error, flush_error}`，
  适合脚本断言。插件 `console.*` 走事件通道，`--json` 里落在 `logs`（顺带在 `events` 里）；
  `efto.output` 与宿主能力回显落在 `lines`。面向 agent 的机器可读结果用
  `console.log('MAGIC ' + JSON.stringify(...))`，从 `logs[].text` 里取。
- **插件写入的 KV 会在 `plugin-run` 退出前落盘**：宿主先 `runtime.stop` 再
  `StoreManager::flush_all`，所以「一条命令写入、下一条命令读取」跨进程可见；
  `flush_error` 非空时 `ok=false`、退出码非零。
- 负载是独立参数，JSON 负载在 PowerShell 5.1 里会被引号规则吃掉（含空格还会被拆开）。
  需要传 JSON 时优先写文件，再由插件自己提供 `--json-file` / `--file` 之类的入口。

```powershell
# 详细日志（含能力调用、协议请求、JS 异常栈）
$env:RUST_LOG = "debug"; ..\..\scripts\dev-run.ps1
```

- JS 抛出的异常会以 `PluginEvent::Error` 上报，搜索框右下角 toast 显示，同时进宿主日志。
- 插件加载失败（清单不合法、TS 语法被拒）在设置页（搜索"设置" / 托盘 / `Alt+P`）的插件列表里会显示问题描述，不会让应用崩溃。
- 宿主回调内部若有 Rust panic，会被 panic 屏障转成 JS 异常（不会把启动器整个打死），日志里能看到 `内部 panic` 字样。

## 7. 打包与分发

**官方插件集合（首批三件套）**：`timestamp-ts`、`text-beautify`、`markdown` —— 用途、入口、
离线能力、依赖、支持平台与最小权限见 [`docs/official-plugins.md`](official-plugins.md)。
打包命令：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/package-plugins.ps1 -Only timestamp-ts,text-beautify,markdown
```

发布闸门：**缺 `logo` 字段或图标文件不存在、或没有可运行入口（main 与 index.html 都没有）时
直接报错并指出插件 id**，不会产出不完整的包；其它插件不受影响、仍可独立打包。

- 目录拷贝，或把目录压成 `.zip` 后在设置页导入。
- 设置 → 插件 → 导入，支持 `.zip` 包或已解压目录；导入时把每个插件复制到
  `~/.efto/plugins/<name>`。同名插件不会被覆盖，需先删除旧目录。
- **一个包可以装多个插件**，两种布局都认：
  - 插件目录直接在包根：`ai-chat/efto-plugin.json`、`beta/efto-plugin.json`
  - 外面多套一层容器目录：`plugins/ai-chat/efto-plugin.json`（扫描最多三层）
  包内某个插件失败（重名、清单坏了）不影响其它插件，设置页会提示未导入的项；
  全部失败才整体报错。
- 导入后自动重建索引，不需要重启。

### 停用 / 启用

- 设置 → 插件 每个插件右侧有「停用 / 启用」按钮，状态持久化在
  `~/.efto/settings.json` 的 `disabled_plugins` 里（存插件 id）。
- **停用 = 不加载**：立即释放该插件已启动的 isolate，从搜索、触发词、`efto://` 唤起入口
  全部消失；目录和清单原样保留，不会删除文件，随时可以再启用。
- **启用 = 重新加载**：重新发现该插件并恢复搜索；运行时按需启动（下次唤起时才建 isolate）。
- CLI 同源：`efto-cli search` / `efto-cli plugin-run` 也会跳过停用的插件，
  `cli plugins --json` 里带 `enabled` 字段。


## 插件放在哪里

宿主按以下顺序发现插件（先发现者优先，**同名插件只保留先命中的那一份**）：

1. `EFTO_PLUGIN_DIRS` 环境变量（`;` 或 `:` 分隔）
2. `settings.plugin_dirs`（设置页里加的目录）
3. `~/.efto/plugins`（用户目录；从 zip 导入、自己写的插件放这里）
4. **安装包内置插件**：macOS 为 `efto.app/Contents/Resources/plugins`，
   Windows/Linux 为可执行文件同级的 `plugins/`

第 4 项是只读的随包副本，作用是"换机器开箱可用"。因此想改某个内置插件时，
把整份复制到 `~/.efto/plugins/<id>/` 再改 —— 用户目录里的那份会覆盖内置副本；
只改内置目录里的文件会在下次升级安装包时被替换掉。

### AI 对话中的 Agent

AI 对话每次新窗口默认进入 **Agent**。输入框旁的切换只影响当前窗口，不保存偏好；重开窗口、刷新或恢复旧历史都从 Agent 开始。切回普通聊天前请先发送或移除已有附件。可输入「列出下载目录里的 CSV 文件，用 Python 统计每个文件的行数」。出现确认窗口时核对目的、工作目录、解释器和完整命令。Windows 部分只读查询自动执行，范围见下文。拒绝会结束本次任务。

模型只有 `terminal` 一个工具，Windows 使用 PowerShell 7 的 pwsh，macOS/Linux 使用 bash。每次从主目录重新启动。可用现有解释器执行内联脚本，配置的 Node/Python 路径会作为环境信息发送给模型。终端命令仍可访问网络。批准后，命令以当前用户权限运行，标准输出和错误会发送给模型。请勿批准可能泄露隐私或超出预期范围的命令。

仅 GUI 的 ai-chat 主脚本可用 `efto.terminal`。同步 `begin(request?, files?)` 可传本轮用户原文和附件路径列表，返回任务 id、平台、shell、本地附件支持标记 localAttachments 和已配置的解释器路径，替换旧任务。`run({id,command,purpose,attachments?}, onProgress?)` 除内置只读查询外每次独立确认，返回 Promise，结果含 code、stdout、stderr、truncated。`stop(id)` 取消对应任务。命令最多 24,000 字节，等待确认最多 120 秒，每 30 分钟请求续时，两个输出流各回传最多 8,000 字符，每次提问最多 12 条命令。模型单轮最多 300 秒，需能遵循 JSON 格式。执行满 5 秒后，`onProgress` 约每秒收到 `{elapsed,stdout,stderr,truncated}`，elapsed 单位为秒，两路输出为累计快照。60 秒后继续执行。续时等待期间命令仍运行，120 秒未批准即停止。终端记录可在回答中展开查看，重新加载后清除。

在启动器输入 `ai 你的问题` 并回车，AI 对话会沿用当前会话、模型和模式，直接发送问题。只输入 `ai` 时打开窗口。划词动作仍只预填。正在回复、输入框有草稿或已附加文件时，问题会单独列出，可选择「单独发送」或「取消」。未配置模型时保留问题并提示配置。

AI 对话已移除联网搜索，忽略以前保存的联网偏好。其他插件仍可使用宿主提供的 DeepSeek 联网 API。

Agent 可直接展示模型返回的 Markdown，包括从普通聊天切换后的第一条回答。完整 JSON 可带代码围栏。答案的换行容错不适用于命令，解析答案不会重跑命令。

### Agent 本地附件

默认 Agent 下直接选择或拖入图片和文档，也可以粘贴剪贴板位图。每条最多 4 张图片和 3 份文档。标有「本地」的附件只保留文件引用，不送到云端 OCR 或视觉接口。只发送附件时，模型会先收到询问用途的提示，附件保留在输入区供下一条指令使用。临时图片或原文件被移动或删除后需重新添加。要使用普通读图或云端 OCR，先移除本地附件并手动切回普通聊天。

模型根据附件编号、类型、扩展名和任务选择本机工具或内联脚本。例如添加 PDF 后输入「统计每页字数，只输出页码和字数」。本地路径通过子进程环境变量传递，如 bash 中的 `"$EFTO_ATTACHMENT_1"` 或 pwsh 中的 `$env:EFTO_ATTACHMENT_1`。需确认时窗口会列出本次绑定的所有路径和完整命令。每次批准仅对本次命令有效。

**批准后，标准输出和错误信息会自动发给模型，可能包含敏感内容。** 宿主会替换与附件绝对路径完全一致的字符串，无法过滤所有路径变体或阻止命令联网。请检查脚本和输出范围，不要批准会上传文件或打印敏感原文的命令。普通聊天仍按原方式上传图片和识别文档。

### 接收方示例：OCR → 翻译（官方插件联调）

官方插件里有一条完整的「下一步」联调链路，可作为接收方的写法参考：

- **生产者 `ocr`**：清单声明 `permissions: ["clipboard","exec","file","network","context"]`；识别成功后在结果栏给出
  「下一步」按钮，用户主动点击才 `efto.pipeline.offer({ type: 'text', text: 当前可见识别文本, label: 'OCR 结果' })`。
  只提交文本、不附截图路径；空白结果与未完成识别不提供入口；超过 1 MiB（按 UTF-8 字节）在插件侧先拦并提示；
  同一文本有 1.5 秒去重，识别进行中或提交中不重复提交；`offer` 抛错（如 `context` 权限未授权）时把原因显示出来并提示到 设置 → 插件 确认；不修改 OCR 自己的结果状态。
- **接收方 `translate`**：清单声明 `permissions: ["network","context","clipboard"]` 与 `"accepts": ["text"]`。`onPluginEnter` 收到
  `code === "pipeline:take"` 时按 `payload` 调用一次 `efto.pipeline.take(Number(payload))`：
  只接受 `{type:'text', text}`，空白文本或非文本直接说明「无法继续翻译」且零网络调用；
  领取后在翻译插件窗口展示完整原文、源语言、目标语言和服务。点击翻译或 Ctrl+Enter 才会发送，关闭不发送。
  同一确认重复触发只发送一次；服务未配置（`efto.ai.models()` 空或默认模型不存在）给出 设置 → 模型 提示且不发送；
  服务失败保留原文可复制且不静默换服务；日志只写引用 id 与字符数，不写正文。不新增长驻进程或轮询。
  验证：`node plugins/ocr/tests/run-all.js`、`node plugins/translate/tests/run-all.js`（离线假 `efto`，不依赖 GUI）。

### 输出行与一次性引用

将本次 offer 返回的 id 作为 copy 行的 offerId。用户主动请求下一步时可给首行加 openNext: true，自动打开菜单。普通行不带引用，按 Tab 不参与传递。过期或来源不符时重新提交。翻译通过专用窗口确认，普通输入不会触发授权。

### 官方插件版本

已纳管插件按自己的稳定版本号判断升级。修改插件内容或权限后应提升插件版本，并保证压缩包根目录包含 `efto-plugin.json`。主程序版本相同也可单独升级。宿主在暂存时核对兼容性、声明权限和内容摘要。可信官方插件新增声明默认开放，更新页显示差异，用户仍确认下载。撤销和单项禁用不会因更新恢复。自定义源仍走原有插件来源流程，SDK 接口不变。

### AI 对话的本轮执行校验

Agent 保留历史供理解目标。对“再查一次”“重新运行测试”“检查磁盘剩余空间”等明确中文请求，若模型跳过终端直接回答，插件提醒一次，再次跳过会提示本轮未执行。免确认查询也计入本轮次数。最后一条命令非零退出时，这类请求显示退出码，请查看执行记录。追问旧结果、解释和编写脚本允许直接回答。普通聊天不变。规则只覆盖部分表述，无法核实命令是否真正解决了问题。

### Windows AI 对话只读免确认

以下查询无需单条命令确认，**输出会自动发给当前模型**。插件首次授权、内容变更后的权限复核和长任务续时仍然有效。

- 单独运行 `Get-Date`、`[Environment]::OSVersion.VersionString`、`Get-PSDrive -PSProvider FileSystem`、`Get-Process`、`Get-NetIPAddress` 或 `ipconfig`。依次返回时间、系统版本、固定盘空间、进程名和 PID、网络接口地址。最后两种写法返回同类地址信息。
- 输入「读取 C:\work\note.txt」或「列出目录 C:\work」，对应 `Get-Content -LiteralPath 'C:\work\note.txt'` 或 `Get-ChildItem -LiteralPath 'C:\work'`。路径须与本轮指令完全匹配。只列一层名称。文本扩展名支持 txt、md、csv、log、rs、js、ts、py、css、html，按 UTF-8 读取，最多回传 8000 字符。
- 附加文本后单独输入「读取附件」「查看附件」「总结附件」「分析附件」或「读取附件内容」，允许 `Get-Content $env:EFTO_ATTACHMENT_1` 等对应本轮附件的查询。文本内容可能包含隐私，请仅指定可交给模型的文件。
- 限本地固定盘。网络路径、链接、部分敏感目录、额外参数、管道、重定向、脚本和其他未识别形式仍需确认。只凭历史路径不能免确认。
