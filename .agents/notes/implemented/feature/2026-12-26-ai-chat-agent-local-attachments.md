# Agent 本地附件

- **Date**: 2026-12-26
- **Status**: done
- **相关**: docs/specs/2026-12-26-ai-chat-agent-local-attachments.md、docs/verification.md

普通文档选择即调云 OCR，必须在入口提前分流。固定 clipboard.png 会导致普通聊天历史指向后续 Agent 粘贴，ai-chat 改用独立临时文件。路径只随宿主计划绑定，不插入模型请求或命令字符串。审批覆盖命令及结果发送，完整路径替换不提供数据防泄漏保障。Rust 518 通过，2 忽略，Node 21 通过，真实模型和 Windows 未实测。
