# AI 对话单终端 Agent

- **Date**: 2026-12-26
- **Status**: done
- **相关**: docs/specs/2026-12-26-ai-chat-agent.md、docs/verification.md

命令字符串无法可靠判断脚本会访问哪些文件。由独立宿主窗口批准不可变命令，每次消费唯一通道，插件只提交请求。普通 exec 不扩权。macOS 下沙箱限制私有剪贴板、回收站、进程和回环测试，沙箱外全仓 515 通过、2 忽略。真实 V8 测试模拟模型和授权宿主，窗口及 Windows 手测仍待完成。
