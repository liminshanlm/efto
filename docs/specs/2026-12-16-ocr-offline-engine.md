# OCR 插件支持离线识别（插件自带模型，走 efto.node.run / python.run）

- **Date**: 2026-12-16
- **Status**: done
- **优先级**: P2
- **相关**: `plugins/ocr/*`、`crates/core/src/exec.rs`（现有 `runtime.run`）、
  `scripts/package-plugins.ps1`、`docs/plugin-development.md`

## 背景与问题

现在的 `plugins/ocr` 是**纯在线**能力：

- `plugins/ocr/main.js:97-128` 的识别走 `efto.ai.chat({messages:[…{type:'image', path:file}]})`，
  必须先在 设置 → 模型 配一个支持图片输入的模型并设为默认；未配置时直接失败
  （`main.js:123-125`）。
- 也就是说：没有模型 = 不能用；断网 = 不能用；图片会随请求发到模型服务商。

工业现场的约束很直接：

1. **数据不出厂**。DCS 画面、工艺参数截图、设备铭牌、报表截图里都是生产数据，不该外发。
2. **内网不一定能连外网**。现场工程师的机器常常没有可用的模型服务。
3. **表格要能直接进 Excel**。现在让模型"输出 CSV"（`main.js:20-26`），格式靠提示词约束，
   实测常有单元格错位。

## 目标与非目标

目标：

1. 插件内置一套离线 OCR：**PP-OCRv6** det/rec small + PP-OCRv4 mobile cls（三个 ONNX 模型）
   + PP-OCRv6 字符字典，随插件包分发，**首次可用不需要联网、不需要配模型**。
2. 推理由**插件自己的 Node/Python 代码**执行，通过**现有** `efto.node.run` / `efto.python.run`
   拉起——不新增宿主能力、不改宿主代码。
3. 三种模式：文字（保留换行）、表格（按文本框聚类还原列，输出 Tab 分隔并可一键转 CSV）、
   公式（离线**不支持**，明确提示需要模型）。
4. 识别结果与现有 UI 完全兼容（左侧预览、右侧结果、复制、保存、重试），不新增页面。
5. 引擎选择由"**用户配没配解释器**"决定，而不是由插件偷偷下载运行时：
   - 没配 Node/Python → **离线版默认不启用**，界面明确显示原因与去处，在线模型照常可用；
   - 配了 → 可切到离线，默认仍是"本地优先"（见行为约定第 6 条）。
6. **Windows 与 macOS 都支持**：同一份插件代码、同一份模型，两边只差解释器路径由用户配置。

非目标（本次不做）：

- **不新增 `pluginBin.run`**，不允许插件拉起自带的可执行文件。
- 仓库不存放 ONNX Runtime 原生二进制（不带 exe/dylib/dll 入库）；由打包脚本在产包时按平台注入
  裁剪后的 `onnxruntime-node` 原生库（见行为约定第 4 条），运行时仍只经 `efto.node.run` /
  `efto.python.run`，不做独立推理进程或自举运行时。
- 不做公式/手写体的离线识别（保持在线模型路径）。
- 不做版面分析（跨页表格合并、多栏阅读顺序重排）。
- 不做"截图后一键 OCR"的宿主入口（选区直送插件是独立需求）。
- 不做模型在线更新/在线下载（模型随插件版本走）。
- 不改 `plugins/ocr` 的在线路径行为（模型模式与现在逐字一致）。
- 不自动帮用户安装 Node/Python（不做静默下载、不做运行时自举）。

## 行为约定

### 靠什么推理：现有 runtime.run，零宿主改动

1. 推理代码放在插件目录里，由 `efto.node.run` / `efto.python.run` 执行。`cwd` 由宿主固定为插件根
   （`crates/app/src/host.rs:452-453` 的 `data.plugin_root(plugin)`），因此插件内的相对路径与
   `node_modules` / `vendor` 都能按预期解析。
2. **已实测的可加载性**（2026-12-16 本机验证，node v24.21.0 / CPython 3.x）：

   | 运行时 | 调用形态 | 参数位置 | 插件内模块解析 |
   | --- | --- | --- | --- |
   | Node | `node -e <code> a b` | `process.argv[1..]` = `a, b` | `require('<包名>')` 命中 `<插件根>/node_modules/...`（实测 `ok: true`） |
   | Python | `python -c <code> a b` | `sys.argv[1..]` = `a, b` | 需自行 `sys.path.insert(0, 'vendor')`；`sys.path[0]` 是空串，**不含 cwd**（实测） |

   Python 侧这一条要在实现里写死成约定：**每次都显式插 `vendor`**，不能指望 cwd 自动加入搜索路径。
3. 推理实现**两种运行时各一份**（同一算法、同一模型格式）：
   - Node 用 `onnxruntime-node`（npm 包，放进插件 `node_modules/`）；
   - Python 用 `onnxruntime`（pip 轮子，解包后放插件 `vendor/`）。
   优先用哪个：**用户配了哪个就用哪个**；两个都配了时按设置顺序用 Node（`onnxruntime-node`
   在两端都已预编译，不需要用户装 native 工具链）。
4. **体积边界**（插件导入上限 64 MiB，`crates/core/src/plugins/import.rs:16`）：
   模型 ≤ 30 MB + `onnxruntime-node` 的 win-x64 与 darwin-arm64 预编译包各按需裁剪；
   若打包后超上限，**只带当前平台的运行时**（打包脚本按平台出两份 zip），模型共用。
   这条在打包脚本里做成硬校验，超限直接失败而不是静默产出超限包。

### 引擎选择与降级

5. 引擎三态：`local`（默认）/ `model` / `auto`。
   - `local` 且解释器未配置 → **明确失败**并给出去处，**不静默改走模型**
     （否则用户以为离线跑，实际把图发出去了）。文案要点名：需要在 设置 → 运行时 配 Node 或 Python。
   - `model`：与现在完全一致（`efto.ai.chat`）。
   - `auto`：本地可用则本地，否则模型；模型也没配则报错并同时给出两条路的去处。
6. **默认值**：解释器已配置时默认 `local`；未配置时默认 `model`（离线版不启用）。
   这条与目标 5 是同一件事的两种表述。
7. 引擎选择存插件 `efto.kv`（键 `ocr.engine`），不写宿主 `Settings`——插件私有偏好。
8. 单次调用超时 60 s（`runtime.run` 的硬上限，`crates/core/src/exec.rs:44` 的
   `RUNTIME_MAX_TIMEOUT`）；超时明确报"识别超时"并允许重试。首次调用要加载 ONNX Runtime
   与三个模型，冷启动可能 1–3 s，**不能把它算进超时误判**（实现上先做一次预热并单独计时）。

### 三种模式

9. 文字：按行序拼回文本，行内按 x 排序；行间用 `\n`；连续空行压缩为一行。
10. 表格：按 `box` 纵向中心聚成行（阈值 = 中位行高 × 0.5），按 x 区间聚成列（阈值 = 中位列宽 × 0.5），
    输出 **Tab 分隔**文本；UI 提供「复制为 CSV」（引号包裹含逗号/Tab 的单元格）。
11. 公式：离线不支持 → 置灰并提示"公式识别需要模型"，切模型模式才可用。

## 边界与失败态

| 场景 | 表现 |
| --- | --- |
| 未配 Node/Python | 离线版不启用；`local` 模式明确报错并指路 设置 → 运行时；`model` 模式照常 |
| 配了 Node 但没装 `onnxruntime-node`（模块缺失） | 报"离线引擎缺少依赖模块"并给出插件版本/重装建议，不回落到模型、不静默 |
| 配了 Python 但 `sys.path` 没插 `vendor` | 由插件代码保证（行为约定第 2 条），不依赖用户环境 |
| 模型文件缺失或哈希不符 | 报"离线模型不可用"，点名哪个文件；可切模型模式 |
| 插件包超 64 MiB | 打包脚本直接失败（不产出超限 zip） |
| 图片过大（> 8000px 边长） | 先等比缩到长边 ≤ 4096 再识别，结果坐标按比例还原 |
| 图片无文字 | 返回空行数组，UI 显示"未识别到文字"，不算失败 |
| 运行时崩溃 / 非零退出 | 报错带上 stderr 尾部 300 字符；不自动重试（避免死循环） |
| 冷启动慢（1–3 s） | 预热一次并单独计时，不计入单图超时 |
| 同时在识别第二张图 | 沿用现有 `state.busy` 互斥（`main.js:83`），第二次点按提示"正在识别…" |
| macOS（Apple Silicon / Intel） | 同一份插件代码；`onnxruntime-node` 提供 darwin 预编译包；模型与算法不变 |
| macOS 上用户只配了 Python | 走 Python 分支，`vendor/onnxruntime` 用 darwin 轮子 |

## 涉及文件

- `plugins/ocr/efto-plugin.json`（版本、描述改"支持离线识别"）
- `plugins/ocr/main.js`（引擎选择、`local` 分支调用 `node.run`/`python.run`、错误文案）
- `plugins/ocr/offline.js`（新增：拼装推理脚本源码、传参、解析 stdout、超时与错误归类）
- `plugins/ocr/ocr-node.js`（新增：Node 推理实现，作为**源码字符串**交给 `node -e`，
  形态沿用现有 `node-script.js` 的 `exports.SOURCE`）
- `plugins/ocr/ocr-python.js`（新增：Python 推理实现，同上，导出 `SOURCE`）
- `plugins/ocr/table.js`（新增：行/列聚类与 TSV/CSV 输出，零依赖纯函数，Node 直测）
- `tools/ocr-models/`（`scripts/fetch-ocr-models.ps1` 下载校验落地，gitignore；开发期插件回退读取，
  打包期复制进 zip 的 `models/`；`plugins/ocr/node-script.js` 已删除）
- `plugins/ocr/package.json` / `package-lock.json`（固定 `onnxruntime-node@1.20.1`、`pngjs`、`jpeg-js`）
- `plugins/ocr/node_modules/`、`vendor/`（开发期依赖，不入库；打包期只注入 Node 裁剪运行时与模型，
  Python `vendor` 超 64 MiB 不随包）
- `plugins/ocr/index.html` / `style.css`（引擎切换、"离线不可用"说明与指路、复制为 CSV；
  `ui.js` 不需要改动）
- `plugins/ocr/tests/`（`table-test.js`、`offline-test.js`、`models-test.js`、`engine-test.js`、`run-all.js`）
- `scripts/fetch-ocr-models.ps1`（ASCII-only，校验 sha256，落到 `tools/ocr-models/`，gitignore）
- `scripts/package-plugins.ps1`（打 `ocr` 时按平台注入运行时与模型，并做 64 MiB / 5000 条目硬校验）
- `docs/plugin-development.md`（补一节：插件如何用 `node.run`/`python.run` 交付带原生依赖的推理，
  以及 `cwd=插件根`、Python 需显式插 `sys.path` 这两条约定）
- `docs/help.zh-CN.md` / `docs/help.en-US.md`（OCR 条目：离线识别与前置条件）
- `docs/roadmap.md`（P2「截图增强：OCR」这条改为指向本 spec）
- `docs/macos-parity-todo.md`（同一份插件代码；登记 mac 侧需实测 darwin 运行时与模型推理）
- `plugin-sdk/efto.d.ts`（`EftoScriptOptions` / `EftoScriptResult` 注释补充 cwd、超时上限与 `ok` 语义）
- `.agents/notes/implemented/feature/2026-12-16-ocr-offline-engine.md`

## 验收标准

1. 机器未配任何模型、**断网**，且已配 Node：进入 `ocr` 插件选图可识别出文字，结果正确可复制；
   全程无网络请求（宿主日志无 `efto.ai.chat` 调用）。
2. **未配 Node/Python** 时：插件显示"离线识别不可用（需在 设置 → 运行时 配置 Node 或 Python）"，
   离线选项不可选，在线模型路径照常可用；不出现"静默走模型"。
3. 配了 Python 且未配 Node：走 Python 分支完成识别（验证 `sys.path` 插入 `vendor` 生效）。
4. 引擎切换：已配解释器时默认 `local`；可切 `model`，切后行为与改动前逐字一致。
5. 表格模式：对 3 列 5 行的报表截图输出 Tab 分隔且列对齐；「复制为 CSV」粘进 Excel 列不串。
6. 公式模式在离线引擎下置灰并提示需要模型。
7. 模型文件缺失/哈希不符 → 点名文件报错；不静默降级。
8. 冷启动（首次识别）耗时被单独记录，单图超时判据从预热之后开始计。
9. 打包：`scripts/package-plugins.ps1` 对 `ocr` 产出按平台的 zip，且超 64 MiB 时直接失败。
10. macOS 上同一份插件可完成一次识别（真机；若无 mac 环境则如实记录为未验证）。
11. 门禁：`node --check` 插件各 JS、`node plugins/ocr/tests/run-all.js`、
    `node scripts/check-frontend.js`、`node scripts/check-i18n.js` 通过；
    `efto-cli plugin-run ocr "文字 <图片路径>" --json` 在无模型环境下能返回识别结果。

## 验证

| # | 验收标准 | 证据 |
| --- | --- | --- |
| 1 | 断网 + 无模型可用 | **部分验证（如实记录）**：CLI 无模型配置、`EFTO_PLUGIN_DIRS` 指向仓库插件时，离线路径返回 `Hello World 2026 / Invoice 42 total 1980 / Status OK`，日志只有 `[runtime] node/python` 探针与推理调用、无 `efto.ai.chat`；`engine-test.js` 断言离线分支不调用 `ai.chat`、`model` 分支才调用。**真实断网下的 GUI 选图/复制手测未做**。 |
| 2 | 未配解释器不启用离线 | `engine-test.js`：无解释器默认 `model`、`engineHint` 为精确文案「离线识别不可用（需在 设置 → 运行时 配置 Node 或 Python）」、点击 `set-engine local` 被拒且不写 kv、模型路径照常；`index.html` 离线按钮 `disabled`。GUI 视觉与点击未真机手测。 |
| 3 | Python 分支可用 | `.tmp/ocr-smoke.js python ocr` 真实 Python 推理：sample 图 1719 ms、table 图 15 个中文单元格全对 2680 ms；`engine-test.js` python-only 场景走 `efto.python.run`；`models-test.js` 检查 Python 源码含 `sys.path.insert(0, os.path.abspath('vendor'))`。真实设置下 Python-only CLI 未跑（不改用户设置）。 |
| 4 | 引擎切换 | `engine-test.js`：有解释器默认 `local`、切 `model` 写 kv 并调用 `efto.ai.chat`、在线消息与改动前一致；CLI 最终 state `engine=local engineMode=local localRuntime=node`。 |
| 5 | 表格列对齐 | CLI「表格」输出 `设备名称\t读数\t备注` + 5 行三列（`泵A 12.5 正常` / `泵B 108.0 偏高` / `阀V1 3.2 关闭` / `电机 M2 56.7 运行`）；`table-test.js` 覆盖乱序聚类、空单元格与 CSV 引号转义。**真实 Excel 粘贴未手测**。 |
| 6 | 公式置灰 | `index.html` 离线时 formula tab `disabled` + title「公式识别需要模型」；CLI「公式」报错 `公式识别需要模型：请切换引擎到「模型」后重试`（无 `ai.chat` 调用）；`engine-test.js` 离线公式被拒。 |
| 7 | 模型缺失报错 | `models-test.js`：空目录点名 `PP-OCRv6_det_small.onnx` 缺失、只缺 cls 点名 `ch_ppocr_mobile_v2.0_cls_mobile.onnx`、假文件报哈希不符点名 det；脚本失败不降级（`models-test` + `offline-test`）。 |
| 8 | 冷启动计时 | CLI 日志：`离线冷启动：555 ms（Node.js 预热 432 ms）`（文字）、`离线冷启动：697 ms（Node.js 预热 580 ms）`（表格）；`offline-test.js` 断言首次 `fresh:true` 有 `coldStartMs`、二次 `coldStartMs=0`；60 s 从预热后计（`buildRunOptions` timeoutMs=60000）。 |
| 9 | 打包体积校验 | `package-plugins.ps1 -Only ocr -OutDir .tmp/dist-plugins`：`ocr-0.2.0-win-x64.zip` 42311501 bytes / unpacked 62.91 MB / 233 entries；`ocr-0.2.0-darwin-arm64.zip` 34473787 bytes / unpacked 55.5 MB / 232 entries；win zip 解包实跑 `node .tmp/ocr-pkg-check.js` 返回正确文本；临时 70 MB 文件触发超限失败（exit 1、无 zip，已清理）。**Python vendor（约 123 MB）不随包**，详见下方实现说明。 |
| 10 | macOS 可用 | **未验证（无 mac 环境，如实记录）**：成功产出 `ocr-0.2.0-darwin-arm64.zip`（含 `libonnxruntime.1.20.1.dylib` + `onnxruntime_binding.node` + 模型 + 源码，entries 232）；未在 mac 真机运行推理，未验证 Intel。 |
| 11 | 门禁 | `node --check` 5 个插件 JS + 5 个测试 JS 全通过；`node plugins/ocr/tests/run-all.js` 4/4 通过；`node scripts/check-frontend.js` 通过；`node scripts/check-i18n.js` OK（615 keys, 2 languages）；CLI 文字/表格/公式三命令结果见上（无模型配置下离线返回文本）。 |

### 实现说明

- 打包期按平台注入裁剪后的 `onnxruntime-node@1.20.1`（win-x64 额外带 `DirectML.dll`，1.20.1 binding
  加载即加载该 DLL；darwin-arm64 带 `libonnxruntime.1.20.1.dylib`），仓库不存二进制。
- Python 分支依赖 `plugins/ocr/vendor`（onnxruntime + numpy + Pillow 约 123 MB），超过插件导入
  64 MiB 上限，**不随发布 zip 分发**；发布包使用 Python 离线识别需用户环境已有对应依赖或另提供
  vendor 方案；Node 分支已随包完整可用。
- 详细实跑命令与未验证项见 `docs/verification.md` 的「OCR 插件离线识别（2026-12-16）」。

## 开放问题

| # | 问题 | 结论 | 理由 |
| --- | --- | --- | --- |
| 1 | 推理放哪 | 插件自己的 Node/Python 代码，走现有 `runtime.run` | 用户已定：不加 `pluginBin.run`；且这样宿主零改动 |
| 2 | 未配解释器时怎么办 | 离线版**不启用**，明确提示指路 | 用户已定；静默下载运行时会引入网络与安装风险 |
| 3 | Node 与 Python 优先哪个 | 都配了时用 Node | `onnxruntime-node` 两端都有预编译包，无需用户装构建工具链 |
| 4 | 模型与运行时怎么进包 | 构建期脚本下载校验 → 打包期按平台注入 | 仓库不存二进制；两个平台各出一份 zip 控制体积 |
| 5 | 是否支持 Intel mac | 打包脚本按 `darwin-arm64` 出；Intel 视 `onnxruntime-node` 是否提供对应预编译包再定，暂列为后续 | 现有 mac 发布目标是 arm64 |
| 6 | 是否顺带做"截图直送 OCR" | 不做 | 需要宿主选区直送通道，独立需求 |
