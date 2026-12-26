# 快速输入与执行一致性

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P0
- **相关**: [路线图分派索引](../todo.md) 第 1 项，前置编号 无，[架构](../architecture.md)

## 背景与问题

主搜索防抖 40ms，文件检索另有序号保护。回车直接读取 hits，存在旧项误执行风险。

## 目标与非目标

让每次执行对应当前输入，保留现有排序和文件异步追加。

## 行为约定

1. 输入变化立即递增查询代次，成功、失败、忙碌状态和文件追加只接受当前代次。清空、隐藏和切换面板也使旧请求失效。
2. Enter 跳过剩余防抖，复用同代在途请求，最多挂起一次执行。输入再变则取消。仅最新主查询成功且无结果时沿用路径兜底。

## 边界与失败态

输入法组合期间不执行。鼠标、数字快捷键拒绝旧行，文件追加保持选中 ID。

## 涉及文件

- `frontend/app.js`
- `scripts/check-frontend.js`
- `frontend/query-consistency.js`（新增：查询代次闸门纯逻辑，UMD 便于 Node 断言）
- `frontend/index.html`（在 `app.js` 之前引入 `query-consistency.js`）
- `crates/app/src/windows.rs`（`hide_main` 隐藏前推 `main:hide`；`hide_main_notifies_page_before_hiding` 守卫测试）
- `scripts/check-query-consistency.js`（新增：纯逻辑 8 项 + 真实 `app.js` 集成 8 项）
- `scripts/verify.ps1` / `scripts/verify.sh`（接入新守卫）
- `docs/architecture.md`、`docs/help.zh-CN.md`、`docs/help.en-US.md`、`docs/macos-parity-todo.md`
- `.agents/notes/implemented/feature/2026-12-26-search-consistency.md`

`scripts/check-frontend.js` 无需改动：本次没有新增 `.hidden` 控制的元素，也没有新增
`HitPayload::CopyText` 行。

## 验收标准

1. 模拟 A→B→A 逆序返回及旧错误，只有末次 A 更新列表和状态。
2. 40ms 内输入后连按回车只打开新目标一次，查询失败不打开路径。
3. 组合确认、挂起后 Esc 均不启动，文件追加不改变当前选择。

## 验证

1. A→B→A 逆序返回及旧错误只认末次 A：
   - `node scripts/check-query-consistency.js` 用例「A→B→A 逆序返回：只有末次 A 被接受，旧成功与旧错误被忽略」「验收 1：A→B→A 逆序返回及旧错误，只有末次 A 更新列表和状态」通过。
   - 无头 Edge 跑真实 `frontend/index.html` 同构页（`.agent-tmp/edge-smoke.html`，临时桩，不进仓库）：
     `S1 titles=new-A -> after stale=new-A`、`S1 status=1 条结果 -> after stale=1 条结果`、`S1 searchQueries=A,B,A`。
2. 40ms 内输入后连按回车只打开新目标一次、查询失败不打开路径：
   - `check-query-consistency.js` 用例「验收 2：40ms 内输入后连按回车只打开新目标一次；查询失败不打开路径」通过；「同代同文本在途请求复用」覆盖复用。
   - 无头 Edge：`S2 freshRequests=1`、`S2 invokeCount=1`、`S2 invokedId=app:target-fresh`、`S2 searchDelta=1`、`S2 afterFailInvokeDelta=0`、`S2 afterFailStatus=搜索失败`。
3. 组合确认、挂起后 Esc 均不启动，文件追加不改变当前选择：
   - `check-query-consistency.js` 用例「输入法组合中的 Enter 被拦截」「验收 3a：输入法组合确认的 Enter 不启动」「验收 3b：挂起后按 Esc 不启动」「验收 3c：文件追加保持当前选中 ID，不改变选择」「验收 3d：插件输出接管后旧行拒绝执行，新行可执行」「边界：输入变化后，鼠标点击 / Alt+数字 拒绝旧行」通过。
   - 无头 Edge：`S3 composingEnterDelta=0`、`S3 afterCompositionEnterDelta=1`、`S3 pendingThenEscDelta=0`、`S3 fallbackDelta=1`、`S3 fallbackSource=path`、`S4 rowCount=4`、`S4 activeTitle=app3`。
4. 回归与端到端（PowerShell 脚本实跑）：
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：app 155 passed / 1 ignored、core 287 passed、jsrt 49 passed，0 failed。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-app"`（含新增 `hide_main_notifies_page_before_hiding`）：156 passed / 1 ignored / 0 failed。
   - `node scripts/check-frontend.js`（2 个 `.hidden` 元素，2 类单击即复制的行）、`node scripts/check-i18n.js`（643 keys，2 languages）、`node scripts/check-shot-geom.js`（8 组）、`node --check frontend/{app,query-consistency}.js` 通过。
   - `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1`：`ALL CHECKS PASSED`（含新增 `check-query-consistency.js` 守卫）。
   - 未验证：macOS 侧未在真机复跑（同一份纯前端与共享 `main:hide` 事件）；未做真 GUI 手测（IME 组合、40ms 手感）。

## 开放问题

保留 40ms，先消除误执行，再按性能数据调参。审批时可指定其他方案。
