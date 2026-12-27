# AI 对话 Agent 长时终端任务

- **Date**: 2026-12-27
- **Status**: done
- **优先级**: P0
- **相关**: [Agent](2026-12-26-ai-chat-agent.md)、[能力等待](2026-12-27-ai-chat-default-agent-and-cap-watchdog.md)

## 背景与问题
单条命令运行满 60 秒就被终止，清理等任务可能只完成一部分。用户无法判断进度，重新执行可能重复修改文件。

## 目标与非目标
支持当前窗口单个 Agent 任务持续执行、查看输出、停止和自动接续。暂不做并发对话、关窗保活、托盘任务中心或历史恢复。

## 行为约定
1. 保留逐条审批和 120 秒审批期限。从获批启动起计时，前 5 秒可直接返回结果，之后显示运行耗时、可展开的增量输出和停止按钮。无输出时只显示状态与耗时。
2. 宿主管理进程，短时等待到期返回运行中，释放能力线程。满 60 秒继续后台执行，窗口可最小化，当前轮保持占用。等待期间不请求模型。
3. 每运行满 30 分钟提示继续或停止。等待选择时进程仍运行，120 秒未响应则终止并说明原因。继续仅延长当前命令，不授权后续命令。
4. 退出后仅向原任务交付一次退出码和限长输出，Agent 自动接续。保留原有模型单轮期限、权限检查和普通 exec 限制。

## 边界与失败态
停止、关闭对话窗口、任务失效或宿主退出时清理进程树，丢弃迟到结果。停止不回滚已发生的操作。拒绝、启动失败、通信失败均明确提示且不自动重跑。输出按纯文本展示，区分标准输出和错误流，截断有提示。

## 涉及文件
crates/core/src/exec.rs、crates/app/src/{agent,host,lib}.rs、crates/core/Cargo.toml、frontend/agent-review.html、crates/jsrt/src/prelude.rs、plugin-sdk/efto.d.ts、plugins/ai-chat/{main.js,agent.js,ui.js,style.css,tests/}、docs/{architecture,plugin-development,verification,help.zh-CN,help.en-US,macos-parity-todo}.md。

## 验收标准
1. 短命令正常返回，拒绝不执行，下一条仍需审批。
2. 执行超过 60 秒的命令可见中途输出，最终成功且只执行一次，等待时没有模型请求，完成后只接续一次。
3. 静默、超量输出、非零退出分别验证计时、截断和错误回传。
4. 手动停止及关窗后子进程不再写入标记，旧结果不影响新任务。
5. 缩短测试阈值覆盖继续、停止、未响应及提醒期间自然退出。

## 验证
2026-12-27 Windows，命令及未测范围见[验证文档](../verification.md)。
1. agent_review_is_single_use_and_bound_to_window 覆盖拒绝、跨窗、重放和旧编号。ai_chat_v8_terminal_loop 通过模拟模型及真实 PowerShell 完成三次调用。
2. agent_long_output 第 6 秒读到 start，62 秒后 exit 0 且 end 仅一次。插件 long command 测试验证等待时没有额外模型请求，终态只接续一次。
3. long command 测试覆盖无输出计时及错误流，agent_large_output_and_exit 实测 110 万字节、截断和退出码 3。
4. agent_stop_tree 在子进程创建 ready 后取消，超过预定写入时间仍无 late。宿主单测验证关窗共用的 stop(None) 信号和结果单次领取，插件 stop 测试验证忽略迟到回复。未操作真实窗口。
5. agent_renewal 使用 10 ms 周期和模拟拒绝、超时信号，覆盖继续、停止及提醒中自然完成。插件 renewal 测试验证两个按钮及 120 秒提示。未实际等待 30 分钟。

## 开放问题
用户已批准首版保留单任务，关窗即停，最小化继续。允许同时发送新消息或关窗保活需要额外的会话隔离与停止入口。
