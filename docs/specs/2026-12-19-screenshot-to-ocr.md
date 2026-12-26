# 截图选区直达 OCR

- **Date**: 2026-12-19
- **Status**: approved（代码已落地；GUI 手测与 verify.ps1 待补）
- **优先级**: P2
- **相关**: `docs/todo.md` 候选池 #6、`plugins/ocr/main.js`、`crates/app/src/commands.rs`

## 背景与问题

截图已有选区与标注合成（`screenshot_finish`），OCR 插件也能接受「`ocr` + 图片路径」的
payload 直接识别（`plugins/ocr/main.js` 的 `onPluginEnter`）。两边各做了一半，缺一条
「选区 → 识别」的入口，用户要先把截图存盘再切到 OCR 插件里选图。

## 目标与非目标

**目标**：截图工具栏新增「识别文字」按钮：把当前选区（含标注）落成临时 PNG，唤起 OCR
插件并直接开始识别；复用插件已有链路，不改 OCR 插件代码。

**非目标**：不在截图窗口内自建结果面板；不做多选区/批量识别；不做截图后自动 OCR
（必须用户点按钮）；不改离线/模型引擎的切换逻辑。

## 行为约定

1. 工具栏在「长图」旁新增「OCR」按钮（`#btn-ocr`），title「识别文字 (OCR)」。
2. 点击走现有 `screenshot_finish`，`action = "ocr"`；与复制/保存一样带标注合成
   （`overlay` 存在时用合成图）。
3. 后端动作顺序：先确认 OCR 插件可用（否则明确报错，不关选区）→ 选区 UTF-8 PNG 写到
   临时目录 `%TEMP%/efto/shot-ocr-<毫秒>.png` → 以
   `open_plugin(..., "ocr", "ocr", 路径)` 唤起插件，成功后关闭截图覆盖层（启动失败不关，
   保证约定 4 的可重试）；插件 `onPluginEnter` 拿到路径后自动识别。
4. 成功返回「已送入 OCR」提示；失败（插件未安装、写盘失败、插件启动失败）返回错误
   文本，截图区保留，可重试。
5. 不写 `settings`，不改 `shot_*` 字段；临时文件与 `paste_image` 同落在临时目录（不自动清理）。

## 边界与失败态

- OCR 插件未安装 / 被停用 / 无可用入口：返回「OCR 插件未安装或不可用」，覆盖层保持。
- 选区过小（<3px）：沿用前端 `shot.err.noSelection`。
- 长图模式下工具栏整体隐藏，OCR 不可用（与其它工具一致）；已标注的选区送出的图包含标注。
- 插件窗口复用既有窗口；再次触发不重载只更新 payload（OCR 插件当前行为）。

## 涉及文件

- `crates/app/src/commands.rs`（`screenshot_finish` 的 `ocr` 分支 + 临时文件）
- `frontend/screenshot.html`（`#btn-ocr`）、`frontend/screenshot.js`（点击与长图禁用）
- `frontend/locales/zh-CN.json` / `en-US.json`（`shot.ocr*`）
- `docs/help.zh-CN.md` / `docs/help.en-US.md`、`docs/macos-parity-todo.md`

## 验收标准

1. 截图选区后点 OCR，OCR 插件窗口打开并自动开始识别（离线引擎可用时不出本机）。
2. 带标注的选区送出的图包含标注。
3. OCR 插件未安装时点击得到明确错误提示，选区不消失。
4. 长图模式下 OCR 按钮禁用。
5. 临时文件落在 `%TEMP%/efto/`，不写数据目录与用户截图目录。

## 验证

- `cargo test -p efto-app` 153 passed（1 ignored）；`cargo check --workspace --tests` 通过。
- `node --check frontend/screenshot.js`、`node scripts/check-i18n.js`（643 keys）、`node scripts/check-frontend.js` 通过。
- 未做：GUI 手测（选区点 OCR 出插件窗口并识别、无插件场景报错）；`scripts/verify.ps1`。

## 开放问题

- 已定：结果落在 OCR 插件窗口（用户确认）。
