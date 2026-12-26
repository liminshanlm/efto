# macOS 同步清单收尾：补齐 mac 侧实现与验证证据

- **Date**: 2026-12-18
- **Status**: done
- **相关**: `docs/macos-parity-todo.md`、`docs/verification.md`（macOS 同步清单收尾一节）、
  `docs/specs/2026-12-01-macos-autostart-at-login.md`、`docs/specs/2026-12-01-macos-bundle-efto-cli.md`

## 背景

`docs/macos-parity-todo.md` 里 23 条「待同步 / 适配中」（11 条待同步、11 条适配中 + 1 条）。
逐条过了一遍：绝大多数 Windows/mac 共享实现已就绪，缺的是 mac 侧的验证证据；唯一真正只在
Windows 上跑的代码路径是 ipmsg 的剪贴板文件读取（`clip.ps1` + `powershell.exe`）。

## 改动

- **ipmsg 剪贴板文件读取（真适配）**：`plugins/ipmsg/service.js::readClipboardFiles` 增加
  `process.platform === 'darwin'` 分支，用 `osascript -l JavaScript -e '...'` 读
  `NSPasteboard` 的 `NSURL` 文件 URL，输出同样 `{files, error}` 交给上层过滤；
  Windows 分支（`clip.ps1`）不变。`plugins/ipmsg/tests/clip-test.js` 补 5 项 macOS 用例，
  沙箱增加 `process.platform` 与 `execFile` 入参记录。
- **mac 编译修复**：`detect.rs` / `scroll.rs` 的 `crate::ax::*` 改 `crate::tile::ax::*`；
  `screenshot.rs::virtual_desktop_rect` mac 分支宽高 `as u32` 改 `as i32`；
  `scroll.rs` 宽度比较改整数（详见 `2026-12-18-macos-app-compile-ax-paths.md`）。
- **验证脚本对齐**：`scripts/verify.sh` 增加 `node scripts/check-shot-geom.js`（`verify.ps1`
  已有，两侧检查清单以 `docs/verification.md` 为唯一事实源）。
- **文档**：`docs/macos-parity-todo.md` 23 行状态置「已同步」并在备注写明验证方式与未手测项；
  两份 macOS spec 置 `done` 并补验证表；`docs/verification.md` 追加实跑记录与未验证清单。

## 验证

- `bash scripts/cargo.sh "test --workspace"`：app 180 / core 272 / jsrt 48，全部通过。
- `bash scripts/verify.sh`：ALL CHECKS PASSED。
- `node plugins/ipmsg/tests/run-all.js`：6/6 文件；`clip-test.js` 12/12（含 5 项 macOS 用例）。
- `node plugins/markdown/tests/run-all.js`、`node plugins/ocr/tests/run-all.js`：各 4/4 文件。
- `node scripts/check-i18n.js`（632 keys, 2 languages）、`check-frontend.js`、`check-shot-geom.js`：通过。
- OCR 离线推理在 mac 真机通过：Homebrew node v26.8.1、系统 python3 3.12.2 均识别样例图；
  CLI `plugin-run ocr` 返回 `engine=local localRuntime=node`。

## 遗留 / 边界

- TIMO 自带 node（Electron `ELECTRON_RUN_AS_NODE=1`）加载 `onnxruntime_binding.node` 报
  `DEP_MISSING`（Team ID 不一致），未在本轮修，记录在 `docs/verification.md`。
- 需要真人看界面的项（设置页开机启动勾选、截图/取色器/钉图手势、WKWebView 交互、划词翻译
  三组 MaskCommand 对照、ipmsg 真实 Finder 粘贴）仍列在 `docs/verification.md`「未验证」。
