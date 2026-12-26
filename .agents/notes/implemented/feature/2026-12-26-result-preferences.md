# 关键词绑定与结果管理（第 9 项）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-result-preferences.md`、`docs/architecture.md`（关键词绑定与结果管理）、`docs/help.{zh-CN,en-US}.md`（结果偏好）

## 做了什么

- `crates/core/src/result_prefs.rs`（新建）：`ResultPrefs`（别名 / 固定 / 隐藏）、`PrefError` 六类、
  `normalize_word`、`is_reserved_word`（直接调计算器 / 系统时间 / 时间戳 / 系统设置前缀的判据）、
  `is_bindable_kind`、`apply_prefs`（隐藏 + 精确别名）、`apply_pin`（固定）、`raise_to_group_head`。
  10 个单测。
- `crates/app/src/state.rs`：`result_prefs` 字段、落盘在 `~/.efto/result-prefs.json`；
  `search()` 出口顺序：隐藏 → 别名 → 学习 → 固定。2 个单测。
- `crates/app/src/commands.rs`：7 个命令 + `find_hit_for_pref`（按稳定 ID 从索引 / 注册表取那一行）。
- `frontend/app.js`：结果行 `Tab` 菜单末尾三项；应用行也能 `Tab` 展开菜单。
- `frontend/settings.{html,js}`：常规页「结果偏好」区块（列出 / 解除 / 恢复）。13 个词典 key。

## 坑

- **固定不能在学习之前做**：实测 `state::tests::pin_outranks_query_learning_in_search` 直接抓到
  学习把固定目标换了走，于是拆成 `apply_prefs`（学习前）与 `apply_pin`（学习后）两段。
- `1700000000` 这类纯数字**不是**时间戳入口（timestamp 模块刻意不劫持它，交给工具/插件），
  所以它不算保留词；测试一开始把它写进保留词列表导致失败 —— 改为 `2026-11-16`。
- **zh-CN.json 里写成了 JS 字符串拼接**（`"..." +` 换行），整份 JSON 解析失败，`check-i18n`
  刷出一屏「缺少 key」；改回单行后恢复。
- `search::service::app_pin_hit` 是私有函数，命令里要用得自己用 `SearchHit::new` 构造那一行。
- help.en-US 里已有一段 "Window actions"（原有），新段落追加时旧 hunk 匹配不上导致整个 patch 回滚；
  中英文两处都改为单独追加并核对行号。

## 验证

- `cargo test -p efto-core result_prefs`：10 passed。
- `cargo test --workspace`：app 193 / core 376 / jsrt 60，0 failed。
- `check-i18n`（706 keys）/ `check-frontend` / `node --check` 通过；`scripts/verify.ps1`：ALL CHECKS PASSED。

## 未验证

- 真实 GUI 下 `Tab` 菜单三项与设置页「结果偏好」的交互。
- 跨重启的实机手测（以「写盘 → 读回」代替）。
- macOS 未复跑。
