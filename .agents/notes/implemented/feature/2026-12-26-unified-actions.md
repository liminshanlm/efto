# 统一结果动作与插件扩展（第 8 项）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-unified-actions.md`、`docs/architecture.md`（统一结果动作）、`docs/plugin-development.md`（清单 `actions`）

## 做了什么

- `crates/core/src/actions.rs`（新建）：`TargetKind`、`ActionSource`、`Action`、`ActionRegistry`
  （重复 ID 拒绝、内置在前 + 同组稳定 ID 排序、`from_manifest` 纯数据解析、`builtin()`）、
  `ExecCheck` + `check_execute`。9 个单测。
- `crates/app/src/actions.rs`（新建）：`registry_of` / `actions_for` / `find_action` / `recheck`，
  执行前的四类复查（动作不在 / 目标失效 / 插件停用 / 权限被拒）。4 个单测。
- `crates/app/src/commands.rs`：`result_actions` / `result_action_check` / `result_action_run`。
- `frontend/app.js`：文件菜单改走 `result_actions('file')`（保留旧顺序与短名映射，追加插件动作）；
  窗口行 `Tab` 展开菜单、`Esc` 退一级恢复选中行；抽出 `placeMenu` 复用。
- `manifest.rs` 加 `actions` 字段；`plugin-sdk/efto.d.ts` 加 `EftoManifestAction`；6 个词典 key。

## 坑

- 第一版把窗口行的目标载荷写成字符串拼接（`pid|hwnd`）再拼回 hit，绕而且易错 ——
  改成直接保存原 hit 对象，动作点击时用它执行（`payloadOf(hit)` 只用于宿主复查）。
- `ActionRegistry` 一开始只暴露 `for_target`，`registry_of` 收集"已注册 ID"需要全部 ID ——
  用四类目标取并集（每条动作至少有一个 target），避免为它再加接口。
- 内置动作表原本漏了 `file.remove_buffer`（`file_action` 接受这个短名，来自文件缓冲窗口），
  对账测试 `file_buffer_short_names_match_unified_action_ids` 直接抓到 → 补进表。
- `app.js` 的新词典 key（`actions.app.launch` 等 6 个）漏写，`check-i18n` 立刻报
  「引用了不存在的 key」—— 守卫有效。
- `app/src/actions.rs` 的单测不能借 `state::tests::NullHost`（tests 模块内私有）→
  在本地定义一个最小 `NullHost` 实现。

## 验证

- `cargo test -p efto-core actions`：9 passed；`cargo test -p efto-app --lib actions`：4 passed。
- `cargo test --workspace`：app 185 / core 357 / jsrt 60，0 failed。
- `check-frontend` / `check-i18n`（693 keys）/ `node --check frontend/app.js` 通过。
- `scripts/verify.ps1`：ALL CHECKS PASSED。

## 未验证

- 真实 GUI 下文件 / 窗口行的菜单展开与 Esc 恢复。
- 插件声明的动作在真实插件上的点选（单测 + 纯数据解析覆盖）。
- macOS 未复跑。
