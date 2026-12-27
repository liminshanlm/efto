# 结果可继续 · 下一步菜单

- **Date**: 2026-12-27
- **Status**: approved
- **优先级**: P0
- **相关**: [分派索引](../todo.md) B、[既有规格](2026-12-26-plugin-pipeline.md)

## 背景与问题

已有 offer、bind、take 机制，主面板缺少用户选择接收方的入口。

## 目标与非目标

在显式提供内容的结果上增加下一步，支持文本、文件和图片。宿主只做选择和投递，不自动运行多个插件。

## 行为约定

1. 通过事件刷新 pipeline_state，将 offer ID 绑定到来源插件、本次执行和对应结果。不可用当前全局最新值替代。无内容时保留原 Tab 和 Enter。
2. Tab 打开动作列表，展示兼容且启用的接收方及来源。上下键选择，Enter 或点击确认，Esc 取消并恢复来源结果。无候选时说明原因。
3. 宿主复核来源、接收方和权限后 pipeline_bind，按既有插件生命周期只唤起目标一次，传引用 ID 供 take。定义并记录接收入口，菜单不能取得原始文件正文。

## 边界与失败态

过期、拒绝、停用、启动失败均释放对应引用并明确提示。取消需按 ID 生效，避免旧面板取消新请求。不得记录正文或路径。

## 涉及文件

- `frontend/app.js`
- `frontend/index.html`
- `crates/app/src/pipeline.rs`
- `crates/app/src/commands.rs`
- `crates/app/src/host.rs`
- `plugin-sdk/efto.d.ts`

交付时补齐实际路径与测试文件，按分派索引同步相关文档。

## 交付路径

- `frontend/app.js`（「下一步」菜单、`pipeline:changed` 监听、Tab 分支）
- `frontend/locales/zh-CN.json`、`frontend/locales/en-US.json`（`main.next.*` 文案与底部按键提示 `main.footer.keys`）
- `crates/app/src/pipeline.rs`（事件、按来源的下一跳查询、绑定复核与唤起、按 ID 取消、释放与测试）
- `crates/app/src/commands.rs`（`pipeline_next`、`pipeline_bind`、`pipeline_cancel(offer_id)`）
- `crates/app/src/host.rs`（注入 AppHandle 发事件）、`crates/app/src/lib.rs`（注册命令）
- `plugin-sdk/efto.d.ts`（接收入口契约注释）
- `scripts/check-pipeline-next.js`（前端回归；新增）
- `docs/plugin-development.md`、`docs/architecture.md`、`docs/help.zh-CN.md`、`docs/help.en-US.md`、
  `docs/macos-parity-todo.md`、`docs/verification.md`、`.agents/notes/implemented/feature/2026-12-27-pipeline-next-menu.md`
- 接收入口契约：`.agent-tmp/pipeline-receive-contract.md`（任务 D 联调用）

## 验收标准

1. 夹具分别提交三类结果，兼容接收方各领取一次，双击及重复领取不重复执行。
2. A 后 B 交错时，旧 A 的取消不影响 B，撤权、过期和启动失败均无残留等待。
3. 真窗口从结果按 Tab 到接收插件成功，Esc 不投递，普通搜索行与文件快捷键无回归。

## 验证

1. 已通过（自动化）：`powershell -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-app --lib pipeline"`
   → 12 passed / 0 failed。`three_kinds_bind_once_and_each_receiver_takes_once` 用夹具插件（producer-a 与
   consumer-text / consumer-file / consumer-image，清单含 `permissions:["context"]` 与 `main`）分别提交 text / file / image：
   只列出对应类型的接收方，首次选定返回 `pipeline:take` + 引用 ID，重复选定返回 `already=true` 不再唤起，
   接收方各 `take` 一次拿到原文 / 路径引用，二次 `take` 与再次绑定均报「不存在」（不重复执行）。
2. 已通过（自动化 + 反例）：`stale_cancel_does_not_affect_newer_offer`（A 后 B 交错，旧 A 的 `cancel_by_id` 无操作、B 正常领取；
   被替换引用上挂起的 take 立刻拿到「不存在」且无残留）、`revoke_expire_and_startup_failure_release_without_residue`
   （撤权、等待中撤权、过期、启动失败都释放引用且 `pipeline_take` 为空）、`bound_other_receiver_fails_pending_take`
   （挂起等待的接收方被换掉后立即失败，不残留等待）、`ineligible_receivers_are_rejected_and_release_the_offer`
   （无后端 / 未声明 accepts / 来源自身被拒绝并释放）、`next_menu_requires_matching_source_offer_and_never_leaks_content`
   （无内容 / 别的来源不弹菜单；状态与 `pipeline:changed` 载荷不含正文与路径：断言序列化文本不含提交的文本与路径）。
3. 部分验证：`node scripts/check-pipeline-next.js`（8 项，含自动展开及同来源过期行拒绝，真实 `frontend/app.js` + 最小 DOM/IPC 桩）覆盖插件输出行 Tab 开菜单、
   ↑↓ 选择、Enter / 点击确认、Esc 按 ID 取消并恢复来源结果、无内容不拦截 Tab、无候选说明原因、`pipeline:changed` 按 offer_id 关闭，
   以及普通搜索行（app / window）与文件行的 Tab 菜单无回归；`node scripts/check-i18n.js`（735 keys）、
   `node scripts/check-frontend.js`、`node scripts/check-query-consistency.js`（16 项）通过，
   `scripts/verify.ps1` 已登记新守卫脚本（未整跑）。
   **真窗口手测未做**（需重启 efto 并打开真实插件，Windows 桌面交互不在本次自动化范围）：从结果按 Tab 到接收插件成功、
   Esc 不投递的目视手测仍待补。

## 开放问题

建议先冻结接收入口与事件格式，再由官方插件接入。可在审批时指定其他方案。
