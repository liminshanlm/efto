# 集成验收审查修复：权限闭环、结果偏好、工作流取消与结果行内置动作

- **Date**: 2026-12-27
- **Status**: done
- **相关**: docs/architecture.md、docs/plugin-development.md、docs/verification.md、
  docs/macos-parity-todo.md、docs/specs/2026-12-26-plugin-grants.md、
  docs/specs/2026-12-26-result-preferences.md、docs/specs/2026-12-26-light-workflows.md、
  docs/specs/2026-12-26-context-routing.md、docs/specs/2026-12-26-plugin-distribution.md

## 背景

前一晚的「集成验收 + 代码审查」判定不通过，列出 3 条失败单测、≥4 条未真正达标的验收项、
若干权限边界缺口、工作流取消空转、macOS 编译断点以及一份性能/精简清单。本轮按那份清单逐条落地。

## 做法（按审查清单）

### 权限边界（bug-fix）

- `grants::permission_for` 补三条：`("system","imagePreview")`→file、`("redirect","to")`→file、
  `("hosts","path")|("hosts","read")`→exec。前两条原本完全不受控。
- 新增 `AppData::check_permission(plugin, perm)` 作为唯一判定实现；`host.rs` 的
  `TauriHost::check_permission`、`actions::recheck`、`workflow::check_step_permission`
  三处各自的 declared+digest+verdict 拼装全部收敛到它。
- fail-closed：原 `host.rs::check_permission` 在「查不到插件根目录」时 `Ok(())`，
  改为拒绝（插件未知 / 已停用 / 平台不匹配）。
- `ui.rs::plugin_redirect` 之前既没反查来源插件也没查权限，任何插件页面都能凭它打开任意 URL。
  现在先 `plugin_of` 再 `check_permission("redirect","to")`。
- `reload_plugins` 换完注册表调 `invalidate_grant_digest(None)`，堵「同 id 换内容拿旧摘要」。
- 授权类命令（`approve_plugin_grants` / `revoke_plugin_grants` / `plugin_sources_save` /
  `plugin_sources_check` / `plugin_sources_apply`）加 `require_host_window`：插件 UI 页面与
  共享视图窗口能 invoke 任意自定义命令，必须挡掉（否则有 `file` 的插件可以给自己加 `exec`）。
- `ai.beginTerminal` / `ai.terminal` / `ai.stopTerminal` 只判 `plugin == "ai-chat"`，
  撤销授权后仍能跑任意命令 → 增加 `terminal_guard()`（已撤销 / 摘要过期即拒）。
  不改 ai-chat 清单：那会让摘要变化，导致全部用户重新授权。
- `save_result_prefs` 改返回 `Result`，六个偏好命令改成「克隆 → 落盘 → 提交」，
  失败把原因回前端（不再只记日志后提示「已保存」）。

### 结果偏好与搜索（bug-fix）

- `find_hit_for_pref` 原只认应用索引与 `plugin:<id>:<cmd>` → 补齐四类：`plugin://<id>#<slug>`
  （新增 `PluginRegistry::hit_by_id`，兼容旧 `plugin:<id>[:<cmd>]`，停用插件返回 None）、
  `action:<name>`、`snippet:<id>`、应用索引；未知 ID 明确报错。
- 偏好链修成 `隐藏 → 别名 → 学习 → 别名（压过学习）→ 固定`
  （`result_prefs::apply_user_preferences`），修掉「别名目标被查询习惯学习换走」。
- CLI `search` / `launch` 补上同一套偏好（原本只有 GUI 用，两边结果不一致）。

### 工作流与 CLI（bug-fix）

- `workflow_run` 改 `async` + `spawn_blocking`：同步命令占主线程时 `workflow_cancel`
  根本没机会被调用。
- CLI `("workflow","run")` 的每步复核闭包由 `|_| Ok(())` 改为真实判定；
  CLI `("workflow","cancel")` 由 `Ok(true)`（虚假成功）改为明确报错（没有运行中的工作流）。

### 插件更新（bug-fix）

- `apply_update` 原本绕过 `evaluate_update` 直接下载切换（降级 / 同版本 / 来路不明 /
  新增权限未批准四类拒绝都不生效）。现在先评估再下载；暂存 / 目标 / 备份目录名用
  `sanitize_key` 兜住来源索引里带来的 id 与 version。

### 结果行内置动作（bug-fix / feature）

- `result_action_run` 对内置动作一律报「请走原有通道」，前端 `Tab` 菜单里挂的
  `app.reveal` / `app.copy_path` / `window.minimize` 点了只弹「该动作暂不可用」。
  新增 `run_builtin_row_action` 落地三项；新 `winproc::minimize`（Windows
  `ShowWindow(SW_MINIMIZE)` + `IsIconic` 校验；macOS 复用 `tile::ax` 的 AXMinimized；
  已最小化时幂等返回）。
- 前端 `payloadOf` 补应用行的 `payload.target.path`，并把三项接进 `result_action_run`。
- `context::recommended_actions` 给文本类（URL / JSON / Text）补 `paste`，与通用动作菜单同口径。

### 性能与精简（simplification）

- 启动路径 `Settings::load()` 两次 → 一次：新增 `AppData::with_settings(host, settings)`。
- 插件发现逻辑两处重复 → `discover_registry(settings)`。
- `set_plugin_search_items` 三次取锁 → 一次写锁。
- 持锁磁盘 I/O 移到锁外：`record_usage` / `record_recent` / `record_query_success` /
  `clear_query_learning` / `clear_recent`。
- `merge_with_untouched_sources` 的 O(n²) `any` 判重 → `HashSet`（跑在索引监听读锁里）。
- `perf::record` 样本上限 512，超出丢最旧一半。

## 验证

- `powershell -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：
  app 215 passed / 1 ignored、core 403、jsrt 60，**0 failed**，exit=0。
- `powershell -ExecutionPolicy Bypass -File scripts/verify.ps1`：`ALL CHECKS PASSED`，exit=0。
- `node scripts/check-frontend.js`、`check-i18n.js`（728 keys）、`check-query-consistency.js`（16 项）通过。
- 新增单测见 `docs/verification.md` 同名小节（6 条，覆盖别名压过学习、`hit_by_id` 还原、
  能力表守卫、授权命令窗口校验、四类可绑定目标解析）。
- 未验证：真实 GUI 里 `Tab` 三项的目视手测（需重启 efto 加载新构建）；macOS 编译与实跑
  （清单登记「待同步」）。

## 判据

- 宿主侧权限判定只允许有一份实现；再加能力入口时改 `permission_for` + 调
  `AppData::check_permission`，不要各自拼 declared + digest + verdict。
- 需要「有插件记录才能用」且不进权限表的特殊通道（如 Agent 终端），必须同时看
  `is_revoked` 与 `has_stale`，否则撤销后仍留后门。
- 插件 UI 页面能 invoke 任意自定义命令：涉及宿主设置 / 授权的命令必须自查调用方窗口 label。
- 授权按内容摘要保存：给随附插件加权限声明会让全部用户重新授权，能不加就不加。
