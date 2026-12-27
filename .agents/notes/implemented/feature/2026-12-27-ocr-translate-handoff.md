# 2026-12-27 官方插件联调：OCR → 下一步 → 翻译（任务 D）

## 背景

「下一步」菜单契约（任务 B）冻结后，需要用官方插件走一条真实跨插件链路：
OCR 识别结果 → 下一步 → 翻译插件领取 → 发送前确认 → 可复制译文。

## 做的改动

- **OCR 插件**
  - `plugins/ocr/efto-plugin.json`：`permissions` 追加 `"context"`（`pipeline.offer` 归 `context` 权限，缺声明会被拒绝）。
  - `plugins/ocr/main.js`：新增 `nextBusy/nextError/nextInfo` 状态字段、`utf8Len`、`resetNextStep`、`offerNextStep`；
    `onMainMessage` 增加 `next-step` 分支（只认用户点击带来的当前可见文本，缺 `data.text` 时回退 `state.result`）；
    识别开始 / `reset` / 进入插件时重置下一步状态。`offerNextStep` 规则：
    识别中或提交中不提交；空白结果不提交并提示；同一文本 1.5 秒内去重（`NEXT_STEP_DEDUPE_MS`）；
    UTF-8 字节超过 1 MiB 先拦并提示；只发 `{type:'text', text, label:'OCR 结果'}`，不带截图路径；
    `offer` 抛错（权限拒绝等）显示原因并追加「请到 设置 → 插件 确认 OCR 插件（ocr）的 context 权限」；
    日志只写 offer id 与字节数，不写正文；**不修改 `state.result`**（返回 OCR 窗口时结果仍在）。
  - `plugins/ocr/index.html`：结果操作栏在「重新识别」后新增 `#btnNext`「下一步」按钮，有结果且非识别中/提交中才可点；
    状态栏优先显示 `nextError`（红）/`nextInfo`（绿）。
- **翻译插件**
  - `plugins/translate/efto-plugin.json`：`permissions` 改为 `["network","context"]`，新增 `"accepts": ["text"]`。
  - `plugins/translate/main.js`：`onPluginEnter` 增加 `code === 'pipeline:take'` 分支 → `handlePipelineTake`：
    解析 `payload` 为十进制 id、同一引用只领取一次（`lastOfferId`）、`taking` 互斥、`efto.pipeline.take(offerId)` 后
    只接受 `{type:'text', text}`（空白/非文本 → 「无法继续翻译」零网络）。
    `presentPending` 用 `efto.output` 展示待译文本、目标语言（`targetLanguage`：中文为主 → 英文，否则简体中文）、
    服务（`resolveService` 从 `efto.ai.models()` 取默认模型名与地址；空列表/缺默认/默认不存在 → 设置 → 模型 提示且零网络）
    与确认指令行；确认交互设计为**第二跳输入**：`handleConfirmWord` 仅识别 `确认发送` / `取消发送`，
    确认才 `sendPending` → `efto.ai.chat`（沿用原 `ask`/`parseModelJson`/`emit` 行）；取消零网络并保留原文；
    重复确认（`CONFIRM_REPEAT_MS`）不重复发送；服务失败保留原文可复制、有效期内可再次确认重试、不静默换服务；
    2 分钟确认有效期（`CONFIRM_TTL_MS`）；日志只写引用 id 与字符数，不写正文。原 `翻译 xxx` / `fy xxx` 默认分支不变，
    但若输入恰为 `确认发送` / `取消发送` 且有等待确认的内容则走确认逻辑。
- **测试**：`plugins/ocr/tests/next-step-test.js`、`plugins/translate/tests/run-all.js` + `handoff-test.js`
  （用 `vm`/假 `efto` 全局，离线可跑）。
- **文档**：`docs/official-plugins.md`、`docs/plugin-development.md`（末尾「接收方示例：OCR → 翻译」）、
  `docs/help.zh-CN.md` / `docs/help.en-US.md`（OCR 条目补充）、`docs/macos-parity-todo.md`（末尾一行）、
  `docs/verification.md`（追加 2026-12-27 OCR→翻译验证节）、spec 的「涉及文件」「验证」小节。

## 为什么这样做

- **不新增 `ui` 权限**：原任务提示允许 `showUI`/共享视图，但 `efto.ui.showList/showForm` 归 `ui` 权限，
  且翻译插件无 `index.html`；为把权限范围收敛到契约要求的 `["network","context"]`（也避免给无 UI 插件加窗口与图标负担），
  采用「`efto.output` 展示 + 搜索框输入『翻译 确认发送 / 取消发送』」的纯后端确认：不新增常驻进程/轮询，
  仍是用户明确确认后才调用网络。
- **只提交文本**：OCR 的 `offerNextStep` 不接受也不发送路径；1 MiB 预检避免宿主拒绝后才提示。
- **领取一次**：用 `lastOfferId` + `taking` 双重保证重复的 `pipeline:take` 唤起不重复 `take`。

## 遗留 / 注意

- **真实 GUI 手测未做**：固定英文截图 → OCR → 点「下一步」→ 主窗口「下一步」菜单选翻译 → 确认 → 复制；
  以及划词翻译（`universal.rs` 预填「翻译 <文本>」）与截图工具栏「OCR」按钮的真实窗口回归未做。
- `scripts/verify.ps1` 未跑、未改（按任务边界）；建议主任务把 `node plugins/ocr/tests/run-all.js` 与
  `node plugins/translate/tests/run-all.js` 接入无 GUI 检查（脚本需纯 ASCII）。
- 当前沙箱下 `pwsh` 工具不可用（无沙箱后端），测试与检查经持久终端执行；文件写入经 `apply_patch` 以
  `danger-full-access` 批准完成。
- 本任务未改 `crates/**` / `frontend/**` / `plugin-sdk/efto.d.ts`；`docs/todo.md` 未改（按任务边界）。
