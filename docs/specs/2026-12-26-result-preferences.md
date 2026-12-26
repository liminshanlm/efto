# 关键词绑定与结果管理

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P1
- **相关**: [路线图分派索引](../todo.md) 第 9 项，前置编号 3、8，[架构](../architecture.md)

## 背景与问题

来源别名无法表达用户对重名应用或不常用结果的选择。

## 目标与非目标

管理应用与已启用插件命令的别名、固定及隐藏，不修改源清单。

## 行为约定

1. 通过结果菜单设置精确别名、固定当前查询首选、隐藏目标，设置页可列出、解除和恢复。按稳定 ID 存储。
2. 先执行现有特殊入口判定，普通查询再应用隐藏、精确别名、显式固定、习惯学习及基础排序。绑定不自动执行。实际应用链为 `隐藏 → 别名 → 习惯学习 → 别名（再抬一次，压过学习）→ 固定`（`result_prefs::apply_user_preferences`，GUI 与 CLI 共用），最终优先级为 `固定 > 别名 > 学习 > 基础排序`。

## 边界与失败态

拒绝空值、重复绑定、保留命令和特殊入口冲突。失效项标记不可用，不按同名自动改绑。

## 涉及文件

- `crates/core/src/result_prefs.rs`（**新建**：`ResultPrefs`、`Alias`、`Pin`、`PrefError`、`normalize_word`、
  `is_reserved_word`、`is_bindable_kind`、`apply_prefs`（隐藏 + 别名）、`apply_pin`（固定，学习之后）、
  `raise_to_group_head`，10 个单测）
- `crates/core/src/lib.rs`（导出 `result_prefs`）
- `crates/app/src/state.rs`（`result_prefs` 字段 + `search()` 出口接 `apply_prefs` / `apply_pin`；2 个单测）
- `crates/app/src/commands.rs`（`result_prefs_state` / `result_pref_add_alias` / `result_pref_add_pin` /
  `result_pref_hide` / `result_pref_unhide` / `result_pref_remove_alias` / `result_pref_remove_pin`
  + `find_hit_for_pref` / `save_result_prefs`）
- `crates/app/src/lib.rs`（命令注册）
- `frontend/app.js`（结果行 `Tab` 菜单追加「设别名 / 固定首选 / 隐藏」；应用行也能 `Tab` 展开菜单）
- `frontend/settings.html` + `frontend/settings.js`（常规页「结果偏好」区块：列出 / 解除 / 恢复）
- `frontend/locales/{zh-CN,en-US}.json`（13 个新 key）
- `docs/architecture.md`、`docs/help.{zh-CN,en-US}.md`、`docs/macos-parity-todo.md`、`docs/todo.md`、`docs/verification.md`

未改动（原计划列出但不需要）：`crates/core/src/config.rs`（偏好单独落盘 `~/.efto/result-prefs.json`，
不塞进 settings.json，避免与既有设置节拍绑定）；`crates/core/src/search/service.rs`（服务层保持纯粹，
偏好在 `state.search()` 出口统一应用）。

## 验收标准

1. 绑定 wx 重启仍命中，解除后恢复原序，固定优先于学习。
2. 隐藏后搜索不出且可从设置恢复，停用插件不能借别名启动。
3. 冲突提示且旧配置不变，日期、计算、文件分数边界不变。

## 验证

1. 绑定 wx 重启仍命中，解除后恢复原序，固定优先于学习：
   - `prefs_roundtrip_through_disk`（写盘 → 读回完全一致，等价于重启后仍生效）。
   - `alias_binds_exact_word_and_records_stable_id`（`wx` 命中、大小写与空白不敏感、`w` / `wxx` 不命中）、
     `apply_hides_targets_and_raises_alias_to_group_head`（别名把目标抬到组首；解除后恢复原序 ——
     `remove_alias` 后 `apply_prefs` 不再改动顺序）。
   - **固定优先于学习**：`pin_wins_over_alias_and_target_absent_is_noop`（模拟学习把顺序反排，
     `apply_pin` 仍把固定目标抬回组首）+ `state::tests::pin_outranks_query_learning_in_search`
     （真实搜索路径：目标被学习计 5 次的对手也没能占首位）。
2. 隐藏后搜索不出且可从设置恢复，停用插件不能借别名启动：
   - `hide_filters_out_everywhere`（隐藏后结果消失，`unhide` 后重新出现）、
     `state::tests::hidden_target_disappears_and_returns_after_unhide`（真实搜索路径）。
   - 停用插件不能借别名启动：别名只影响排序与存在性（`apply_prefs` 只换槽位/过滤，不执行）；
     执行仍走 `open_plugin` → `registry.get()`（停用/平台不匹配/版本不兼容的插件查不到 →
     「插件未安装或清单无效」）。`apply_prefs` 从不调用任何执行路径（纯函数，测试可证）。
3. 冲突提示且旧配置不变，日期、计算、文件分数边界不变：
   - 冲突：`rejects_empty_duplicate_reserved_and_hidden_targets`（空值/重复/保留词/隐藏目标/
     非绑定类型各有 `PrefError` 与消息）、`pin_rejects_duplicates_and_reserved_words`。
     **旧配置不变**：这些拒绝都在 `add_alias`/`add_pin` 返回 `Err` 之前不发生任何写入
     （`ResultPrefs` 未被修改 —— 测试在出错后继续用同一实例断言既有绑定仍在）。
   - 边界不变：`is_reserved_word` 直接调计算器 / 系统时间 / 时间戳 / 系统设置前缀各模块的判据，
     所以「保留词」与这些入口同一口径；`file_and_time_rows_keep_their_slots`
     （别名只在同类同 reason 槽位里换位，计算行留在原位）；文件分数边界由既有
     `service` 测试覆盖（本轮未改 service）。
4. 回归与端到端（PowerShell 脚本实跑）：
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-core result_prefs"`：10 passed；
     `test -p efto-app --lib pin_outranks` / `hidden_target_disappears`：各 1 passed。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：app 193 / core 376 / jsrt 60，0 failed。
   - `node scripts/check-i18n.js`（706 keys）、`node --check frontend/{app,settings}.js`、`node scripts/check-frontend.js` 通过。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1`：`ALL CHECKS PASSED`。
   - 未验证：真实 GUI 下 `Tab` 菜单的三项与设置页「结果偏好」的交互（需真 WebView2 手测）；
     跨重启的实机手测（以落盘 + 读回测试代替）；未在 macOS 复跑。

经 PowerShell 脚本跑适用测试和 scripts/verify.ps1，未验完不得标为 done。

## 开放问题

仅精确词绑定，前缀扩展暂缓。审批时可指定其他方案。
