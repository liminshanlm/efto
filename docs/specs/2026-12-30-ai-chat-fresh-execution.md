# AI 对话本轮执行校验

- **Date**: 2026-12-30
- **Status**: done
- **优先级**: P1
- **相关**: 2026-12-26-ai-chat-agent.md，用户确认的三层方案

## 背景与问题
重复请求可能直接得到上次的回答。
## 目标与非目标
保留历史供理解，明确执行请求需本轮终端记录。普通聊天和宿主接口不变，不判断任意命令的语义正确性。
## 行为约定
1. 标明本轮 ID、时间、命令次数，历史与摘要不作本轮证据。
2. 明确的重跑、执行和本机实时查询若直接回答，提醒一次，再次直接回答报未执行。
3. 历史追问、解释、编写脚本和禁止执行允许直接回答。
## 边界与失败态
保留逐条确认与命令上限。拒绝、停止不重放，非零退出明确呈现，禁止用历史成功覆盖失败。
## 涉及文件
plugins/ai-chat/{agent.js,tests/agent.test.js}、docs/{plugin-development,verification,macos-parity-todo}.md
## 验收标准
1. 重复请求可纠正后执行，历史和本轮计数隔离。
2. 两次直接回答报错，不额外执行命令。
3. 非执行请求可直接回答，失败可见，拒绝、停止与上限不退化。
## 验证
node --test --test-isolation=none plugins/ai-chat/tests/agent.test.js 共 30 项通过（模拟模型与终端）。
1. fresh execution separates prior answers 验证五种说法、提醒、一次调用和计数。
2. fresh execution blocks two unsupported answers 验证纯文本和 JSON 均拦截。
3. history, instructions and no-execution、nonzero exit、refusal、stop 测试通过。
## 开放问题
无。采用保守文本判定，模糊意图由提示词约束。
