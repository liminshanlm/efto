# v0.1.5 发布准备：补齐 OCR 打包依赖、插件图标与升级版本

- **Date**: 2026-12-27
- **Status**: done
- **相关**: `.github/workflows/release.yml`、`scripts/package-plugins.ps1`、`scripts/fetch-ocr-models.ps1`、`docs/verification.md`、`docs/official-plugins.md`、`.agents/notes/implemented/process/2026-11-23-github-release-workflow.md`

## 根因与改动

- **OCR 打包依赖没有在发布 runner 上准备**。离线 OCR 进入发布脚本后，`package-plugins.ps1` 会读 `tools/ocr-models/` 与 `plugins/ocr/node_modules/`，两者都被 `.gitignore` 排除；release 工作流从未准备它们。在 Windows job 的插件打包之前新增两步：运行已有 `fetch-ocr-models.ps1`（自身逐项校验 SHA-256），以及 `npm ci --prefix plugins/ocr --ignore-scripts --no-audit --no-fund`（按锁文件还原本机已用版本；安装器脚本只处理 Linux CUDA，不用于 Windows/macOS 包）。不提交模型、动态库或依赖目录，不放宽打包校验。
- **全量打包被两个历史插件拦住**。`ai-chat` 与 `api-manager` 自开源导入就没有图标和 `logo` 字段。为它们自绘 256×256、透明圆角 RGBA 图标，沿用各自界面的蓝紫渐变/AI 标识与橙色 API 标识；清单只增加 `logo` 并升版，不改运行逻辑、权限或入口。两图均由本次发布准备新绘制，未复制第三方素材。
- **打包后实解码发现第三张坏图标，根因在脚手架 PNG 编码器**。`workflows/logo.png` 的 IDAT 解压失败；`logo_png_bytes` 只把最后一个 stored deflate 块置 BFINAL，原测试只看 chunk 外壳所以漏过。修复该字节并为原测试增加真实 RGBA 解码/透明角/中心色断言，先将断言跑红、再修绿；恢复后的 workflows 图标从原始存储像素重编码，保持 64×64、圆角透明与中心品牌色。保留原文件一份于本地临时备份，不提交旧坏图。
- **公开分发包的版本必须随内容变化**。末次已发布 tag 为 `v0.1.4`。应用统一版本从 `0.1.4` 升到 `0.1.5`（`Cargo.toml`、`Cargo.lock` 三个工作区包、`crates/app/tauri.conf.json`），后续由 `v0.1.5` tag 的 push 触发 release，不移动旧 tag。
- 相对 `v0.1.4` 插件版本处置：`ai-chat` 0.1.0→0.2.0（Agent、搜索直发等运行时行为变更）、`ipmsg` 0.3.0→0.3.1（macOS 剪贴板文件行为）、`translate` 0.1.0→0.2.0（统一窗口与语言选择）；`api-manager`、`dev-tools`、`file-share`、`hosts`、`quickweb`、`text-beautify`、`timestamp-ts` 因清单公开声明/权限或图标变更升修订号。`markdown` 0.3.0、`ocr` 0.2.0 已高于已发布的 0.2.0/0.1.0，保留；`workflows` 0.1.0 为首次随 Release 发布的新插件。

## 验证与边界

- 已读取现有 release 工作流及历史成功记录；`v0.1.4` 发布时不打包离线 OCR，所以历史绿灯不能覆盖该缺口。本地模拟安装步骤：在临时目录仅复制 OCR 的 `package.json` 与 `package-lock.json`，`npm ci --ignore-scripts --no-audit --no-fund` 退出 0，10 个包的发行内容含 win32-x64 的 DLL/binding 与 darwin-arm64 的 dylib/binding，四个 Node 依赖顶层 `require` 可加载；未运行原生推理。模型准备脚本在本地走缓存校验退出 0。YAML 解析确认这两个步骤位于 Windows 的 `Package plugin zips` 之前，macOS 不打包 OCR、由 Windows job 同时产出两个平台的 OCR zip。
- `scripts/package-plugins.ps1` 只读校验本地源码、已安装依赖与模型，再产出到临时目录，不改模型或依赖文件。其校验路径/体积边界继续有效；全量实跑结果与最终验证输出见 `docs/verification.md` 的本日 v0.1.5 小节。
- 本机按 Git for Windows 的 autocrlf 检出 `ipmsg/service.js` 为 CRLF；`ipmsg/tests/clip-test.js` 的 `\n}\n` 函数切片拿到空串，测试报 `readClipboardFiles is not a function`。这是 c9cc61e 引入的既有测试问题，不归因于运行时改动；在测试读入时统一换行，12/12 通过，未改 ipmsg 运行时或断言。归档校验须以实际 ZIP 条目名核对，Windows 产出的条目可能混用分隔符；onnxruntime-common@1.20.1 的 CJS 入口是 `exports['.'].require = ./dist/cjs/index.js`（不是不存在的 `dist/cjs/ort.js`）。
- 未在本机重新模拟干净的 GitHub runner 或重跑完整 Tauri 构建；实际 Windows/macOS 构建与 Release 上传由新 tag 的工作流验证。原工作区用户改动已先作为功能提交落库；本次发布准备只新增发布流程、清单/图标、版本/记录。

## 复用判据

以后新增需要在打包时读取的 gitignored 插件依赖时，要同时把「在干净 runner 可重复地取得该依赖」写进 release 工作流，并用全量插件打包（不是单插件或仅 `cargo test`）验证。版本复核以最近的已发布 tag 为基线看整个 tag 区间，不只看最后一个提交或工作区改动。
