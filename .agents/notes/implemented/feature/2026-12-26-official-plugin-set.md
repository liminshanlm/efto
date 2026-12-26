# 官方插件集合与兼容验收（第 15 项）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-official-plugin-set.md`、`docs/official-plugins.md`

## 做了什么

- `docs/official-plugins.md`（新建）：首批三件套目录页 —— `timestamp-ts` / `text-beautify` / `markdown`，
  含用途、入口（触发词）、离线能力、依赖、支持平台、最小权限、打包与导入、升级与停用。
- `scripts/package-plugins.ps1`：**发布闸门** —— 缺 `logo` 字段 / 图标文件不存在 /
  没有可运行入口（`main` 与 `index.html` 都没有，且 `main.js` 可回退 `main.ts`）时
  `throw` 并指出插件 id；新增 `-PluginsRoot` 参数供夹具测试。
- `plugins/markdown/efto-plugin.json`：补 `permissions: ["clipboard"]`（UI 里用了 `host.copyText`）。
- `crates/app/src/actions.rs`：新测试 `disabled_plugin_actions_are_not_listed`。
- `scripts/verify.ps1`：6 条官方集合检查（三包打包 / 解压后逐个 plugin-check / 缺图标报错 /
  三个示例 plugin-run）。

## 坑

- **宿主拒绝同名导入**（`已存在同名插件 …，请先在设置里删除后再导入`），所以「覆盖升级」不是
  "直接再导入一次"。目录页一开始写错了，改成：先删旧目录再导入新包；数据目录
  `~/.efto/plugin-data/<id>.json` 不随删目录消失；内容变了权限要重新确认。
  数据路径也踩了一次：先写成 `plugins-data/`，实际是 `plugin-data/`。
- `markdown` 的 `ui.js` 用了 `host.copyText`，但清单里 `permissions` 是 `[]` → 之前扫描因为
  把 `>200KB` 的文件跳过了没发现；补上 `clipboard`。
- 打包脚本原本没有 `-PluginsRoot`，夹具目录没法测"缺图标"这条 —— 加了一个可选参数。
- 缺图标测试要在 PowerShell 里再起一个 `pwsh` 子进程并判退出码（`throw` 在脚本里会以 1 退出）。

## 验证

- `scripts/verify.ps1`：新增 6 条检查全过；整体 `ALL CHECKS PASSED`。
- 实跑：`package-plugins.ps1 -Only timestamp-ts,text-beautify,markdown` → 3 个 zip；
  夹具缺 `logo.png` → `plugin timestamp-ts: logo file not found: logo.png`、退出码 1。
- `cargo test --workspace`：app 198 / core 383 / jsrt 60，0 failed。

## 未验证

- 真实 GUI 里「设置 → 插件 → 导入 zip」的界面流程（以解压 + `plugin-check` 等价验证）。
- macOS 未复跑。
