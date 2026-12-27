# Agent 终端等待与进程存活分离

- **Date**: 2026-12-27
- **Status**: done
- **相关**: [规格与验收](../../../../docs/specs/2026-12-27-ai-chat-long-running-terminal.md)

## Problem
原 60 秒硬截止可能留下半完成的操作。单纯延长执行期限仍会撞上独立的能力等待上限。

## Decision
审批后宿主持有进程，V8 定时按任务和命令编号取结果。两路管道达到缓存上限后继续排空，避免写入方阻塞。续时窗口等待时执行线程仍能报告自然结束。

## Alternatives considered
仅增大超时无法提供进度和及时回收，模型轮询会重复消耗请求。

## Consequences
仍为窗口内单任务。Windows 依赖 Job Object，加入失败报错并终止。停止只影响后续操作。

## Testing
Windows 定向 Rust 7 项和 Node 26 项通过。详见规格。真实 GUI 和 macOS 待验。

