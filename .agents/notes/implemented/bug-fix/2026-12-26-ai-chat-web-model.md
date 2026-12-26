# AI 对话切换模型后沿用联网参数

- **Date**: 2026-12-26
- **Status**: done
- **相关**: docs/plugin-development.md、plugins/ai-chat/ui.js

保存的联网偏好与模型未关联，MiMo 收到 DeepSeek 专用工具声明后报 400。恢复和切换模型时核对模型及域名，发送时再次校验。node --test plugins/ai-chat/tests/agent.test.js 7 项通过，未调用真实模型。
