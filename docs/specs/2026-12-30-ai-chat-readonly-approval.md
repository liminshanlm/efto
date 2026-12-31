# AI 对话只读命令免确认

- **Date**: 2026-12-30
- **Status**: done
- **优先级**: P1
- **相关**: 2026-12-27-ai-chat-long-running-terminal.md、2026-12-30-ai-chat-fresh-execution.md

## 背景与问题
反复查询本机状态时逐条确认打断任务，终端输出又会回传模型，需区分读取范围。
## 目标与非目标
仅 AI 对话的已知只读查询跳过首次命令确认。不改变其他插件、会话权限和长任务续期。
## 行为约定
1. core 根据实际命令和参数判定，不信任模型声明。首批支持固定形式的日期、系统版本、磁盘空间、进程名与 PID、网络接口地址查询，使用受控实现。
2. 仍显示执行记录，支持停止，计入本轮次数。普通执行继续显示确认。
3. 同时支持用户本轮明确指定的本地文本文件及目录列表，限制到指定路径，不递归、不跟随链接或访问网络路径。
## 边界与失败态
未知参数、写入、重定向、管道、命令拼接、表达式、脚本、外部联网、凭据与环境变量读取继续确认。判定失败回到原确认流程，拒绝不执行。
## 涉及文件
crates/core/{Cargo.toml,src/exec.rs,src/exec/readonly.rs}、crates/app/src/{host,agent}.rs、crates/jsrt/src/prelude.rs、plugins/ai-chat/{main.js,index.html,agent.js,tests/agent.test.js}、docs/{architecture,plugin-development,verification,macos-parity-todo}.md、plugin-sdk/efto.d.ts
## 验收标准
1. 重复查询磁盘两次均执行，无首次弹窗，保留结果记录。
2. 写入、拼接、伪装只读及越界读取均进入确认，拒绝后无副作用。
3. 停止、续期及次数上限保持有效，文件读取按选定范围测试。
## 验证
1. readonly_queries_are_fixed_and_repeatable 实跑六种写法，磁盘查询两次。命中 select_readonly 跳过 approve 分支，V8 终端循环测试通过。
2. 同一测试拒绝拼接、写入、管道等免确认请求。readonly_local_is_exact_bounded_and_cancellable 验证路径、附件和越界回退。agent_review_is_single_use_and_bound_to_window 检验批准、拒绝和失效。
3. 本地取消、agent_renewal、插件 30 项测试通过，含停止和次数耗尽。Release 和 plugin-check 通过。未手测 GUI 弹窗和真实模型。
## 开放问题
用户已批准系统状态和本轮明确指定的文件及目录。Windows 首版支持独立读取指令加绝对路径或本轮文本附件，其他形式回退确认。读取内容可能发给远端模型。
