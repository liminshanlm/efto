# 三功能（外观/窗口切换/截图 OCR）审查修复

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-19-appearance-customization.md`、`docs/specs/2026-12-19-window-switcher-search.md`、`docs/specs/2026-12-19-screenshot-to-ocr.md`、`docs/verification.md`（同名小节）、`docs/macos-parity-todo.md` 行 57-59

## 背景

`cc3154a..be445d3` 的代码审查（agent-1 静态审查）报了 8 个问题。2026-12-26 逐条处置：#3-#8 修掉，
#1/#2（截图覆盖层独立 Ctrl+Space 快捷键、OCR 进划词/片段复制流程）**判定为无需求依据**——
全仓（含 git 历史）grep `Ctrl+Space` 仅 2 处无关命中，`screenshot-to-ocr` spec 非目标明确
"不做截图后自动 OCR（必须用户点按钮）"，specs/todo/notes/help 均无此需求；留待老单定夺是否立 spec。

## 修复内容与原因

1. **截图 OCR 失败态违反 spec（#3）**：`crates/app/src/commands.rs` `screenshot_finish` 的 `"ocr"`
   分支原在 `open_plugin` 之前 `close_screenshot_overlays`，插件启动失败后选区已丢、不可重试，
   与 spec 约定 4"失败…截图区保留，可重试"矛盾。改为 `open_plugin` 成功后才关覆盖层；
   成功文案改 `Ok("已送入 OCR")`（原先用 `out.message` 即插件行标题）。
   spec 约定 3 的顺序措辞同步修正（其"关闭覆盖层 → open_plugin"与约定 4 内部矛盾，以约定 4 为准）。
2. **settings.json 单字段类型错清空全部设置（#4）**：`crates/core/src/config.rs` `Appearance`
   原整体 `Deserialize`，`"panel_opacity": "abc"` 这类坏值让整份 Settings 解析失败走
   `Self::default()`（热键/主题/模型全没）。改为 `impl<'de> Deserialize<'de> for Appearance`
   逐字段兜底（照 `ShotDetectMode` 的 `serde_json::Value` 路径）：非法类型各回默认
   （spec 边界"非数字回退 90"），`normalize()` 钳制照旧。回归测试
   `appearance_bad_field_types_do_not_reset_all_settings`。
3. **GUI/CLI 窗口补充不一致（#5）**：GUI `hits.extend(winsource::hits(&query))` 不截断、让路
   用 `command::parse(...).is_some()`；CLI 用 `hits.first().kind == Command` 判令 + `take(room)`
   截断，note 自称"保持一致即可"实际不一致。统一抽到 `crates/app/src/winsource.rs`：
   `supplement_blocked`（命令/网页搜索/系统/ms-settings 让路谓词）、`supplement`（窗口行按空位
   追加，`LIMIT=5` 内）、`extend_within_limit`（文件行同一口径），GUI `search`/`search_files`
   与 CLI `cmd_search` 全走这三个函数。依据 winsource 模块注释"只填空位，绝不抢应用的位次"。
   新增 `supplement_blocked_yields_to_commands_and_triggers`、
   `extend_within_limit_fills_only_empty_slots` 两测。
4. **显式 90% 不透明度浅色下不生效（#6）**：`frontend/theme.js` 对 `pct === 90` 不覆盖 `--bg`
   （注释称"保留浅色 0.94 底色"），但 spec 行为约定"`--bg` 的 alpha 替换为 `panel_opacity`"。
   删特判恒覆盖。**副作用**：浅色默认观感 0.94→0.90（按 spec 口径是正确行为，已注明）。
5. **mac AX 抬窗失败静默降级（#7，diff 外既有行为但新功能继承）**：`crates/app/src/winproc.rs`
   `activate` 原 AX 前置失败仅 warn 后 `Ok(())`，GUI 随后报"已切换到 X"可能只是应用到前台。
   违反硬约定 3"失败要明确报错，不能静默成功"。新增 `WindowRaise::{Raised, AppActivatedOnly}`
   枚举（部分成功不走 `Err`，否则未授权辅助功能的用户整个切换不可用）：
   GUI FocusWindow 文案分流（真置顶→"已切换到 X"；仅激活→"已激活 X 的应用，但未能置顶该窗口
   （可能未授权辅助功能）"）；CLI `focus` 人类输出加"已激活应用（未能置顶窗口）"档，
   `--json` 新增 `window_raised` 字段（`true`/`false`，`--dry-run` 为 `null`）。
6. **`settings:appearance` 广播到不了 long-controls/note（#8）**：两页未引 `theme.js`。
   补 `<script src="theme.js">`；`long-controls.html` 按钮/边框色改 `rgba(var(--accent-rgb,
   120, 162, 255), …)` 兜底（note.html 是便签纸拟物配色，不接强调色，只收主题广播）。

## 验证程度

- `bash scripts/cargo.sh "check -p efto-app --lib"` 通过；`test -p efto-core appearance` 3 passed；
  `test -p efto-app --lib` 185 passed（唯一失败 `tile_then_undo_restores_geometry_or_skip`
  为 MEMORY.md 记录的本机已知预存在失败）；`build --bin efto --bin efto-cli` 通过。
- CLI 冒烟：`focus --pid 999999` → exit 3 `not_found`；缺参 → exit 2 `bad_args`；
  dry-run → `window_raised: null`；真实切换 → `window_raised: true`。
- 帮助文档（zh/en）"已开窗口"条目、window-switcher spec 行为约定 5 与边界、
  macos-parity-todo 行 57-59、verification.md 均同步。
- 未验：Windows 侧未复跑（本机 macOS）；OCR 完整识别链待装插件环境。
