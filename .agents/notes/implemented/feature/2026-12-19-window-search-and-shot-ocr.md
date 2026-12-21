# 已开窗口搜索 + 截图选区直达 OCR

- **Date**: 2026-12-19
- **Status**: done
- **相关**: `docs/specs/2026-12-19-window-switcher-search.md`、`docs/specs/2026-12-19-screenshot-to-ocr.md`

## 已开窗口搜索

- `ItemKind::Window` + `HitPayload::FocusWindow { pid, hwnd }`；`tile::visible_candidates()` 复用
  平铺的候选过滤（排除最小化、工具窗口、owned、桌面/任务栏、cloaked、efto 自身）。
- `winsource::match_windows` 纯函数：复用 `SearchText`（标题 + 进程名，含拼音/首字母），
  1000 分制折到 220 封顶再按名次递减，永远低于应用（应用下限 234）；最多 5 条。
- `commands::search` 追加窗口行；命令前缀/网页搜索/系统命令/`ms-settings:` 命中时让路。
- `invoke_hit` 按 hwnd 重新 `winproc::info` 再 `activate`，窗口已关就报错。
- CLI：`--kind window`、`cmd_search` 同样追加。

## 截图 → OCR

- `screenshot_finish` 新 `"ocr"` 分支：先查 `registry.get("ocr")` 可用（不可用直接报错、选区保留），
  选区（含 overlay 标注）写 `%TEMP%/efto/shot-ocr-<ms>.png`，关覆盖层，`open_plugin("ocr","ocr",路径)`。
- 工具栏 `#btn-ocr`，词条 `shot.ocr` / `shot.ocr.title`；长图模式下工具栏整体隐藏。

## 踩到的坑

- `SearchText::build` 要传 `&[&str]` 切片，不是数组字面量。
- 实测窗口枚举：当前桌面「计算器/设置」等是 cloaked（其他虚拟桌面），按设计不列出；
  窗口行只在 `--kind window` 下能直接看到，普通 `search` 因 limit 被应用占满而被截断。
- GUI `search` 与 CLI `search` 的窗口追加各自做了一遍让路判断，保持一致即可。

## 验证

- `cargo test -p efto-app` 153 passed（含 winsource 4 项）；`cargo check --workspace --tests` 通过。
- `node scripts/check-i18n.js`（643 keys）、`node scripts/check-frontend.js`、`node --check` 通过。
- CLI：`search explorer --kind window --json` 返回 `window` 行与 `focus_window` 载荷。
- 待补：`scripts/verify.ps1` 与 GUI 手测。
