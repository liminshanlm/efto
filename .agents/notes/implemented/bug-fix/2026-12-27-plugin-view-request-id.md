# 共享视图确认和取消参数修复

- **Date**: 2026-12-27
- **Status**: done
- **相关**: docs/specs/2026-12-26-plugin-standard-ui.md、frontend/plugin-view.js、scripts/check-plugin-view.js

渲染消息的 request_id 不能直接作为 Tauri 默认命令参数，提交与取消均需 requestId。忙碌标记按请求保存，失败保留重试入口，迟到回调不清除新请求。真实前端脚本与模拟 IPC 回归通过，发布版嵌入脚本逐字节核对通过。真实在线翻译未调用。
