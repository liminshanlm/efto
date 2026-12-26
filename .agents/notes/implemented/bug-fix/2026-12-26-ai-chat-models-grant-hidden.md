# AI 对话模型下拉空白：模型列表被权限拒绝后静默变空，原因未显示

- **Date**: 2026-12-26
- **Status**: done
- **相关**: docs/plugin-development.md、docs/specs/2026-12-26-plugin-grants.md、plugins/ai-chat/main.js、plugins/ai-chat/ui.js

## 现象

`设置 → 模型` 里已配置模型并设为默认，但打开 AI 对话后右上角模型下拉空白，无法发送。

## 根因

插件权限边界（spec 2026-12-26-plugin-grants）把 `ai.models` 归到 `network` 权限，未授权时
`efto.ai.models()` 抛出明确错误。`plugins/ai-chat/main.js` 的 `init` 分支没有捕获，
错误抛到 `fire()` 的 hook 兜底里只写日志；UI 侧永远收不到 `models` 事件，`state.models` 保持空，
下拉框里一个 option 都没有，看起来就是"明明有模型却空着"。`~/.efto/plugin-grants.json` 当时不存在。

## 做法

- `main.js`：`init` 分支 try/catch，失败时照常发 `models` 事件并带上 `error` 文案（不再静默丢事件）。
- `ui.js`：`renderModels` 收到 `error` 时下拉显示"模型不可用"（title 放完整原因），
  `#model-state` 也写"模型不可用"，并在提示条显示"无法读取模型列表：<原因>"。
- `tests/agent.test.js`：新增用例覆盖"被拒绝 → 事件带 error → UI 展示原因"。
- 数据侧：用 `efto-cli plugin-grant` 批准 11 个待确认插件的清单声明范围（用户确认）；
  授权按内容摘要保存，改完插件后需重新批准一次。

## 验证

- `node --test plugins/ai-chat/tests/agent.test.js`：22 passed。
- 临时探针插件（清单 `permissions:["network"]`，调用 `efto.ai.models()`）：
  未授权输出 `ai.models: 权限 network … 尚未授权`；`plugin-grant --permissions network` 后
  输出 `MODELS ["mimo"] default=model-mwk33prq-1`。探针目录与授权记录已清理。
- 未验证：真实 GUI 里重启后的下拉恢复与"模型不可用"提示的呈现。

## 判据

授权表只在宿主启动时载入（`Shared::new` 里 `GrantsFile::load`），CLI 改完授权要重启 efto 才生效。
