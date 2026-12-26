# 插件脚手架与开发模式

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P1
- **相关**: [路线图分派索引](../todo.md) 第 13 项，前置编号 5，[架构](../architecture.md)

## 背景与问题

已有 CLI 和打包脚本，创建、调试及重复验证仍分散。

## 目标与非目标

提供无 Node 依赖的最短 TS 开发路径，不扩展类型剥离语法。

## 行为约定

1. 新增 efto-cli plugin-init、plugin-check、plugin-dev，均接收一个目录参数。初始化生成清单、透明圆角 logo.png、TS 示例和 SDK 类型引用，拒绝覆盖非空目录。
2. 校验复用清单和转译规则。开发模式仅监听指定目录，合并变更后校验通过才替换实例，输出文件、阶段、可定位行号和耗时。

## 边界与失败态

失败保留最后可用版本，区分源文件与生成位置。退出停止监听，开发模式不得绕过权限。

## 涉及文件

- `crates/core/src/plugins/scaffold.rs`（**新建**：`plugin_name_from_dir` / `scaffold_files` /
  `ensure_empty_target` / `write_scaffold`，4 个单测）
- `crates/core/src/plugins/mod.rs`（导出 `scaffold`）
- `crates/app/src/cli.rs`（`plugin-init` / `plugin-check` / `plugin-dev` 三个子命令 +
  `logo_png_bytes` / `dir_fingerprint` / `USAGE` / `capabilities` / 3 个单测）
- `scripts/verify.ps1`（新增 plugin-init / plugin-check / plugin-dev 检查块）
- `docs/architecture.md`、`docs/plugin-development.md`、`docs/help.{zh-CN,en-US}.md`、`docs/macos-parity-todo.md`、`docs/todo.md`、`docs/verification.md`

未改动（原计划里列出但不需要）：`crates/jsrt/src/ts.rs`（直接复用现有 `transpile_ts`）、
`crates/core/src/plugins/manifest.rs`（直接复用 `load_descriptor`）、`scripts/package-plugins.ps1`。

## 验收标准

1. 无 Node 环境初始化后校验并运行成功，非空目录内容不变。
2. 保存两次最终仅有一个活动实例，退出后无监听残留。
3. 含 enum 的 TS 校验非零退出且定位文件，修复后自动恢复。

## 验证

1. 无 Node 环境初始化后校验并运行成功，非空目录内容不变：
   - 实跑 `efto-cli plugin-init .agent-tmp/demo-plugin --json` → `ok:true`，生成 `efto-plugin.json` / `main.ts` / `README.md` / `efto.d.ts` / `logo.png`；`plugin-check` → `ok:true`；`plugin-run demo-plugin demo-plugin hello --json` → `ok:true`，`lines` 含 `demo plugin：你好，hello`（全程不调用 Node）。
   - 生成的 `logo.png` 用 `System.Drawing.Image.FromFile` 解码：`64x64`、`Format32bppArgb`、左上角 `A=0`、中心 `A=255`（透明底圆角）。
   - 非空目录：再次 `plugin-init` → 退出码 1、`code:target_not_empty`、原 `keep.txt` 内容仍为 `original`。
   - 单测：`crates/core/src/plugins/scaffold.rs` 的 `ensure_empty_target_refuses_non_empty_dir`、`write_scaffold_creates_files_and_json_escaping_works`、`scaffold_files_are_type_strip_only_and_self_consistent`、`plugin_name_from_dir_is_safe_and_keeps_letters`；`cli.rs` 的 `logo_png_is_a_well_formed_image`、`scaffold_subcommands_parse_their_arguments`。
2. 保存两次最终仅有一个活动实例，退出后无监听残留：
   - 实跑：启动 `plugin-dev ... --wait-ms 2600 --json`，中途改 `main.ts` 两次 → `reloaded=3 failed=0`，每个 report 的 `instances=1`；进程退出后 `Get-Process efto-cli` 计数 0（`LEFT_PROC=0`）。
   - 失败保留最后可用版本：其中一次写入含 `enum` → `reloaded=1 failed=1`，失败 report `stage=transpile`、`problems` 指名 `main.ts`，退出后同样无残留进程。
   - 单测 `dev_fingerprint_changes_only_when_a_file_changes`（指纹在内容/长度/新增文件变化时不同，隐藏文件与 node_modules 不触发）。
3. 含 enum 的 TS 校验非零退出且定位文件，修复后自动恢复：
   - `plugin-check` 对含 `const enum E { A = 1 }` 的插件 → 退出码 1、`ok:false`、`problems[0]` = `main.ts: 不支持的语法（需要预编译）: main.ts 使用了需要预编译的 TypeScript 语法：enum（建议用 const 对象）…`。
   - 还原文件后 `plugin-check` → `ok:true`；`verify.ps1` 的 plugin-init 检查块覆盖了「拒绝 enum → 修复后通过 → dev 重载」全链路。
   - TS 语法错误定位：含 `const a: number = ;` → 报错带 `at …main.ts:1:19` 与源码片段。
4. 回归与端到端（PowerShell 脚本实跑）：
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-core scaffold"`：4 passed；`test -p efto-app --lib cli`：16 passed。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：app 177 / core 343 / jsrt 60，0 failed。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1`：`ALL CHECKS PASSED`（含新增的 6 条 plugin-init/check/dev 检查）。
   - 未验证：真实 GUI 下的插件开发体验（终端日志为本轮唯一通道，图形调试面板按 spec 开放问题后置）；macOS 未复跑。

经 PowerShell 脚本跑适用测试和 scripts/verify.ps1，未验完不得标为 done。

## 开放问题

先用终端日志，图形调试面板后置。审批时可指定其他方案。
