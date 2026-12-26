# AI 对话搜索直发与移除联网入口

- **Date**: 2026-12-26
- **Status**: done
- **优先级**: P1
- **相关**: docs/specs/2026-12-26-ai-chat-agent.md、docs/architecture.md

## 背景与问题
搜索框提交问题后还要再回车。聊天联网开关依赖特定模型，用户要求移除。

## 目标与非目标
搜索框一键提问，移除 ai-chat 联网功能。保留其他插件使用的宿主联网 API，保留 Agent 逐条命令确认。

## 行为约定
1. 搜索框输入 ai 加非空问题并回车，等待聊天历史和模型加载后，以当前模型和模式在当前会话发送一次。只输入 ai 或后缀全为空白时只打开窗口。
2. 通用动作的选中文本仍只预填，避免自动上传。搜索入口与选中文本入口须能区分。
3. 移除联网按钮、偏好读写和请求参数。旧联网偏好不生效。保留图片、文档、Agent、普通聊天和历史记录。

## 边界与失败态
模型未配置时保留问题并提示配置。正在回复、有草稿或附件时单独显示待发送问题，允许手动发送或取消，避免覆盖草稿、夹带附件或中断回复。发送失败沿用错误展示，不自动重发。

## 涉及文件
frontend/app.js、plugins/ai-chat/{main.js,agent.js,ui.js,index.html,style.css,tests/agent.test.js}、docs/{architecture,plugin-development,verification,macos-parity-todo}.md。

## 验收标准
1. 冷启动、复用窗口、模型与历史乱序返回时，同一次搜索只发一条。
2. 空问题、选中文本、无模型及忙碌或有草稿附件时不误发、不丢草稿。
3. 恢复旧联网偏好后无联网按钮，请求不携带 webSearch/readUrl，普通聊天与 Agent 可用。

## 验证
1. efto-cli search "ai hello" --json 命中 ai-chat，feature 为 hello。模拟测试 only an explicit matching、selection only prefills、both readiness orders 通过，覆盖最近记录、重复拉取、当前会话和两种加载顺序。
2. busy, draft, attachment and missing model 与 selection only prefills 测试通过，确认保留草稿、附件及选中文本不自动发送。
3. node --test plugins/ai-chat/tests/agent.test.js 11 项通过，包含旧偏好无效、无联网按钮、无联网参数、普通流式与 Agent。check-frontend.js、check-i18n.js 通过。未调用真实模型。

## 开放问题
用户确认沿用当前会话。
