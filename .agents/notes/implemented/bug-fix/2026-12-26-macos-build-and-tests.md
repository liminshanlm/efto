# macOS 构建与测试修复：win_settings 编译门、脚手架名称跨平台、固定夹具同组、index 漏计 bundle

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-result-preferences.md`、`docs/specs/2026-12-26-plugin-devtools.md`、`docs/macos-parity-todo.md`、`docs/verification.md`

## 现象

拉取 2026-12-26 批次（`2b623af`、`e5a53bc`）后在 macOS 上 `scripts/cargo.sh "build -p efto-app"` 直接编译失败；
修掉编译后 `cargo test --workspace` 还有两条单测失败；`efto-cli index --json` 在 mac 上 `apps:109` 但
`raw:0`、`sources` 全 0。

## 根因与改法

1. **`result_prefs.rs::is_reserved_word` 无条件引用了 Windows 专有模块**
   `crate::search::win_settings::PREFIX` 被 `#[cfg(windows)]` 挡在模块外，mac/Linux 编译报
   `cannot find win_settings in search`。改为 `#[cfg(windows)]` 单独一段判断；`ms-settings:` 只算
   Windows 的保留词（该平台没有这个入口，不该挡合法绑定词），mac 的
   `x-apple.systempreferences:` 仍由跨平台编译的 `sys_settings` 判定。
   测试同步改为按平台断言（mac 用 `x-apple.systempreferences:com.apple.preference.general`，
   Windows 另加 `ms-settings:display`）。顺带把只在测试里用的 `BTreeMap` 导入挪进 `mod tests`。
2. **`scaffold.rs::plugin_name_from_dir` 的路径切分随宿主平台变**
   用 `Path::file_name()` 切最后一段，mac 上把 `C:\Users\a\My First Plugin` 当整段，导出
   `c-users-a-my-first-plugin`（测试期望 `my-first-plugin`）。改为按 `/` 与 `\` 同切，两个平台的
   结果一致。
3. **`state::tests::pin_outranks_query_learning_in_search` 夹具跨了匹配等级**
   固定只在**同 reason 组**内抬升（`raise_to_group_head`），原测试取全表第一条与最后一条应用；
   mac 上 `aDrive` 是 `prefix`、`Photo Booth` 是 `word_start`，固定后组内最前不是被固定行。
   改为从第一个有同伴的 reason 组里取两条夹具，断言也只比该组内的最前一行。
4. **`efto-cli index --json` 的 `raw` / `sources` 漏了 `app_bundle`**
   `report.app_bundle` 只在统计里存在，CLI 的 `raw` 求和与 `sources` 对象都没带它，mac 上
   （只有 bundle 来源）显示 `raw:0`、各来源全 0。补进求和与 JSON，实测
   `{"apps":109,"raw":109,"sources":{"app_bundle":109,...}}`。

## 验证

- `scripts/cargo.sh "build -p efto-app"`：通过。
- `scripts/cargo.sh "test --workspace"`：efto-app 243 passed / 2 ignored、efto-core 391 passed、
  efto-jsrt 60 passed，0 failed。
- `bash scripts/verify.sh`：ALL CHECKS PASSED（含 check-query-consistency 16 项）。
- `efto-cli index --json`（macOS）：`apps:109 raw:109 app_bundle:109`。
- 新增批次能力在 mac 上的复跑证据见 `docs/verification.md`
  「2026-12-26 批次 macOS 复跑」与 `docs/macos-parity-todo.md` 第 65–81 行。

## 未改（留待后续）

- `spawn_index_watch` 未监听 macOS 的 `.app` bundle 目录（`/Applications`、`/System/Applications`、
  `~/Applications`），mac 上新增/删除 .app 仍靠 `refresh_interval_secs` 定时全量重建 ——
  `docs/macos-parity-todo.md` 第 67 行保持「待适配」。
- 官方三件套打包脚本只有 `scripts/package-plugins.ps1`，本机无 pwsh 未跑 —— 第 78 行保持「待适配」。
