# AI 搜索直发

- **Date**: 2026-12-26
- **Status**: done
- **相关**: docs/specs/2026-12-26-ai-chat-search-send.md

搜索与划词原本传同一 code，故仅搜索框对匹配命中加标记。最近记录会存完整 payload，再次执行要去掉标记。main 暂存、页面拉取可避免冷启动丢通知。CLI 命中与模拟验证见规格。
