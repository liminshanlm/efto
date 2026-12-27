# 官方插件联调 · 截图识别后翻译

- **Date**: 2026-12-27
- **Status**: approved
- **优先级**: P0
- **相关**: [分派索引](../todo.md) D、[既有规格](2026-12-19-screenshot-to-ocr.md)、[下一步菜单](2026-12-27-pipeline-next-menu.md)

## 背景与问题

截图已能交给 OCR，需要一条真实跨插件路径验证下一步菜单。前置为本批下一步菜单契约。

## 目标与非目标

截图后使用已确认的 OCR 文本继续翻译并复制。保持独立 OCR、普通翻译及划词翻译可用。

## 行为约定

1. OCR 成功后在结果区提供下一步入口，用户主动打开才提交当前可见的识别文本。只提供文本，不附截图或文件路径。
2. 翻译插件声明文本接收能力并按宿主契约领取一次。展示待译文本、目标语言和服务。在线服务需在发送前告知目标并让用户确认。
3. 成功后展示可复制译文，返回时保留原识别结果。复用既有翻译服务配置，不新增常驻进程。

## 边界与失败态

空白、过长、取消、超时和撤权时不发送。服务未配置给出设置入口，服务失败保留文本供重试，不静默换服务。

## 涉及文件

- `plugins/ocr/main.js`
- `plugins/ocr/index.html`
- `plugins/ocr/efto-plugin.json`
- `plugins/translate/main.js`
- `plugins/translate/efto-plugin.json`
- `plugins/ocr/tests/next-step-test.js`（新增）
- `plugins/translate/tests/run-all.js`、`plugins/translate/tests/handoff-test.js`（新增）
- 文档与记录：`docs/official-plugins.md`、`docs/plugin-development.md`、`docs/help.zh-CN.md`、
  `docs/help.en-US.md`、`docs/macos-parity-todo.md`、`docs/verification.md`、
  `.agents/notes/implemented/feature/2026-12-27-ocr-translate-handoff.md`（新增）

## 验收标准

1. 使用固定英文截图经 OCR、下一步、翻译得到可复制结果，模拟服务断言只收到确认的正文一次。
2. 取消确认、停用接收方、空识别均零网络调用，重复点击不重复发送。
3. 断网后仍能复制识别原文，原划词翻译、独立 OCR 和普通翻译回归通过。

## 验证

1. 自动化（离线假 `efto`，node v26.13.0，本次实跑）：
   - `node plugins/ocr/tests/run-all.js` → 5/5 文件通过（含新增 `next-step-test.js`：识别完成后结果非空，
     用户点击「下一步」→ `pipeline.offer` 收到 `{type:'text', text:'hello world', label:'OCR 结果'}` 恰好一次、
     不含截图路径；提交不清空 OCR 结果）。
   - `node plugins/translate/tests/run-all.js` → 1/1 文件通过（`handoff-test.js`：`onPluginEnter({code:'pipeline:take',
     payload:'3'})` → `pipeline.take(3)` 恰好一次；确认前 `efto.ai.chat` 零调用；在共享列表选择「确认翻译」后模型只收到
     确认正文一次并展示可复制译文 `你好，世界`；重复确认不再发送）。
   - **待真实 GUI 手测**：固定英文截图 → OCR → 点「下一步」→ 主窗口「下一步」菜单选翻译 → 确认 → 复制；
     模拟服务断言只收到确认正文一次的完整链路证据需在真实窗口中记录。
2. 自动化（本次实跑）：取消（Esc）零网络调用且原文可复制；`take` 被拒绝（过期/停用）显示原因且零网络；
   空识别结果不 `offer`、空文本不进入确认；重复点击下一步 1.5 秒去重、重复确认不重复发送；`offer` 抛权限拒绝
   显示原因且不吞错（日志含「下一步提交失败」）。**待真实 GUI 手测/宿主联调**：停用接收方插件后菜单与 `take`
   的行为属任务 B 宿主侧，本任务仅在插件侧覆盖 `take` reject（停用/过期原因）零网络。
3. 自动化（本次实跑）：断网（`ai.chat` reject）后仍保留识别原文可复制、不静默换服务；原普通翻译
   `翻译 hello`（词典卡片路径）与空输入提示回归通过；OCR 原有 `engine-test/models-test/offline-test/table-test`
   与新增用例同跑 5/5 通过；`node --check plugins/ocr/main.js`、`node --check plugins/translate/main.js`、
   `plugins/ocr/index.html` 内联脚本语法通过。**未验证**：真实窗口划词翻译（`universal.rs` 预填「翻译 <文本>」）
   与独立 OCR（截图 OCR 按钮）需 GUI 手测；`scripts/verify.ps1` 未跑（由主任务统一接入）。

通过 PowerShell 脚本运行适用测试及 scripts/verify.ps1，交互项另附真实窗口手测记录，证据齐全后再标 done。

## 开放问题

建议先用翻译验证链路，AI 分析和便签作为后续接收方。可在审批时指定其他方案。
