# AI 对话会话删除确认

- **Date**: 2026-12-26
- **Status**: done
- **相关**: plugins/ai-chat/ui.js、plugins/ai-chat/tests/agent.test.js

删除和清空均依赖宿主原生 confirm，未弹窗时直接返回。改用页面 dialog，仅明确选择删除时消费回调，每次重置返回值。Node 13 项通过，包括同名会话按 ID 删除、取消、再次打开后 Esc。未在真实会话上做删除测试。
