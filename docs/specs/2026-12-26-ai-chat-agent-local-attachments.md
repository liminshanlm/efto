# Agent 本地图片与文档

- **Date**: 2026-12-26
- **Status**: approved
- **优先级**: P1
- **相关**: 2026-12-26-ai-chat-agent.md、docs/plugin-development.md

## 背景与问题
Agent 只接收文本。普通聊天会向模型发送图片，选择文档时即调用云端 OCR，不能复用这条上传路径。

## 目标与非目标
Agent 可以引用本地图片和文档，由模型选择本机工具或脚本处理。保留 terminal 唯一工具及逐命令确认，不自动上传、安装软件或引入新的解析服务。普通聊天保持原有行为。

## 行为约定
1. Agent 支持选择、拖放图片和文档，以及现有平台支持的粘贴图片。沿用每条 4 张图片、3 份文档上限。显示本地附件，可移除。只附文件时让模型询问用途。
2. 附件仅在本地保存引用。模型只收到用户输入、附件编号、类型和扩展名。宿主将引用绑定为子进程环境变量，例如 EFTO_ATTACHMENT_1，模型无需知道真实路径。用户在确认窗口查看文件名、路径、完整命令与脚本。
3. 模型自主决定是否调用终端，可用现有工具或 Python、Node 等本地运行时处理。禁止自动调用云 OCR、视觉接口或将文件编码进请求。提示模型不得通过命令外传文件或输出原文件全文。
4. 每条命令仍需批准。批准命令后自动回传处理结果，确认窗口明确告知输出可能含文件内容。拒绝执行则停止。终端仍以用户权限运行，无网络沙箱。
5. 历史、重新生成和模式切换保留本地标记。普通聊天不得自动上传 Agent 历史附件。待发送的本地附件不能随切换模式转成普通附件。搜索直发不夹带待发附件。普通模式已有附件或 OCR 处理中时提示先处理，防止混用。

## 边界与失败态
文件失效、运行时缺失、格式不支持、权限不足和超时明确提示，不自动回退云端。沿用现有停止、次数和输出限制。临时粘贴文件过期后提示重新添加。

## 涉及文件
plugins/ai-chat/{index.html,ui.js,main.js,agent.js,tests/agent.test.js}、crates/app/src/{agent,host}.rs、crates/core/src/exec.rs、frontend/agent-review.html、plugin-sdk/efto.d.ts、docs/{architecture,plugin-development,verification,macos-parity-todo}.md。

## 验收标准
1. 选择、拖放和粘贴入口可用，移除、数量限制和仅附件提问符合约定。普通聊天回归通过。
2. 模拟模型检查每次请求，无原文件、预览、真实路径和未授权输出，云端 OCR 调用为零。覆盖历史、摘要、重试和切换模式。
3. 用临时图片和文档验证模型按引用生成本地脚本，批准后可处理含空格与中文的路径。拒绝执行无副作用，批准后自动回传结果。
4. 模拟文件缺失、工具缺失、超时和停止，均无云端回退。

## 验证
2026-12-26 macOS 执行 node --test plugins/ai-chat/tests/agent.test.js，21 项通过。bash scripts/cargo.sh "test --workspace" 518 项通过、2 项忽略。前端与 i18n 守卫通过。

1. local images and documents、attachment-only、pasting in Agent mode 覆盖附件分流、数量限制、仅附件消息、粘贴和普通 OCR。chat_pastes_keep_distinct_contents 验证重复粘贴不覆盖。
2. only aliases、summary requests、regeneration 及历史恢复测试捕获请求，检查无路径与附件正文，跨模式重新生成保留回答。
3. agent_attachment_paths_are_data_not_shell_code 在 Bash 读取带中文和特殊字符的临时文本与 PNG 文件头。review page、agent_review_is_single_use_and_bound_to_window 验证展示及一次授权。only aliases 验证自动回传。
4. unsupported hosts、agent_terminal_timeout_cancel_and_truncation、stop during model or terminal 验证失败与停止。真实模型、Windows、桌面拖放与系统剪贴板待真机验收。

## 开放问题
用户确认 A，批准命令后自动回传处理结果。
