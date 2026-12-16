# OCR 插件支持离线识别（PP-OCRv6，插件自带模型）

- **Date**: 2026-12-16
- **Status**: done
- **相关**: `docs/specs/2026-12-16-ocr-offline-engine.md`、`docs/plugin-development.md`、
  `docs/verification.md`、`plugins/ocr/*`、`scripts/fetch-ocr-models.ps1`、`scripts/package-plugins.ps1`

## 做了什么

- 插件 `ocr` 新增离线 OCR 引擎：PP-OCRv6 det/rec small + PP-OCRv4 mobile cls + `ppocrv6_dict.txt`，
  由插件自己的 Node/Python 脚本推理，经现有 `efto.node.run` / `efto.python.run` 拉起，宿主零改动。
- `plugins/ocr/offline.js`：引擎三态（`local`/`model`/`auto`，存 `efto.kv` 的 `ocr.engine`）、
  解释器探测（5 s 探针、结果缓存）、预热与冷启动单独计时（60 s 单图上限从预热后起算）、
  stdout 末尾 JSON 解析（含 Node `\uXXXX` 转义）、非零退出/坏输出/超时/未配置归类。
- `plugins/ocr/ocr-node.js` / `ocr-python.js`：同一算法的推理源码字符串。Node 依赖
  `onnxruntime-node@1.20.1` + `pngjs` + `jpeg-js`；Python 依赖插件 `vendor/` 下的
  onnxruntime/numpy/Pillow，且每次显式 `sys.path.insert(0, os.path.abspath('vendor'))`。
- `plugins/ocr/table.js`：按纵向中心聚行、x 区间聚列（阈值 = 中位行高/宽 × 0.5），输出 TSV，
  UI 提供「复制为 CSV」。
- `plugins/ocr/main.js` / `index.html` / `style.css`：引擎栏（离线/模型/自动）、无解释器时离线置灰
  并显示精确提示「离线识别不可用（需在 设置 → 运行时 配置 Node 或 Python）」；显式 `local`
  缺解释器直接报错不降级；离线公式置灰提示需要模型；结果状态/冷启动日志；重置消息。
  在线模型路径保持原 `efto.ai.chat` 调用不变。
- `scripts/fetch-ocr-models.ps1`（纯 ASCII）：下载四个模型到 `tools/ocr-models`（gitignored），
  逐个 sha256 校验，不符删除并失败。
- `scripts/package-plugins.ps1`：对 `ocr` 按 `win-x64` / `darwin-arm64` 出两份 zip，复制源码（排除
  node_modules/vendor/models/tests）、模型与裁剪后的 `onnxruntime-node` 原生库；压缩前硬校验
  64 MiB 与 5000 条目，超限直接失败。win 包额外带 `DirectML.dll`，darwin 包带
  `libonnxruntime.1.20.1.dylib`。
- 删除旧的 `plugins/ocr/node-script.js`（在线提示词脚本，已被替代且无引用）。

## 决策与偏差

- 仓库不存 ONNX Runtime 原生二进制：打包期按平台注入裁剪后的 `onnxruntime-node` 1.20.1。
  原 spec 非目标写成"插件目录不带 exe/dylib/dll、不内置 ONNX Runtime 原生二进制"，与行为约定 3/4、
  验收 1/9 冲突；已把 spec 非目标改成与实现一致的表述（仓库不存二进制，发布包按平台注入，
  运行时仍走 `node.run`）。
- `onnxruntime-node` 从最新版降到精确 `1.20.1`：1.31.1 的 darwin dylib 45 MB + 模型超 64 MiB；
  1.20.1 打包后 win 62.91 MB / entries 233、darwin 55.5 MB / entries 232，均低于上限。
- 1.20.1 的 win32 binding 在模块加载时就会加载 `DirectML.dll`（即使只用 CPU 会话，缺失报
  error code 126），所以 win zip 必须带 DirectML.dll；已解包实跑验证。
- Python `vendor`（onnxruntime + numpy + Pillow 约 123 MB）无法进 64 MiB 包：发布 zip 只含
  Node 运行时与模型；仓库开发环境的 Python 分支用 `plugins/ocr/vendor`，发布包 Python 离线识别
  需环境自带这些依赖（已写入 spec 验证与 `docs/verification.md` 的限制说明）。
- cls 模型实际用 PP-OCRv4 mobile cls 而非 v6（v6 没有单独的 cls 权重包）；spec 目标 1 已按实际对齐。
- `detect_esm` 逐行扫描 `^\s*(import |export )`，Python 模板字符串里的行首 `import` 会被误判为
  ESM；`ocr-python.js` 的 Python import 写成 `${'import'} ...` 模板插值规避。以后插件里内嵌
  Python/其它语言的源码字符串也要注意这条。

## 验证

见 `docs/verification.md`「OCR 插件离线识别（2026-12-16）」与 spec 验证表。核心证据：
`node --check` 全部通过；`node plugins/ocr/tests/run-all.js` 4/4 通过；`check-frontend`/`check-i18n`
通过；CLI 离线文字/表格/公式结果符合预期（冷启动 555/697 ms 单独记录）；win zip 解包实跑识别正确；
超 64 MiB 打包失败且不出 zip；darwin zip 产出但未在 mac 真机运行；断网 GUI 与 Excel 粘贴未手测。
