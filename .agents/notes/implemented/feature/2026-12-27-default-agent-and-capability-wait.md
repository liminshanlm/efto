# AI 对话默认进入 Agent；未声明期限的异步能力等待默认两分钟

- **Date**: 2026-12-27
- **Status**: done
- **相关**: [需求与验证](../../../../docs/specs/2026-12-27-ai-chat-default-agent-and-cap-watchdog.md)、[插件开发](../../../../docs/plugin-development.md)、[AI 对话单终端 Agent](../../../../docs/specs/2026-12-26-ai-chat-agent.md)、[插件看门狗](../../../../docs/specs/2026-12-26-plugin-watchdog.md)

## 需求确认

用户最初要求「ai-chat 默认改成 agent 模式」，同时把看门狗超时默认改成两分钟。确认选项时用户明确选择：**只改异步能力等待 30 秒 → 2 分钟**；**每次打开都从 Agent 开始，不记住手动切回普通聊天**。没有将连续执行 JS 的三秒改成两分钟，也没有改 Agent 命令 60 秒、等待确认 120 秒或模型请求 300 秒。

## 做法

- `plugins/ai-chat/ui.js`：初始状态 `agent: true`；`syncAgentUI` 统一按状态设置按钮、文档入口提示，在页面绑定时执行，替代原来仅由点击分支改 UI。`toggleAgent` 保留已有模式切换保护（有附件须先移除，附件处理中不能切）并只修改本次窗口状态。
- `plugins/ai-chat/index.html`：首屏按钮默认按下、文档 title 与本地处理一致，空态说明说明默认 Agent 与可手动切回普通聊天。
- `plugins/ai-chat/efto-plugin.json`：版本 0.2.0 → 0.2.1，权限仍为 `clipboard,file,network`。已有 user grant 的摘要是旧内容摘要，加载新插件时仍按既有授权规则重新确认；本次未更改或批准真实授权。
- `crates/jsrt/src/watchdog.rs`：`DEFAULT_CAP_TIMEOUT_MS = 120_000`；`DEFAULT_EXEC_TIMEOUT_MS` 仍 3000。超时任务记录臂上定时器实际采用的等待值，拒绝文案使用实际值而非默认常量；显式期限的 +2000ms 余量及 600000ms 封顶保持。无新增用户配置或公共 API。
- `crates/jsrt/src/bridge.rs`：更新 arm 处默认值说明。
- `crates/jsrt/src/runtime.rs`：既有显式短期限真实 V8 回归增加断言，拒绝原因包含实际 `2120ms`；回归证实迟到结果未 resolve 且只拒绝一次。
- `crates/app/src/cli.rs`：文本解释的默认秒数由 `DEFAULT_EXEC_TIMEOUT_MS` 计算，不再硬编码。首次考虑过新增短等待诊断开关，但补丁因上下文校验失败未落盘，随即放弃，没有留下局部实现或新 CLI 参数。
- `scripts/verify.ps1`：死循环 CLI 断言加入 `3000ms` 与 `capability_timeout:false`，防止误用两分钟能力等待解释执行超时。
- 同步 `docs/architecture.md`、`docs/plugin-development.md`、中英帮助、macOS 同步清单与两份旧规格的时点修订；历史验证记录未追改。

## 验证

- `node --test plugins/ai-chat/tests/agent.test.js`：24 passed / 0 failed，exit=0。新增用例实际加载 `ui.js` 的事件与保存路径：首屏与绑定后 Agent 按下、文档 title 为本地；点击切回只影响当前窗口且保存对象无 agent 字段；重新加载相同历史从 Agent 开始；默认请求走 Agent、手动切回后走普通流式与图像预览；待发普通图片阻止切回且不发送。原有搜索直发回归断言默认 Agent，手动切回后的搜索直发沿用普通模式。测试中模型/终端/宿主均为受控桩，未调用真实供应商。
- `scripts/cargo.ps1 -Cmd "test -p efto-jsrt"`：60 passed / 0 failed / 0 ignored，exit=0；包含默认两分钟/三秒、显式短值/下划线别名/负秒/上限及真实 V8 短期限文案回归。没有实钟等待两分钟，未做真实长模型/长工具实测。
- `scripts/cargo.ps1 -Cmd "test -p efto-app --lib parse_args_reads_value_flags"`：1 passed，exit=0；实际构建新版 debug `efto-cli.exe` 成功。应用库全量：225 passed / 3 failed / 1 ignored。失败均为 `workflow::tests`（`editor_template_state_and_pretty_json_run`、`second_step_failure_and_cancel_stop_before_third_step_and_can_rerun`、`two_step_workflow_runs_and_survives_a_reload`）；首个错误为 `wf.trim` 的 `权限 context … 尚未授权`。实际 `plugin-grants.json` 保留的是旧摘要下的 workflows 授权；属于本次范围外，未改授权或弱化断言。没有运行工作区全量。
- 真实 CLI 独立探针 `plugin-run timo-watchdog-loop go x --wait-ms 4500 --json`：exit=4，解析 JSON 得 `exec_timeout:true`、`capability_timeout:false`、`stopped:true`，错误含「连续执行超过 3000ms」。非静音且 `RUST_LOG=error` 实际输出「原因: 连续执行超时（看门狗，默认 3 秒）」。最初把 tracing 日志一并读入 JSON 导致验证解析失败，分开 stdout/stderr 后由同一新构建取得上述结果；不是看门狗或 CLI JSON 回归。探针仅用于本次，已停止并清理。
- `scripts/package-plugins.ps1 -Only ai-chat -OutDir <临时目录>`：exit=0，生成 51982 字节的 `ai-chat-0.2.1.zip`；解包核对 name/version/permissions、首屏 Agent 按下，UI、index、清单与对应源文件一致。未安装或覆盖真实插件。
- `check-frontend.js`、`check-i18n.js`（831 keys、2 languages）、`check-time-probe.js`、`node --check frontend/settings.js`、`node --check` AI 对话 UI/main/agent/测试通过。`verify.ps1` 经 PowerShell Parser 检查 0 错误，ASCII 规则保持；未整份重跑该脚本。
- 未验证：真实重启后的 efto GUI、WebView 交互目视与用户点击、无期限异步能力实际等满两分钟、macOS。没有重启或替换用户正在运行的 release efto，因此默认模式与此新看门狗时限须加载新构建后才生效。

## 判据

- 「默认 Agent」是每次新窗口的初始模式，不是每会话授权、自动执行或永久开启的普通附件上传许可。后续若需求改为记住手动选择，应另立规格，不把临时状态写进历史。
- 两个看门狗默认值分别服务于连续 JS 执行终止与异步等待隔离。不要把 CLI `--wait-ms`/`--timeout-ms` 或 Agent 命令超时混入它们。拒绝原因必须报告请求实际采用的期限。
- 随 `ai-chat` 内容变化，授权摘要随插件版本升级变化；不因默认模式更改而绕过既有确认规则。
- 本次默认值改变而需要 macOS 对照的条目已登记在同步清单；Windows 自动化的通过不等于真实 macOS GUI 已验证。
