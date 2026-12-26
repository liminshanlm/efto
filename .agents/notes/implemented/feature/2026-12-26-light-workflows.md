# 轻量串行工作流（第 11 项）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-light-workflows.md`、`docs/architecture.md`（轻量串行工作流）、`docs/plugin-development.md`（`efto.workflow`）

## 做了什么

- `crates/core/src/workflow.rs`（新建）：`Transform`（固定可编排目录，全 text→text）、`Step`、
  `StepInput`（常量 | 上一步）、`Workflow`、`WorkflowError`（12 类）、`validate`、`run`
  （逐步「允许吗 → 取消了吗 → 执行」，失败/撤权/取消立即停）、`catalog`。7 个单测。
- `crates/app/src/workflow.rs`（新建）：`WorkflowStore`（`~/.efto/workflows.json`）、
  `parse_workflow`、`save_workflow`/`replace_workflow`/`remove_workflow`/`run_workflow`（逐步复核
  `context` 权限）/`cancel_run`/`state`。4 个单测。
- `crates/app/src/{state,host,commands,lib,cli}.rs`：状态字段、`workflow.*` 能力（GUI + CLI）、6 个命令。
- `crates/core/src/plugins/grants.rs`：`workflow.*` → `context` 权限。
- `crates/jsrt/src/prelude.rs`：`efto.workflow.*`；`plugin-sdk/efto.d.ts`：`EftoWorkflow*`。
- `plugins/workflows/`（新建）：清单（`permissions: ["context"]`、`main.ts`、`cmds: 工作流 / wf`）、
  `main.ts`、`logo.png`（用 `efto-cli plugin-init` 生成同款图标）。

## 坑

- 测试闭包同时借用计数器（`seen` / `calls`）→ 两个闭包都需要 `Fn`，改用 `Cell`。
- 宿主测试会写真实的 `~/.efto/workflows.json`（`data_root()` 不可覆盖）：
  并行跑时互相删改，`two_step_workflow_runs_and_survives_a_reload` 偶发失败 →
  加 `RestoreWorkflowFile`（进入备份、退出还原）+ 静态互斥锁串行化。
- `CliHost` 没有 `Shared` 状态：`workflow.*` 要在 CLI 侧另做一份（直接读写盘上的同一份
  `workflows.json`），否则 `plugin-run workflows` 会报「cli 宿主未实现的能力」。
- 新插件 `workflows` 的 `context` 权限未授权时，`plugin-run` 会直接报权限错误 ——
  实跑要先 `plugin-grant workflows --permissions context`（verify.ps1 会备份/还原用户的 grants 文件）。
- `plugin-init` 产出的 `logo.png` 直接拷给新插件 → 满足 AGENTS.md 约定 11（新建插件必须带图标）。

## 验证

- `cargo test -p efto-core workflow`：7 passed；`cargo test -p efto-app --lib workflow`：4 passed。
- `efto-cli plugin-check plugins/workflows --json` → `ok:true`。
- 端到端：授权后 `plugin-run workflows wf zw` 输出「整理文本：HELLO」；未授权时报权限错误。
- `cargo test --workspace`：app 197 / core 383 / jsrt 60，0 failed；`scripts/verify.ps1`：ALL CHECKS PASSED。

## 未验证

- 真实 GUI 下的工作流编辑界面（首版插件只有后端 + 列表式输出）。
- macOS 未复跑。
