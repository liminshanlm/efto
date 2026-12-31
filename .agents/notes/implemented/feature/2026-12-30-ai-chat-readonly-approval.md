# AI 对话只读查询免确认
- **Date**: 2026-12-30
- **Status**: done
- **相关**: docs/specs/2026-12-30-ai-chat-readonly-approval.md

模型自报只读无法约束命令。宿主绑定本轮输入与附件，core 仅执行预设查询或直接读取，未匹配仍走审批。插件原文来自获授权主脚本。核心 2 项、宿主 3 项、插件 30 项、Release 与 plugin-check 通过。未测真实 GUI 和模型。
