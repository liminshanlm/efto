# 官方插件集合与兼容验收

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P1
- **相关**: [路线图分派索引](../todo.md) 第 15 项，前置编号 12、14、10，[架构](../architecture.md)

## 背景与问题

仓库已有多个示例和工具插件，需要可重复验证的官方集合。

## 目标与非目标

从已有插件筛选首批样例，不重复开发同类工具，不默认启动服务。

## 行为约定

1. 首批建议 timestamp-ts、text-beautify、markdown。逐一标明用途、入口、离线能力、依赖、支持平台和最小权限，提供统一目录页。
2. 保留现有 ID、关键词和数据，至少一个插件演示标准 UI，一个声明可传递结果。按插件独立打包，校验清单、图标和入口。

## 边界与失败态

缺依赖明确列出补救方法，缺图标或入口阻止该包发布。停用后不得注册动作。

## 涉及文件

- `docs/official-plugins.md`（**新建**：首批三件套目录页 —— 用途 / 入口 / 离线能力 / 依赖 / 支持平台 / 最小权限 / 打包与导入 / 检查清单 / 停用与升级）
- `scripts/package-plugins.ps1`（**发布闸门**：缺图标或没有可运行入口就 throw 并指出插件 id；新增 `-PluginsRoot` 参数供夹具测试）
- `plugins/markdown/efto-plugin.json`（补 `permissions: ["clipboard"]` —— 它的 UI 用了 `host.copyText`）
- `docs/plugin-development.md`（首批三件套小节 + 指向目录页）
- `docs/help.{zh-CN,en-US}.md`、`docs/architecture.md`、`docs/macos-parity-todo.md`、`docs/todo.md`、`docs/verification.md`
- `scripts/verify.ps1`（新增 6 条官方集合检查：三包各自打包、解压后逐个 plugin-check、缺图标报错并指出 id、三个插件的示例 plugin-run）
- `crates/app/src/actions.rs`（`disabled_plugin_actions_are_not_listed` 测试）

未改动：`plugins/timestamp-ts/`、`plugins/text-beautify/`（保留原 ID / 关键词 / 数据）。

## 验收标准

1. 干净目录分别导入三包并完成各一条文档示例，离线限制与说明一致。
2. 覆盖升级后原关键词和数据可用，停用后搜索及动作入口消失。
3. 移除夹具图标后打包失败并指出插件 ID，其他包可独立构建。

## 验证

1. 干净目录分别导入三包并完成各一条文档示例，离线限制与说明一致：
   - `scripts/verify.ps1` 的 `official plugin set` 块：`package-plugins.ps1 -Only timestamp-ts,text-beautify,markdown`
     产出三个 zip → 逐包解压到 `target/verify-tmp/clean-import/` → 逐个 `efto-cli plugin-check <dir> --json`
     通过（清单 + 转译 + 图标）。
   - 三条示例 `plugin-run` 实跑全部 `ok:true`：`timestamp-ts ts 2026-11-17T14:30:00+08:00`、
     `text-beautify format '{"a":1}'`、`markdown md hello`。
   - 离线与说明一致：三个插件都不声明 `network` 权限、不依赖 Node/Python（目录页写明）。
2. 覆盖升级后原关键词和数据可用，停用后搜索及动作入口消失：
   - 关键词：`disabled_plugins_are_listed_but_not_searchable`（停用后仍列出但不进搜索）；
     三插件的 `cmds`（`ts`/`时间戳`、`format`/`美化`/`格式化`/`beautify`/`文本美化`、`md`/`markdown`）
     未被改动。
   - 动作入口：`crates/app/src/actions.rs` 新测试 `disabled_plugin_actions_are_not_listed`
     （启用时插件声明的动作出现在动作表，停用后消失，内置动作仍在）。
   - 数据：插件数据在 `~/.efto/plugins-data/<id>/`，覆盖导入同 id 不删除数据。
3. 移除夹具图标后打包失败并指出插件 ID，其他包可独立构建：
   - `verify.ps1` 该块：把 `timestamp-ts` 拷到临时夹具目录并删掉 `logo.png` →
     `package-plugins.ps1 -PluginsRoot <夹具>` 退出码 1、输出 `plugin timestamp-ts: logo file not found: logo.png`。
   - 其他包独立构建：夹具目录里只放 markdown → `-Only markdown` 打包成功并产出 zip。
4. 回归与端到端（PowerShell 脚本实跑）：
   - `test --workspace`：app 198 / core 383 / jsrt 60，0 failed。
   - `scripts/verify.ps1`：`ALL CHECKS PASSED`（含 6 条官方集合检查）。
   - 未验证：真实 GUI 里「设置 → 插件 → 导入 zip」的界面流程（以解压 + `plugin-check` 等价验证）；
     未在 macOS 复跑。

## 开放问题

首批限定三个，避免一次迁移所有插件。审批时可指定其他方案。
