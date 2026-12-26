# 已开窗口搜索与切换

- **Date**: 2026-12-19
- **Status**: approved（代码已落地；GUI 手测与 verify.ps1 待补）
- **优先级**: P2
- **相关**: `docs/todo.md` 候选池 #7、`crates/app/src/winproc.rs`、`crates/app/src/tile.rs`

## 背景与问题

`winproc` 已经有窗口枚举（`windows()`）、按标题/进程查找（`find()`）与前台切换（`activate()`），
CLI `ps` / `focus` 也走这套。但搜索框里输窗口名没有任何入口，用户只能 Alt+Tab。
本次把已开窗口接进搜索框，作为低分补充源。

## 目标与非目标

**目标**：在搜索框直接输入关键词，当前可见顶层窗口按标题/进程匹配，结果以低分追加在
应用条目之后；回车把该窗口切到前台（最小化会先还原），并收起搜索框。

**非目标**：不做 Alt+Tab 替代的窗口缩略图；不列最小化窗口；不做窗口关闭/最大化等新操作；
不做窗口结果的其他动作菜单；不做跨虚拟桌面窗口。

## 行为约定

1. 触发：输入 ≥2 个字符时启用（与文件源一致），直接输入即可，不要求前缀。
2. 数据源：只取当前可见的顶层窗口，过滤规则与「平铺窗口」的候选一致——排除最小化、
   无标题、工具窗口（`WS_EX_TOOLWINDOW`）、owned 窗口、桌面/任务栏类窗口、其他虚拟桌面
   的 cloaked 窗口、以及 efto 自身进程。
3. 匹配：窗口标题与进程名都参与，复用现有 `SearchText`（含中文拼音/首字母）；分数按
   匹配度折算后压到应用条目之下（基数 220，低于应用的 234 下限），最多 5 条。
4. 结果行：标题为窗口标题，副标题为 `进程名 · Enter 切换`；来源标签「已开窗口 · Enter 切换」。
5. 执行：`HitPayload::FocusWindow` 走 `winproc::activate`，失败原样报错（如 Windows 前台
   锁定），成功后收起搜索框。`activate` 区分「指定窗口已置顶」与「只激活了应用、指定窗口
   未能置顶」（如 macOS 未授权辅助功能时 AX 前置失败）；后者如实提示降级结果，
   不谎报"已切换到"。
6. 命令前缀、网页搜索触发词、系统命令、`ms-settings:` 前缀命中时不追加窗口结果（与文件源
   的让路规则一致）。
7. CLI：`efto-cli search` 同样补窗口行，`--kind window` 只筛窗口行。

## 边界与失败态

- 命名并发的窗口点击时已关闭：`activate` 返回错误并 toast，不静默失败。
- 只激活应用、窗口未置顶（AX 不可用/被拒）：提示"已激活应用，但未能置顶该窗口"，
  不静默降级；CLI `focus --json` 以 `window_raised` 字段区分（`--dry-run` 为 `null`）。
- 无可见窗口 / 无匹配：不追加任何行。
- 平台：Windows 与 macOS 共用 `tile::enumerate` 的候选过滤；其他平台返回空。
- 窗口标题为空（macOS 无屏幕录制权限时的允许降级）不进入结果。

## 涉及文件

- `crates/core/src/lib.rs`（`ItemKind::Window`）
- `crates/core/src/search/mod.rs`（`HitPayload::FocusWindow`）
- `crates/app/src/winsource.rs`（新增：窗口搜索源与纯函数打分）
- `crates/app/src/tile.rs`（暴露 `visible_candidates()`）
- `crates/app/src/commands.rs`（`search` 追加窗口行、`invoke_hit` 执行切换）
- `crates/app/src/cli.rs`（`parse_kinds` 认 `window`、`cmd_search` 追加）
- `frontend/app.js`（来源标签）+ `frontend/locales/*`
- `docs/help.zh-CN.md` / `docs/help.en-US.md`、`docs/macos-parity-todo.md`

## 验收标准

1. 输入「记事本 / notepad / jsb」等关键词，应用条目仍在前，窗口条目低分追加在后。
2. 回车后目标窗口切到前台，搜索框收起；最小化窗口不进入结果。
3. 1 个字符不触发；命令/网页搜索/系统命令/`ms-settings:` 输入后不出现窗口行。
4. efto 自身窗口不出现；工具窗口、无标题窗口不出现。
5. `efto-cli search <关键词> --kind window --json` 返回窗口行，字段含 `kind=window`、
   `payload.type=focus_window`。

## 验证

- 单测：`cargo test -p efto-app winsource` 4 passed（短查询不出、标题/拼音/首字母命中、分数低于 234 且递减、空标题跳过）。
- `cargo test -p efto-app` 153 passed（1 ignored）；`cargo check --workspace --tests` 通过。
- `node scripts/check-i18n.js`（643 keys）、`node scripts/check-frontend.js` 通过。
- CLI 实跑：`efto-cli search explorer --kind window --json` 返回 `kind=window`、`payload.type=focus_window`；`search TIMO` 里窗口行追加在应用之后。
- 未做：`scripts/verify.ps1`；GUI 手测（回车切换、最小化窗口不出现、让路规则）。

## 开放问题

- 已定：触发方式为「直接输入，低分追加」（用户确认）。
- 已定：只列当前可见顶层窗口（用户确认）。
