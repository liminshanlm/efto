# AI 对话单终端 Agent

> 2026-12-27 修订：默认模式改为 Agent，手动切回普通聊天只在当前窗口有效；逐命令确认和其余边界不变，见[默认 Agent 与异步等待](2026-12-27-ai-chat-default-agent-and-cap-watchdog.md)。

- **Date**: 2026-12-26
- **Status**: approved
- **优先级**: P2
- **相关**: [FreeHand run_turn](https://github.com/microsoft/FreeHand/blob/main/src/freehand/runtime/agent.py)、[滚动摘要](https://github.com/microsoft/FreeHand/blob/main/src/freehand/runtime/compaction.py)、docs/plugin-development.md

## 背景与问题
ai-chat 单次请求无法根据本机执行结果继续工作。普通 efto.exec 禁止任意 shell，需专门的宿主确认入口。

## 目标与非目标
在 ai-chat 内完成目录浏览、文件检索、读取及脚本任务。模型只有 terminal 一个工具。无独立文件工具、常驻终端、自动安装或永久授权。Linux 约定 bash，桌面移植不在本次范围。

## 行为约定
1. Agent 开关默认关闭，保留普通聊天。首版 Agent 使用文本和当前模型，禁用联网和附件入口，冲突明确提示。
2. 每轮收齐模型 JSON，选择 {"answer":"…"} 或 {"tool":"terminal","command":"…","purpose":"…"}。直接回答无需确认。工具结果以不可信数据回传，模型继续决策，界面展示执行状态与结果。最多执行 12 次，之后只接受回答。
3. Windows 用 pwsh -NoProfile -NonInteractive，macOS/Linux 用无启动配置的 bash。每次独立进程，初始目录为用户主目录。宿主告知平台与可用运行时，优先使用已配置的 Node/Python。复杂处理由模型生成内联脚本，通过同一个终端执行。
4. 任何命令启动前由宿主展示目的、解释器、目录、完整命令及内联源码，说明以用户权限运行且输出将发送给模型。包括列目录、搜索、读写、运行时探测。逐次选择「仅执行这一次」或「拒绝」，默认拒绝。批准仅绑定本次不可变命令，重试及变更重新确认。拒绝、关闭、超时或停止均不启动待批命令。沿用 core/src/exec.rs 唯一执行入口，不放宽 efto.exec。
5. 授权粒度是整条命令及其子进程，不能保证逐文件拦截。提示模型事先列明范围，分开提交不同目的的操作。终端无文件系统或网络沙箱。
6. 模型可在响应中附带 summary 更新滚动摘要，无额外工具。保留系统约束、当前用户请求、近期完整调用与结果对。接近上下文预算时请求模型压缩旧记录，溢出时强制压缩重试一次。摘要保留目标、约束、路径、进度和待办，不携带授权。压缩失败保留原记录，会话间隔离，聊天显示历史不被改写。

## 边界与失败态
解释器缺失明确提示，不降级到其他 shell。输出分流限长并标明截断，非零退出带错误回传。命令限时 60 秒，模型单轮 300 秒。拒绝后结束本次任务。停止使待批请求失效，终止在运行的命令并忽略迟到结果，不承诺撤销已发生的操作。协议错误、压缩失败或达到上限明确提示并恢复输入。

## 涉及文件
plugins/ai-chat/{main.js,agent.js,ui.js,index.html,style.css,tests/agent.test.js}、crates/core/src/exec.rs、crates/app/src/{host,agent,lib}.rs、frontend/agent-review.html、crates/jsrt/src/prelude.rs、plugin-sdk/efto.d.ts、docs/{architecture,plugin-development,verification,macos-parity-todo}.md、.agents/notes/。

## 验收标准
1. 默认聊天行为不变，Agent 可直接回答，无命令时不弹窗。
2. 临时目录中列目录、检索、读取，再用已有运行时内联处理。逐次核对平台、源码、输出和最终回答，模型仅见 terminal。
3. 用标记文件验证未批准、拒绝、关闭、停止、重放均不能执行。批准一次仅执行一次，下一次仍需确认。原 exec 仍拒绝 shell。
4. 模拟长对话、自主摘要、溢出及压缩失败，核对近期调用完整、历史和会话隔离，摘要无法授权。
5. 验证缺少解释器、非零退出、超时、截断、停止和轮次上限。

## 验证
2026-12-26 macOS，bash scripts/cargo.sh "test --workspace" 在沙箱外 515 通过、2 忽略。node --test plugins/ai-chat/tests/agent.test.js 共 6 项通过。check-frontend.js 与 check-i18n.js 通过。

1. real plugin entry 与 direct answer 测试验证普通流式、直接回答无工具。界面切换待手测。
2. ai_chat_v8_terminal_loop 在真实 V8、bash、临时目录执行 ls、grep 和 python3 内联脚本。模型和批准由测试宿主模拟。Windows pwsh、Linux 和真实模型待验。
3. agent_review_is_single_use_and_bound_to_window 验证拒绝、跨窗、重放、停止。agent_terminal_approval_boundary 验证取消无标记、执行有标记。exec_boundary_refuses_every_way_to_escape_the_allowlist 通过。确认窗口关闭及超时仍待真机验证。
4. tool results 与 budget and overflow 用例验证自主摘要、保留调用对、隔离、溢出重试、失败保留原记录。授权不取自摘要。
5. agent_terminal_timeout_cancel_and_truncation、agent_terminal_approval_boundary 和插件停止、次数上限测试通过。pwsh 缺失待测。

## 开放问题
已确认按每条完整命令授权，覆盖只读操作及脚本。待验收步骤见 docs/verification.md，保留 approved。
