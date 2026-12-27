# AI 对话默认进入 Agent；异步能力等待默认两分钟

- **Date**: 2026-12-27
- **Status**: approved
- **优先级**: P1
- **相关**: [AI 对话单终端 Agent](2026-12-26-ai-chat-agent.md)、[Agent 本地图片与文档](2026-12-26-ai-chat-agent-local-attachments.md)、[插件超时与故障隔离](2026-12-26-plugin-watchdog.md)、[插件开发](../plugin-development.md)、[验证](../verification.md)

范围由用户在 2026-12-27 本轮对话确认：看门狗仅将**异步能力等待**的默认时限从 30 秒改为 2 分钟，连续执行 JS 仍为 3 秒；`ai-chat` 每次打开从 Agent 开始，手动切换不持久化。本规格覆盖两份旧规格中相应的一句默认值约定，其余契约不变。

## 背景与问题

AI 对话的 Agent 能直接回答，也能逐条批准后在本机处理任务和引用本地附件，但当前每次打开都从普通聊天开始，需要手动开启；同时能力请求未显式给期限时只等 30 秒，慢工具和长脚本更易提前失败。

## 目标与非目标

- 目标：`ai-chat` 新开窗口、关闭再打开、搜索直发及旧会话恢复时初始模式为 Agent；普通聊天仍可手动切回使用。
- 目标：没有显式期限的异步能力调用等待默认 120 秒；超时仍只拒绝一次并丢弃迟到结果。
- 非目标：不自动执行任何终端命令，不放宽逐命令确认、命令 60 秒执行、待确认 120 秒或模型单轮 300 秒；不修改插件权限声明或授权存储；不新增用户可配置项、窗口位置或会话模式记忆。
- 不改连续执行 JS 的默认 3 秒上限或显式期限的 +2 秒余量 / 10 分钟封顶；不改同步能力、CLI `--wait-ms` 收集时间或普通聊天的图片 / OCR 行为。

## 行为约定

1. `plugins/ai-chat/ui.js` 的初始会话状态为 Agent；`plugins/ai-chat/index.html` 首屏即显示 Agent 按下、文档入口为本地处理提示，脚本绑定后按状态统一绘制，避免先亮后灭或状态与按钮不一致。Agent 开启不发送请求，也不调用云端 OCR / 模型；只在用户发送后工作。
2. 手动点击 Agent 可切换普通聊天；点击规则（进行中的附件处理、待发附件阻止切换）和两种模式的附件分流保持原样。当前窗口内保持用户手动选择，不写入 kv 或新增存储键。关闭重开、刷新或新开独立聊天均为 Agent；旧历史只恢复原正文与附件标记，不改变其中附件的展示模式。
3. 搜索直发、划词预填和拖放沿用当前模式。新窗口直接搜索发送由 Agent 初始态发起，仍只发用户问题、等待命令批准；手动切回普通聊天后，才按普通聊天发送。保留忙碌 / 草稿 / 附件的待发送提示，不自动发送待发问题或命令。
4. 模型列表、权限错误、停止、拒绝、超时、次数上限、上下文压缩与普通聊天的流式输出行为不变。切回普通聊天可正常读图、OCR 与流式回答；带普通附件或已原生 OCR 的问题想切回 Agent 时仍须移除或等待处理，Agent 的本地附件切回普通模式时不得被自动上传。
5. `DEFAULT_CAP_TIMEOUT_MS` 为 120000；`capability_timeout` 无有效期限及非正数时使用它，包括未声明期限的调用。显式 `timeoutMs` / `timeout_ms` / `timeoutSecs` / `timeout_secs` 沿用原计算（+2000ms 余量、封顶 600000ms），不被新的默认值覆盖。`DEFAULT_EXEC_TIMEOUT_MS` 保持 3000，`capability_timeout` 的超时拒绝文案报出该请求实际采用的默认值。
6. 看门狗的终止、代次失效、迟到结果丢弃、插件重启及退出码 / 错误字段保持原契约；CLI 文本解释改为由常量生成，不再写死“默认 3 秒”或误用执行时限解释能力等待。`--timeout-ms` 是事件收集等待，`--wait-ms` 是 CLI 总等待，都不是看门狗默认值。

## 边界与失败态

- Agent 初始开启但无模型或无权限：沿用现有明确提示，不发送、不调用终端；按钮和附件仍按原交互响应。
- 窗口在回复中被关闭或重新打开：沿用停止 / 任务失效规则，不恢复已发请求；新页重新从 Agent 开始，原历史与错误标记保留。
- 异步请求没有期限字段：等至 120 秒的默认看门狗上限；若宿主自己明确报错先返回，则照常回传该错误。显式期限和 0 / 负数沿用既有规则。
- 连续执行 JS 超过 3 秒仍终止对应实例；空闲等待或调用宿主等待回复不计作连续执行，不受 3 秒误杀。
- 不承诺撤销外部副作用；不把默认等待加长描述成后台任务或永久运行许可。

## 涉及文件

- `plugins/ai-chat/{ui.js,index.html,efto-plugin.json,tests/agent.test.js}`：初始模式、首屏状态、插件版本和回归。
- `crates/jsrt/src/{watchdog.rs,bridge.rs}`：异步等待默认常量与文案、回归测试。
- `scripts/verify.ps1`：真实 CLI 回归；常规默认执行上限不变，并检查 `exec_timeout` 原因中的 `3000ms` 与 `capability_timeout:false`，不把 CLI 收集时间当看门狗默认值。
- `docs/{architecture,plugin-development,help.zh-CN,help.en-US,macos-parity-todo,verification}.md` 及对应施工 note；两份旧规格仅在原文加时点修订说明，历史验证证据不追改。

## 验收标准

1. 首屏、脚本初始状态与绑定后的按钮、文档提示一致为 Agent；不发送请求或 OCR，直到用户操作。
2. 手动切回普通聊天在当前窗口保持并可用（流式、普通图片/OCR 分流不变）；关闭重开 / 新实例重新为 Agent；不写模式偏好，旧历史及本地附件标记保留。
3. 新窗口搜索直发作 Agent 请求并逐命令确认；普通模式手动切回的行为、附件不匹配与忙碌/草稿保护均回归通过。
4. 无期限的能力请求默认 120000ms，连续执行默认保持 3000ms；显式短期限沿用带 +2000ms，0 / 负值忽略、上限不变。
5. 默认能力上限/连续执行分支的文案和超时结果符合各自常量；显式短期限仍按自身期限，超时只拒绝一次并丢弃迟到结果；真实 CLI 验证默认执行仍为 3 秒，不要求测试干等两分钟。
6. 相关单测、前端与 i18n 检查实际通过；真实重启后的 GUI、两分钟后默认超时与 macOS 未实测的部分明确记录。

## 验证

1. 首屏状态与绑定后的状态一致，默认 Agent 不主动请求：
   - `node --test plugins/ai-chat/tests/agent.test.js` 的 `a new window starts in Agent without sending or OCR; the choice lasts only for that window` 通过（24 passed / 0 failed，exit=0）。首屏 HTML 的按钮 class / `aria-pressed`、文档按钮初始 title 与加载真实 UI 脚本和事件绑定后的状态一致，只有用户操作才发送。测试不使用真实供应商模型或 OCR 服务。
2. 手动切回在窗口内保持，重开回到 Agent，不写模式偏好：
   - 同一用例在窗口内点击切回普通聊天，确认首屏/按钮/提示同步、正文与模型仍保存、写出的 `ai-chat.v1` 不含 `agent`；用同一份已存历史加载第二个窗口，仍为 Agent，按钮与文档提示正确；全程无 ask / ocr / preview。
   - `default Agent keeps ordinary chat available after an explicit switch` 用真实 UI 脚本发送默认 Agent 请求、点击切回后发送普通流式请求，普通图片仍走 preview 而非 Agent 本地附件；有待发普通图片时阻止切回。
3. 搜索直发和手动模式：
   - 原有 `both readiness orders, active conversation and no web parameters` 通过并断言默认 Agent；未手动切换时调用页面搜索直发，手动切回普通聊天后再次调用，请求的 `agent` 与当前窗口模式一致。真实脚本中的模型列表尚未到达时，页面搜索直发保留待发送问题，不自动发送。
4. 能力等待默认两分钟、连续执行默认三秒、显式期限不被覆盖：
   - `test -p efto-jsrt` 全量 60 passed / 0 failed / 0 ignored，exit=0；`capability_timeout_uses_default_or_explicit` 与 `exec_timeout_defaults_to_three_seconds` 覆盖 120000ms、3000ms、显式 500ms / 5s / 0 / 极大值、下划线别名、负秒和拒绝文案中的实际等待值。
5. 长于旧 30 秒默认值不提前拒绝：默认能力的调度直接使用 `Duration::from_millis(DEFAULT_CAP_TIMEOUT_MS)`，非 30000；未做两分钟实钟长等或真实长模型请求。显式短期限的实际 V8 测试 `slow_capability_fails_once_and_late_reply_is_dropped` 通过（仅 1 次 rejected、迟到回复未 resolve），并断言原因含 `2120ms`，不是默认值或连续执行上限；全量通过。
6. 相关入口与真实 CLI：
   - `test -p efto-app --lib parse_args_reads_value_flags` 通过（1 passed / 0 failed）；实际构建当前 `efto-cli.exe` 成功。`scripts/verify.ps1` 经 PowerShell Parser 预检查 0 错误，未整份重跑；CLI 探针 `plugin-run timo-watchdog-loop go x --wait-ms 4500 --json`（独立测试插件、非静音）实际 exit=4、`exec_timeout=true`、`capability_timeout=false`，错误含 `连续执行超过 3000ms`；非静音且 `RUST_LOG=error` 实际输出「原因: 连续执行超时（看门狗，默认 3 秒）」。探针已停止并清理。
   - `scripts/package-plugins.ps1 -Only ai-chat`（临时输出目录）实际成功：`ai-chat-0.2.1.zip` 50.8 KB；解包核对 `version=0.2.1`、权限 `clipboard,file,network`，首屏 Agent 按下，UI、index、清单与源文件逐字节一致。未修改真实插件安装或授权。
   - `node scripts/check-frontend.js`、`node scripts/check-i18n.js`（831 keys，2 languages）、`node scripts/check-time-probe.js`、`node --check frontend/settings.js` 及逐文件 `node --check` UI/main/agent/测试脚本均 exit=0。
   - 应用库全量实跑 `-p efto-app --lib`：225 passed / 3 failed / 1 ignored；3 个失败均为 `workflow::tests`（`editor_template_state_and_pretty_json_run`、`second_step_failure_and_cancel_stop_before_third_step_and_can_rerun`、`two_step_workflow_runs_and_survives_a_reload`），前者的步骤错误为 `权限 context … 尚未授权`，属于本次范围之外；未修改授权或放宽断言。该次运行在并行更新模块已能编译之后，未运行工作区全量。
   - 未验证：真实重启后的 efto GUI、真实 WebView 显示和用户实际点击、无期限请求等待满两分钟的实际时钟调用、macOS。当前运行中的 efto 为旧构建；新插件清单或宿主看门狗默认值均须加载新构建后才可见。

## 开放问题

已由用户确认：只看异步能力等待并改为两分钟；每次打开都从 Agent 开始，不记住手动切回普通聊天。
