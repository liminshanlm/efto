# AI 对话删除选中项后重复补建

- **Date**: 2026-12-28
- **Status**: done
- **相关**: plugins/ai-chat/ui.js、docs/verification.md

旧测试只确认删除非当前项。删除当前项清空 currentId 后，ensureConversation 会生成新 ID，空会话看起来仍在。先选剩余首项，保留删完后的空白兜底。新增断言在旧代码复现，修复后 26 项通过，未操作真实会话。
