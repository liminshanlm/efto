# 轻量串行工作流

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P1
- **相关**: [路线图分派索引](../todo.md) 第 11 项，前置编号 10、12，[架构](../architecture.md)

## 背景与问题

已有文件工作流，仍需将可复用动作按顺序组合。

## 目标与非目标

通过官方插件编排，首版不做分支、循环、定时或任意脚本。

## 行为约定

1. 用户保存名称、触发词和 1–10 个步骤，每步选择已注册动作，输入使用常量或上一步输出。保存时校验类型、冲突和递归。
2. 运行前列出目标及权限，逐步复核并串行执行。只允许声明可编排的动作，外部执行复用统一入口。

## 边界与失败态

失败或取消停止后续步骤，展示失败步骤和已完成项，不重试或回滚已产生的副作用。

## 涉及文件

- `crates/core/src/workflow.rs`（**新建**：`Transform`（固定可编排目录）、`Step`、`StepInput`、
  `Workflow`、`WorkflowError`（12 类）、`validate`、`run`、`catalog`、`is_composable_action`，7 个单测）
- `crates/core/src/lib.rs`（导出 `workflow`）、`crates/core/src/plugins/grants.rs`（`workflow.*` → `context` 权限）
- `crates/app/src/workflow.rs`（**新建**：`WorkflowStore`（`~/.efto/workflows.json`）、`parse_workflow`、
  `save_workflow`、`replace_workflow`、`remove_workflow`、`run_workflow`（逐步复核权限）、
  `cancel_run`、`state`，4 个单测（含备份/还原真实文件 + 串行锁））
- `crates/app/src/state.rs`（`workflows` + `workflow_cancel` 字段）
- `crates/app/src/host.rs`（`workflow.{state,save,replace,remove,run,cancel}` 同步能力）
- `crates/app/src/commands.rs`（`workflow_state` / `workflow_save` / `workflow_replace` /
  `workflow_remove` / `workflow_run` / `workflow_cancel`）、`crates/app/src/lib.rs`（模块 + 命令注册）
- `crates/app/src/cli.rs`（CliHost 实现同一套 workflow 能力，读盘上的同一份 `workflows.json`）
- `crates/jsrt/src/prelude.rs`（`efto.workflow.{state,save,replace,remove,run,cancel}`）
- `plugins/workflows/`（**新建**：`efto-plugin.json`（`permissions: ["context"]`、`main: main.ts`、
  `cmds: 工作流 / wf`）、`main.ts`、`logo.png`）
- `plugin-sdk/efto.d.ts`（`EftoWorkflow*` 类型 + `efto.workflow`）
- `docs/architecture.md`、`docs/plugin-development.md`、`docs/help.{zh-CN,en-US}.md`、`docs/macos-parity-todo.md`、`docs/todo.md`、`docs/verification.md`

未改动（原计划列出但不需要）：`plugins/workflows/` 的额外 UI 页面（首版只做后端 + 列表式输出）。

## 验收标准

1. 两步文本处理得到预期输出，重启后配置仍可用。
2. 拒绝类型不匹配、自引用和第 11 步，不写入无效配置。
3. 第二步失败、撤权或取消后第三步执行计数为零。

## 验证

1. 两步文本处理得到预期输出，重启后配置仍可用：
   - `crates/core/src/workflow.rs` 单测 `two_step_text_processing_produces_expected_output`
     （去空白 + 转大写 → `HELLO WORLD`；常量 + 上一步 → 字数 `4`）。
   - `three_step_happy_path_records_each_step`（三步各步输出与最终输出）。
   - 重启后仍可用：`crates/app/src/workflow.rs` 单测 `two_step_workflow_runs_and_survives_a_reload`
     （保存 → 读盘 `WorkflowStore::load()` 仍找得到）。
   - 端到端实跑：写一份 `~/.efto/workflows.json`（两步：trim 常量 → upper 上一步），
     授权 `workflows` 的 `context` 后 `efto-cli plugin-run workflows wf zw --json` →
     输出 `整理文本：HELLO`（`lines` 里 `title` 与 `copy` 都是 `HELLO`）。未授权时则报
     「权限 context 尚未授权」——证明权限边界生效。
2. 拒绝类型不匹配、自引用和第 11 步，不写入无效配置：
   - `rejects_type_mismatch_self_reference_and_eleventh_step`（11 步 → `StepCount(11)`、0 步 → `StepCount(0)`、
     自引用 → `SelfReference`/`UnknownAction`、第一步用 previous → `PreviousOnFirstStep`、
     空常量 → `EmptyConstant(0)`、非目录动作（`file.open`）→ `UnknownAction`）。
   - `rejects_bad_names_triggers_and_conflicts`（空名/空触发词/超长名/同名冲突/保留词）。
   - **不写入**：`crates/app/src/workflow.rs` 单测 `invalid_definitions_are_refused_without_writing`
     （三次失败保存后 `workflows.len()` 与之前一致）。
3. 第二步失败、撤权或取消后第三步执行计数为零：
   - `failure_revocation_or_cancel_stops_before_the_third_step`：
     ① 第二步是 `wf.json.pretty` 遇非法 JSON → `steps.len()==2`、`failed_at==Some(1)`、
     无 `index==2` 的步骤（第三步执行计数 0）；
     ② 第二步权限被拒 → `seen` 计数为 2（第三步连权限复查都没进）；
     ③ 第一步后取消 → `cancelled=true`、`steps.len()==1`、执行计数 1。
   - 宿主侧同口径：`unauthorized_run_stops_at_the_first_checked_step`（未授权时只记住失败的第一步、
     没有 `index==2`）、`cancel_flag_stops_further_steps`。
4. 回归与端到端（PowerShell 脚本实跑）：
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-core workflow"`：7 passed；
     `test -p efto-app --lib workflow`：4 passed。
   - `efto-cli plugin-check plugins/workflows --json` → `ok:true`（新插件通过清单 + 转译校验）。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：app 197 / core 383 / jsrt 60，0 failed。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1`：`ALL CHECKS PASSED`。
   - 未验证：真实 GUI 下的工作流编辑界面（首版 plugin 只有后端 + 列表式输出，没有专门 UI 页面）；
     未在 macOS 复跑。

经 PowerShell 脚本跑适用测试和 scripts/verify.ps1，未验完不得标为 done。

## 开放问题

先按关键词显式触发，专用热键复用既有机制。审批时可指定其他方案。
