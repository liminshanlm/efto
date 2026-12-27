# 官方插件集合（首批三件套）

首批从仓库已有插件里筛出三个，**不重复开发同类工具、不默认启动服务**（spec
`docs/specs/2026-12-26-official-plugin-set.md`）。保留原有 ID、关键词与数据。

| 插件 | 用途 | 入口（触发词） | 离线能力 | 依赖 | 支持平台 | 最小权限 |
| --- | --- | --- | --- | --- | --- | --- |
| `timestamp-ts` | 时间与时间戳互转（日期 → 秒/毫秒，epoch → 本地时间与 ISO） | `ts` / `时间戳` | **完全离线** | 无（内嵌 V8 + SWC 类型剥离） | Win / mac / Linux | `[]`（不需要受控能力） |
| `text-beautify` | 文本美化：JSON / SQL / XML / … 格式化与压缩（46 种工具） | `format` / `美化` / `格式化` / `beautify` / `文本美化` | **完全离线** | 无 | Win / mac / Linux | `clipboard`（粘贴进窗口、复制结果） |
| `markdown` | Markdown 编辑与预览（文档/编辑/源码、导出 HTML、预览查找、阅读设置） | `md` / `markdown` | **完全离线** | 无 | Win / mac / Linux | `clipboard`、`file`（复制代码块/正文；读写用户挑选或拖入的文件） |

## 怎么用

- 打包：`powershell -ExecutionPolicy Bypass -File scripts/package-plugins.ps1 -Only timestamp-ts,text-beautify,markdown`
  → `dist/plugins/<name>-<version>.zip`（每个插件独立一个包）。
- 导入：设置 → 插件 → 填写 zip 或目录路径 → 导入（宿主会校验清单、图标与入口）。
- 触发：唤起启动器，输入上表的触发词；`timestamp-ts` 在结果里内联给两行（秒级/毫秒级），
  `text-beautify` 与 `markdown` 打开各自窗口（输入的名称会作为初始内容）。
- 无 GUI 验证：`efto-cli plugin-run <id> <cmd> <负载> --json`（见 `docs/verification.md`）。

## 权限（`permissions`）

三个插件都在清单里显式声明了 `permissions`（`timestamp-ts` 为 `[]`，`text-beautify` 为
`["clipboard"]`，`markdown` 为 `["clipboard", "file"]`），
所以它们不是「旧插件待审」。**随 efto 附带的插件默认开放声明的全部能力**（spec
`docs/specs/2026-12-26-bundled-plugin-default-grants.md`），装好即可用，无需在 设置 → 插件 里
手动确认；设置页显示「默认开放」，仍可撤销。撤销或第三方插件才需要
`efto-cli plugin-grant <id> --permissions clipboard`（`markdown` 加 `,file`）这类手动批准。
权限按插件 id + 内容摘要保存，**同名换内容不继承旧授权**。随附插件的默认开放只在
从未留下授权记录时生效；用户确认或撤销过后，内容变化仍须在权限区块重新确认。

## 检查清单（每包发布前）

1. 清单 `name` / `version` / `main` 或 `index` / `logo` 齐全。
2. `logo.png` 存在（正方形、透明底、圆角）。
3. `efto-cli plugin-check plugins/<name> --json` 通过（清单 + TS 转译 + 图标）。
4. `scripts/package-plugins.ps1` 打包成功；**缺图标或入口会直接报错并指出插件 id**，
   不会产出不完整的包，其它插件仍可独立打包。

## OCR → 翻译联调（官方插件「下一步」示例）

`ocr`（生产者）与 `translate`（接收方）之间有一条官方的跨插件「下一步」链路（spec
`docs/specs/2026-12-27-ocr-translate-handoff.md`）：

- `plugins/ocr/efto-plugin.json` 追加 `context` 权限（`["clipboard","exec","file","network","context"]`）；
  识别成功后结果栏新增「下一步」按钮，用户主动点击才把**当前可见识别文本**作为 `text` 提交
  （`efto.pipeline.offer({ type: 'text', text, label: 'OCR 结果' })`），不附截图路径；
  空白结果不提交、超过 1 MiB 先拦并提示、同一文本 1.5 秒去重；提交失败显示原因（权限未授权时提示到 设置 → 插件 确认）。
- `plugins/translate/efto-plugin.json` 追加 `"accepts": ["text"]` 与 `context` 权限（`["network","context","clipboard"]`）；
  `onPluginEnter` 收到 `code === 'pipeline:take'` 时用 `payload` 调用 `efto.pipeline.take(Number(payload))` 领取一次，
  领取后在翻译插件窗口展示完整原文、源语言、目标语言和服务。点击翻译或 Ctrl+Enter 才会发送，关闭不发送。
  模型未配置给出 设置 → 模型 入口，服务失败保留原文可复制，不静默换服务；普通命令和划词进入同一窗口，带文本时自动翻译。
- 验证：`node plugins/ocr/tests/run-all.js`、`node plugins/translate/tests/run-all.js`（离线假 `efto`，不依赖 GUI）。
  真实窗口的截图 → OCR → 下一步 → 翻译 → 复制链路仍需 GUI 手测（记录在 `docs/verification.md`）。

## 文档示例（可复制的三条）

```powershell
# 时间 → 时间戳（秒与毫秒两行）
efto-cli plugin-run timestamp-ts ts "2026-11-17T14:30:00+08:00" --json

# 美化 JSON（在窗口里完成的示例：把这段 JSON 交给插件作为初始内容）
efto-cli plugin-run text-beautify format '{"a":1}' --json

# 打开 Markdown 编辑
efto-cli plugin-run markdown md "hello" --json
```

离线说明与实际行为一致：三者都不需要 Node/Python，也不访问网络；`text-beautify` 与
`markdown` 的所有格式化、渲染、高亮都在内嵌 V8 与页面脚本里完成。

## 升级与停用

- **升级**：宿主**拒绝同名导入**（`已存在同名插件 …，请先在设置里删除后再导入`），
  所以升级要**先删掉旧目录再导入新包**（`~/.efto/plugins/<id>`；或直接在插件目录里替换文件）。
  触发词来自清单 `cmds`，升级后照旧可用；插件数据（`~/.efto/plugin-data/<id>.json`）不随插件目录
  删除而消失，仍可用。从未确认过的随附插件（这批三件套都在随附目录里）升级后仍默认开放；
  用户确认过的随附插件与第三方插件一样，内容变了权限需**重新确认**一次（按 id + 内容摘要判；
  旧授权不继承）。重新确认后可只批准实际需要的声明能力。
- **停用**：设置 → 插件 停用后，该插件不再进搜索、不能被唤起，它声明的结果动作也不再挂出
  （`ActionRegistry` 只收 `usable()` 的插件）。
