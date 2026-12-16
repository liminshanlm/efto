# 切换语言后内置动作/工具标题不跟随

- **Date**: 2026-12-16
- **Status**: done
- **相关**: `docs/architecture.md`（多语言）、`docs/verification.md`（2026-12-16 条目）、
  `frontend/locales/{zh-CN,en-US}.json`、`crates/app/src/i18n.rs`、`crates/app/src/commands.rs`

## 现象

设置里切到 English 后，主窗口静态文案（占位符、Settings、RECENT/TOOLS 分组名）都变英文，
但常用工具与搜索结果里的“截图 / 剪贴板 / 便签纸 / 操作窗口”等仍是中文。

## 根因

内置动作标题写在 `crates/core/src/search/service.rs` 的 `BuiltinAction::title()`（中文常量），
core 不依赖前端词典，`commands::search` 直接把命中原样返回；前端只翻译 `data-i18n*` 与
`T()/TF()` 的静态文案，不碰命中标题。

## 改法

- 动作名（`BuiltinAction::name()`）是稳定 id，标题改为在宿主出口按语言翻译：
  `i18n::localize_action_hits(&mut hits, lang)` 在 `commands::search` 里对 `HitPayload::Action`
  命中写回 `action.<name>.title`；普通搜索结果里的 `内置指令` 副标题同步翻成 `action.subtitle`。
- 默认面板命中的副标题（core 写死的“常用工具”）不参与翻译，因为卡片不展示副标题，
  该文案由分组标题 `main.group.tools` 负责。
- 两份词典补 16 个 `action.*.title` 与 `action.subtitle`；动作 id 与 key 的对应由
  `every_builtin_action_has_title_key` 测试守护，新增动作漏 key 会直接失败，避免静默回退中文。
- CLI 走 `efto_core::search::SearchService` 而不是 `commands::search`，输出保持现状（中文），
  不在本次范围内。

## 验证

- `cargo test -p efto-app --lib i18n`：7 passed，含 `every_builtin_action_has_title_key`、
  `action_hits_follow_language`。
- `node scripts/check-i18n.js`：OK（632 keys × 2 语言）。
- 发现既有死代码（未改动）：`crates/app/src/permissions.rs` 的 `request_screen_recording_once`
  与 `REGRANT_HINT`、`crates/app/src/windows.rs` 的 `main_state` / `main_on_screen` 有
  `never used` 告警，与本任务无关。
