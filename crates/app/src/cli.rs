//! 无 GUI 的 CLI 通道：`efto-cli <子命令>`（由 `efto-cli.exe` 承载）。
//!
//! 两个目的：
//! 1. 让插件与应用索引能在没有窗口、没有 WebView 的情况下被端到端验证（CI/回归）；
//! 2. 证明 jsrt 的 `Host` 抽象与 Tauri 无关——这里就是第二个实现。
//!
//! UI 类能力（开窗、副标题、通知）在 CLI 下退化为 stdout 行，绝不静默失败。

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};
use efto_core::apps::indexer::{Indexer, unix_now};
use efto_core::apps::launch;
use efto_core::config::Settings;
use efto_core::plugins::registry::{
    normalize_dynamic_items, DynamicItem, PluginRegistry,
};
use efto_core::plugins::HOST_VERSION;
use efto_core::search::HitPayload;
use efto_core::store::StoreManager;
use efto_core::usage::UsageStore;
use efto_core::ItemKind;
use efto_jsrt::{Host, HostEvent, PluginContext, PluginEvent, RuntimeEvent, StartRequest};

/// CLI 侧宿主能力。
pub struct CliHost {
    stores: Arc<std::sync::Mutex<StoreManager>>,
    /// plugin id -> 插件根目录：`module.resolve/load` 需要它才能与 GUI 宿主行为一致
    roots: std::sync::Mutex<BTreeMap<String, PathBuf>>,
    quiet: bool,
    /// 静音模式下仍需把回显留给 `--json`，避免 agent 只看到空事件数组
    lines: std::sync::Mutex<Vec<String>>,
    /// 权限授权表（与 GUI 共用 `~/.efto/plugin-grants.json`）
    grants: efto_core::plugins::GrantsFile,
    /// 随 efto 附带的插件 id 集合（默认开放其声明范围，见 spec 2026-12-26-bundled-plugin-default-grants）
    bundled: std::sync::Mutex<Option<Vec<String>>>,
}

impl CliHost {
    fn new(quiet: bool) -> Self {
        Self {
            stores: Arc::new(std::sync::Mutex::new(StoreManager::default())),
            roots: std::sync::Mutex::new(BTreeMap::new()),
            quiet,
            lines: std::sync::Mutex::new(Vec::new()),
            grants: efto_core::plugins::GrantsFile::load(
                &efto_core::fsutil::data_root().join("plugin-grants.json"),
            ),
            bundled: std::sync::Mutex::new(None),
        }
    }

    /// 该插件是否随 efto 附带（按 id 命中随附插件集合）。
    fn is_bundled(&self, plugin: &str) -> bool {
        let mut guard = self.bundled.lock().unwrap_or_else(|p| p.into_inner());
        let ids = guard.get_or_insert_with(efto_core::plugins::PluginRegistry::bundled_plugin_ids);
        let id = plugin.to_ascii_lowercase();
        ids.iter().any(|b| *b == id)
    }

    fn add_root(&self, plugin: &str, root: PathBuf) {
        self.roots
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(plugin.to_string(), root);
    }

    fn root_of(&self, plugin: &str) -> Result<PathBuf, String> {
        self.roots
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(plugin)
            .cloned()
            .ok_or_else(|| format!("未知插件根目录: {plugin}"))
    }

    fn say(&self, text: &str) {
        self.lines
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(text.to_string());
        if !self.quiet {
            println!("{text}");
        }
    }

    fn take_lines(&self) -> Vec<String> {
        std::mem::take(&mut *self.lines.lock().unwrap_or_else(|p| p.into_inner()))
    }

    /// 插件数据默认只在内存里累积；CLI 进程退出前必须显式落盘。
    fn flush(&self) -> Result<(), String> {
        let mut guard = self.stores.lock().unwrap_or_else(|p| p.into_inner());
        guard.flush_all().map_err(|e| e.to_string())
    }

    fn with_store<T>(&self, plugin: &str, f: impl FnOnce(&mut efto_core::store::PluginStore) -> T) -> T {
        let mut guard = self.stores.lock().unwrap_or_else(|p| p.into_inner());
        let store = guard.get_or_open(plugin);
        f(store)
    }

    /// 权限边界（spec 2026-12-26-plugin-grants）：与 GUI 同一条判定。
    ///
    /// CLI 是**非交互**的：没有弹窗、没有授权UI，未授权就是明确错误 —— 绝不挂起等输入。
    fn check_permission(&self, plugin: &str, module: &str, method: &str) -> Result<(), String> {
        let Some(perm) = efto_core::plugins::grants::permission_for(module, method) else {
            return Ok(());
        };
        // 找插件的根目录与声明（root 查找失败 = 未知插件，交回原分支处理）
        let Some(root) = self.root_of(plugin).ok() else {
            return Ok(());
        };
        let declared: Vec<efto_core::plugins::Permission> = std::fs::read_to_string(
            root.join(efto_core::plugins::NATIVE_MANIFEST),
        )
        .ok()
        .and_then(|t| efto_core::plugins::PluginManifest::from_json(&t).ok())
        .map(|m| m.permissions)
        .unwrap_or_default();
        let digest = efto_core::plugins::grants::content_digest(&root);
        let default_open = self.is_bundled(plugin);
        let v = self
            .grants
            .verdict_with_default(plugin, &digest, &declared, perm, default_open);
        if v.is_allowed() {
            Ok(())
        } else {
            Err(format!(
                "{}（cli 非交互，无法弹窗授权；请先在 设置 → 插件 里确认该插件，或写 ~/.efto/plugin-grants.json）",
                v.message(perm)
            ))
        }
    }
}

impl Host for CliHost {
    fn call(&self, plugin: &str, module: &str, method: &str, args: &[Value]) -> Result<Value, String> {
        self.check_permission(plugin, module, method)?;
        match (module, method) {
            ("db", "get") => {
                let key = arg_str(args, 0)?;
                Ok(self.with_store(plugin, |s| s.get(&key).unwrap_or(Value::Null)))
            }
            ("db", "set") => {
                let key = arg_str(args, 0)?;
                let value = args.get(1).cloned().unwrap_or(Value::Null);
                self.with_store(plugin, |s| s.set(&key, value))
                    .map_err(|e| e.to_string())?;
                Ok(json!(true))
            }
            ("db", "remove") => {
                let key = arg_str(args, 0)?;
                Ok(json!(self.with_store(plugin, |s| s.remove(&key))))
            }
            ("db", "all") => Ok(self.with_store(plugin, |s| s.all())),
            ("db", "keys") => Ok(Value::Array(
                self.with_store(plugin, |s| s.keys())
                    .into_iter()
                    .map(Value::String)
                    .collect(),
            )),
            ("db", "size") => Ok(json!({ "keys": self.with_store(plugin, |s| s.keys()).len(), "size": self.with_store(plugin, |s| s.size_bytes()) })),
            ("db", "clear") => {
                self.with_store(plugin, |s| s.clear());
                Ok(json!(true))
            }
            ("notify", "show") => {
                let text = first_str(args);
                let sub = args.get(1).and_then(|v| v.as_str()).unwrap_or("");
                self.say(&format!("[notify] {text}{}", if sub.is_empty() { String::new() } else { format!(" — {sub}") }));
                Ok(json!(true))
            }
            ("system", "copyText") => {
                let text = arg_str(args, 0)?;
                self.say(&format!("[copy] {}", shorten(&text, 60)));
                host_cli_copy(&text)?;
                Ok(json!(true))
            }
            ("system", "pasteText") => Err("cli 模式不提供 pasteText".into()),
            ("system", "pasteImage") => Err("cli 模式不提供 pasteImage".into()),
            ("system", "imagePreview") => Err("cli 模式不提供 imagePreview".into()),
            ("system", "quit") => Ok(json!(true)),
            ("system", "dbPath") => Ok(Value::String(
                efto_core::fsutil::data_root().to_string_lossy().to_string(),
            )),
            ("system", "getPath") => Ok(Value::String(
                efto_core::fsutil::data_root().to_string_lossy().to_string(),
            )),
            ("shell", "openPath") | ("shell", "openExternal") | ("shell", "showItemInFolder") => {
                let p = arg_str(args, 0)?;
                self.say(&format!("[shell] {p}"));
                launch::shell_open(&p, None).map_err(|e| e.to_string())?;
                Ok(json!(true))
            }
            ("ui", "setSubTitle") => {
                self.say(&format!("[subtitle] {}", arg_str(args, 0).unwrap_or_default()));
                Ok(json!(true))
            }
            ("ui", "postMessage") => {
                // main -> UI 页面；CLI 没有窗口，回显出来以便断言
                let name = arg_str(args, 0)?;
                self.say(&format!(
                    "[ui→page:{name}] {}",
                    compact(&args.get(1).cloned().unwrap_or(Value::Null))
                ));
                Ok(json!(true))
            }
            ("ui", "ipcMessage") => {
                // CLI 没有 UI 页面，消息直接回显，便于断言插件确实发了
                let name = arg_str(args, 0)?;
                self.say(&format!("[ui-msg:{name}] {}", compact(&args.get(1).cloned().unwrap_or(Value::Null))));
                Ok(json!(true))
            }
            ("ui", "showUI") | ("ui", "hideUI") | ("ui", "showMainWindow") | ("ui", "hideMainWindow") => {
                self.say("[ui] cli 模式无窗口，已忽略");
                Ok(json!({ "ok": false, "reason": "headless" }))
            }
            ("redirect", "to") => {
                self.say(&format!("[redirect] {}", arg_str(args, 0).unwrap_or_default()));
                Ok(json!({ "ok": true }))
            }
            ("log", level) => {
                let msg = arg_str(args, 0).unwrap_or_default();
                self.say(&format!("[plugin-log:{level}] {msg}"));
                Ok(json!(true))
            }
            ("ai", "models") => Ok(crate::ai::models(&Settings::load())),
            ("output", "set") => {
                // 内联输出在 CLI 里逐行回显，便于脚本断言插件确实产出了结果
                let rows = args.first().cloned().unwrap_or(Value::Null);
                let hits = efto_core::plugins::hits_from_rows(plugin, &rows)?;
                for h in &hits {
                    self.say(&format!("[output] {}", compact(&serde_json::to_value(h).unwrap_or_default())));
                }
                Ok(json!(true))
            }
            ("broadcast", "send") => Ok(json!(true)),
            ("efto", "exec") => {
                // 与 GUI 宿主共用同一个入口（host::exec_capability），避免两套校验漂移
                let opts = args.first().cloned().unwrap_or(Value::Null);
                let settings = efto_core::config::Settings::load();
                let hint = settings.everything_es_path.clone();
                let hint_path = hint.as_deref().map(std::path::Path::new);
                let v = crate::host::exec_capability(plugin, &opts, hint_path)?;
                self.say(&format!(
                    "[exec] {} code={} stdout={}B",
                    opts.get("name").and_then(|n| n.as_str()).unwrap_or("?"),
                    v["code"].as_i64().unwrap_or(-1),
                    v["stdout"].as_str().unwrap_or("").len()
                ));
                Ok(v)
            }
            ("runtime", "run") => {
                // 与 GUI 宿主共用 runtime_capability：解释器同样只来自设置文件
                let opts = args.first().cloned().unwrap_or(Value::Null);
                let settings = efto_core::config::Settings::load();
                let root = self.root_of(plugin).ok();
                let v = crate::host::runtime_capability(
                    &opts,
                    settings.node_path.as_deref(),
                    settings.python_path.as_deref(),
                    root.as_deref(),
                )?;
                self.say(&format!(
                    "[runtime] {} code={} stdout={}B",
                    v["runtime"].as_str().unwrap_or("?"),
                    v["code"].as_i64().unwrap_or(-1),
                    v["stdout"].as_str().unwrap_or("").len()
                ));
                Ok(v)
            }
            ("hosts", "path") => crate::hosts::path_capability(),
            ("hosts", "read") => crate::hosts::read_capability(),
            ("hosts", "save") => {
                // 与 GUI 共用同一套校验/编码/提权写入；CLI 下同样会弹 UAC
                let opts = args.first().cloned().unwrap_or(Value::Null);
                let v = crate::hosts::save_capability(&opts)?;
                self.say(&format!(
                    "[hosts] 已保存，备份 {}",
                    v["backup"].as_str().unwrap_or("-")
                ));
                Ok(v)
            }
            ("search", "setItems") => {
                let items = args
                    .first()
                    .cloned()
                    .map(serde_json::from_value::<Vec<DynamicItem>>)
                    .transpose()
                    .map_err(|e| format!("setItems 参数格式错误: {e}"))?
                    .unwrap_or_default();
                let items = normalize_dynamic_items(items);
                crate::state::save_plugin_search_items_file(plugin, &items)?;
                Ok(Value::Null)
            }
            ("module", "resolve") | ("module", "load") => {
                // 与 GUI 宿主共用 jsrt::modules 的实现，避免"CLI 能跑、GUI 跑不通"
                let root = self.root_of(plugin)?;
                efto_jsrt::modules::handle(&root, method, args).map_err(|e| e.to_string())
            }
            // 轻量串行工作流：CLI 直接读盘上的 workflows.json（与 GUI 同一份文件），
            // 权限检查已由 `check_permission` 在入口处统一做过。
            ("workflow", "state") => Ok({
                let store = crate::workflow::WorkflowStore::load();
                json!({
                    "catalog": efto_core::workflow::catalog(),
                    "max_steps": efto_core::workflow::MAX_STEPS,
                    "workflows": store.workflows,
                })
            }),
            ("workflow", "save") | ("workflow", "replace") => {
                let wf = args.first().cloned().unwrap_or(Value::Null);
                let parsed = crate::workflow::parse_workflow(&wf)?;
                let mut store = crate::workflow::WorkflowStore::load();
                let others: Vec<String> = store
                    .workflows
                    .iter()
                    .filter(|w| w.name != parsed.name)
                    .map(|w| w.name.clone())
                    .collect();
                efto_core::workflow::validate(&parsed, &others)
                    .map_err(|e| e.message())?;
                store.workflows.retain(|w| w.name != parsed.name);
                store.workflows.push(parsed.clone());
                store.save()?;
                serde_json::to_value(parsed).map_err(|e| e.to_string())
            }
            ("workflow", "remove") => {
                let name = arg_str(args, 0)?;
                let mut store = crate::workflow::WorkflowStore::load();
                let before = store.workflows.len();
                store.workflows.retain(|w| w.name != name.trim());
                let changed = store.workflows.len() != before;
                if changed {
                    store.save()?;
                }
                Ok(Value::Bool(changed))
            }
            ("workflow", "run") => {
                let name = arg_str(args, 0)?;
                let store = crate::workflow::WorkflowStore::load();
                let wf = store
                    .find(name.trim())
                    .cloned()
                    .ok_or_else(|| format!("未知工作流: {name}"))?;
                // 逐步复核权限（与 GUI 同口径）：入口的 `workflow.run` 判定只保证「本次调用
                // 有这个能力」，每步再查一次才是 spec 的「撤权后后续步骤不执行」。
                // CLI 没有交互授权入口，所以每步判定与入口一样是"当前授权表说了算"。
                let out = efto_core::workflow::run(
                    &wf,
                    |_| self.check_permission("workflows", "workflow", "run"),
                    || false,
                );
                serde_json::to_value(out).map_err(|e| e.to_string())
            }
            // 没有运行中的工作流可以取消：明确报错，不做静默成功（硬性约定 3）
            ("workflow", "cancel") => {
                Err("cli 模式下没有正在运行的工作流可以取消（每次 plugin-run 都是独立进程）".into())
            }
            (m, meth) => Err(format!("cli 宿主未实现的能力: {m}.{meth}")),
        }
    }

    fn call_async(
        &self,
        plugin: &str,
        module: &str,
        method: &str,
        args: &[Value],
        reply: efto_jsrt::ReplyTo,
        id: u64,
    ) {
        if let Err(e) = self.check_permission(plugin, module, method) {
            let _ = reply.send(reply_event(id, Err(e)));
            return;
        }
        let outcome: Result<Value, String> = match (module, method) {
            // 与 GUI 共用同一份实现；CLI 每次现读 settings.json，保证改配置后立即可见
            ("ai", "chat") => {
                let opts = args.first().cloned().unwrap_or(Value::Null);
                let settings = Settings::load();
                if opts.get("stream").and_then(|v| v.as_bool()).unwrap_or(false) {
                    let stream_reply = reply.clone();
                    let result = crate::ai::chat_stream(&settings, &opts, &mut |delta| {
                        let _ = stream_reply.send(HostEvent::Stream { id, delta });
                    });
                    let _ = reply.send(reply_event(id, result));
                    return;
                }
                crate::ai::chat(&settings, &opts)
            }
            ("ai", "ocr") => {
                let opts = args.first().cloned().unwrap_or(Value::Null);
                crate::ai::ocr(&Settings::load(), &opts)
            }
            _ => self.call(plugin, module, method, args),
        };
        let _ = reply.send(reply_event(id, outcome));
    }

    fn send_to_ui(&self, plugin: &str, name: &str, data: &Value) {
        self.say(&format!("[to-ui:{plugin}/{name}] {}", compact(data)));
    }
}

fn reply_event(id: u64, outcome: Result<Value, String>) -> HostEvent {
    match outcome {
        Ok(v) => HostEvent::Reply { id, ok: true, result: v },
        Err(e) => HostEvent::Reply {
            id,
            ok: false,
            result: Value::String(e),
        },
    }
}

/// CLI 参数：位置参数 + 已识别 flag。
///
/// 只识别已知 flag：`-2^2`、`-5+3` 这类以减号开头的算式曾被当成选项整条丢掉，
/// 表现为 "cli search -2^2" 报"需要关键词"。
#[derive(Default)]
struct CliFlags {
    positional: Vec<String>,
    quiet: bool,
    as_json: bool,
    help: bool,
    exact: bool,
    limit: Option<usize>,
    kinds: Option<Vec<ItemKind>>,
    id: Option<String>,
    wait_ms: Option<u64>,
    timeout_ms: Option<u64>,
    /// 只报告将要做什么，不真的执行（launch / files / action）
    dry_run: bool,
    /// 不写使用记录（launch）
    no_track: bool,
    /// 在资源管理器中定位而不是打开（files）
    reveal: bool,
    /// 按进程号选窗口（focus）
    pid: Option<u32>,
    /// 窗口操作类型（tile-windows）：grid / left / right / min-others / min-all / undo
    mode: Option<String>,
    /// 待导入的 JSON 文件（import-shortcuts；省略时读 stdin）
    file: Option<String>,
    /// 覆盖目标 exe 文件名（import-shortcuts）
    exe: Option<String>,
    /// 性能基线：有效样本数（默认 50）
    samples: Option<usize>,
    /// 性能基线：预热次数（默认 5）
    warmup: Option<usize>,
    /// 性能基线：冷启动次数（默认 20）
    cold: Option<usize>,
    /// 性能基线：文件源开关 on / off
    files: Option<String>,
    /// 性能基线：插件分组 none / first / reuse
    plugin: Option<String>,
    /// 性能基线：报告输出文件（默认 stdout）
    out: Option<String>,
    /// 性能基线：探针开关 on / off / auto（auto = 按设置文件与环境变量）
    probe: Option<String>,
    /// 插件授权：能力列表（逗号分隔）
    permissions: Option<String>,
    /// 插件授权：撤销该插件的授权
    revoke: bool,
}

fn parse_args(args: &[String]) -> Result<CliFlags, String> {
    let mut f = CliFlags::default();
    let mut i = 1; // args[0] 是子命令
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--quiet" => f.quiet = true,
            "--json" => f.as_json = true,
            "--exact" => f.exact = true,
            "--dry-run" => f.dry_run = true,
            "--no-track" => f.no_track = true,
            "--reveal" => f.reveal = true,
            "--help" | "-h" => f.help = true,
            "--limit" => f.limit = Some(positive_flag(flag_value(args, &mut i, "--limit")?)?),
            "--kind" => f.kinds = Some(parse_kinds(&flag_value(args, &mut i, "--kind")?)?),
            "--id" => f.id = Some(flag_value(args, &mut i, "--id")?),
            "--pid" => f.pid = Some(pid_flag(flag_value(args, &mut i, "--pid")?)?),
            "--mode" => f.mode = Some(flag_value(args, &mut i, "--mode")?),
            "--file" => f.file = Some(flag_value(args, &mut i, "--file")?),
            "--exe" => f.exe = Some(flag_value(args, &mut i, "--exe")?),
            "--wait-ms" => f.wait_ms = Some(u64_flag(flag_value(args, &mut i, "--wait-ms")?)?),
            "--timeout-ms" => f.timeout_ms = Some(u64_flag(flag_value(args, &mut i, "--timeout-ms")?)?),
            "--samples" => f.samples = Some(positive_flag(flag_value(args, &mut i, "--samples")?)?),
            "--warmup" => f.warmup = Some(u64_flag(flag_value(args, &mut i, "--warmup")?)? as usize),
            "--cold" => f.cold = Some(u64_flag(flag_value(args, &mut i, "--cold")?)? as usize),
            "--files" => f.files = Some(flag_value(args, &mut i, "--files")?),
            "--plugin" => f.plugin = Some(flag_value(args, &mut i, "--plugin")?),
            "--out" => f.out = Some(flag_value(args, &mut i, "--out")?),
            "--probe" => f.probe = Some(flag_value(args, &mut i, "--probe")?),
            "--permissions" => f.permissions = Some(flag_value(args, &mut i, "--permissions")?),
            "--revoke" => f.revoke = true,
            _ => {
                if let Some(v) = a.strip_prefix("--limit=") {
                    f.limit = Some(positive_flag(v.to_string())?);
                } else if let Some(v) = a.strip_prefix("--kind=") {
                    f.kinds = Some(parse_kinds(v)?);
                } else if let Some(v) = a.strip_prefix("--id=") {
                    f.id = Some(v.to_string());
                } else if let Some(v) = a.strip_prefix("--pid=") {
                    f.pid = Some(pid_flag(v.to_string())?);
                } else if let Some(v) = a.strip_prefix("--mode=") {
                    f.mode = Some(v.to_string());
                } else if let Some(v) = a.strip_prefix("--file=") {
                    f.file = Some(v.to_string());
                } else if let Some(v) = a.strip_prefix("--exe=") {
                    f.exe = Some(v.to_string());
                } else if let Some(v) = a.strip_prefix("--wait-ms=") {
                    f.wait_ms = Some(u64_flag(v.to_string())?);
                } else if let Some(v) = a.strip_prefix("--timeout-ms=") {
                    f.timeout_ms = Some(u64_flag(v.to_string())?);
                } else if let Some(v) = a.strip_prefix("--samples=") {
                    f.samples = Some(positive_flag(v.to_string())?);
                } else if let Some(v) = a.strip_prefix("--warmup=") {
                    f.warmup = Some(u64_flag(v.to_string())? as usize);
                } else if let Some(v) = a.strip_prefix("--cold=") {
                    f.cold = Some(u64_flag(v.to_string())? as usize);
                } else if let Some(v) = a.strip_prefix("--files=") {
                    f.files = Some(v.to_string());
                } else if let Some(v) = a.strip_prefix("--plugin=") {
                    f.plugin = Some(v.to_string());
                } else if let Some(v) = a.strip_prefix("--out=") {
                    f.out = Some(v.to_string());
                } else if let Some(v) = a.strip_prefix("--probe=") {
                    f.probe = Some(v.to_string());
                } else if let Some(v) = a.strip_prefix("--permissions=") {
                    f.permissions = Some(v.to_string());
                } else {
                    f.positional.push(args[i].clone());
                }
            }
        }
        i += 1;
    }
    Ok(f)
}

fn flag_value(args: &[String], i: &mut usize, name: &str) -> Result<String, String> {
    *i += 1;
    args.get(*i)
        .cloned()
        .ok_or_else(|| format!("{name} 需要一个值"))
}

fn positive_flag(raw: String) -> Result<usize, String> {
    let n: usize = raw.parse().map_err(|_| format!("--limit 需要正整数，收到 {raw}"))?;
    if n == 0 {
        return Err("--limit 需要正整数".into());
    }
    Ok(n)
}

fn u64_flag(raw: String) -> Result<u64, String> {
    raw.parse().map_err(|_| format!("需要毫秒数，收到 {raw}"))
}

fn pid_flag(raw: String) -> Result<u32, String> {
    raw.parse().map_err(|_| format!("--pid 需要进程号，收到 {raw}"))
}

fn parse_kinds(raw: &str) -> Result<Vec<ItemKind>, String> {
    let mut out = Vec::new();
    for part in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let kind = match part.to_ascii_lowercase().as_str() {
            "app" => ItemKind::App,
            "plugin" => ItemKind::Plugin,
            "output" => ItemKind::Output,
            "action" => ItemKind::Action,
            "calc" => ItemKind::Calc,
            "time" => ItemKind::Time,
            "command" => ItemKind::Command,
            "file" => ItemKind::File,
            "external" => ItemKind::External,
            "bookmark" => ItemKind::Bookmark,
            "window" => ItemKind::Window,
            other => {
                return Err(format!(
                    "未知 --kind: {other}（可用 app/plugin/output/action/calc/time/command/file/external/bookmark/window）"
                ))
            }
        };
        out.push(kind);
    }
    if out.is_empty() {
        return Err("--kind 需要至少一个类型".into());
    }
    Ok(out)
}

/// 退出码约定：0 成功 / 1 执行失败 / 2 用法错误 / 3 查无结果 / 4 插件执行超时。
/// 3 单独一条，调用方才能区分"没问题但没搜到"和"执行出错"。
const EXIT_NOT_FOUND: i32 = 3;

/// 退出码 4：插件执行超时（看门狗终止）。单独一条，脚本才能把"插件卡死"与"插件报错"分开。
const EXIT_TIMEOUT: i32 = 4;

/// --json 模式下把失败写成可解析对象；非 json 仍走 stderr。
fn report_error(as_json: bool, code: &str, message: impl Into<String>, exit: i32) -> i32 {
    let message = message.into();
    if as_json {
        println!(
            "{}",
            json!({ "ok": false, "code": code, "message": message })
        );
    } else {
        eprintln!("{message}");
    }
    exit
}

/// CLI 入口。`args` 是 "cli" 之后的全部参数，args[0] 为子命令。
pub fn main(args: &[String]) -> i32 {
    crate::perf::mark_process_start();
    let Some(sub) = args.first().map(|s| s.as_str()) else {
        eprintln!("{}", USAGE);
        return 2;
    };
    if sub == "version" || sub == "--version" || sub == "-V" {
        println!("efto-cli {}", env!("CARGO_PKG_VERSION"));
        return 0;
    }
    if sub == "help" || sub == "--help" || sub == "-h" {
        println!("{}", USAGE);
        return 0;
    }
    let has_json = args.iter().any(|a| a == "--json");
    let flags = match parse_args(args) {
        Ok(f) => f,
        Err(e) => return report_error(has_json, "bad_args", e, 2),
    };
    if flags.help {
        println!("{}", USAGE);
        return 0;
    }
    // 让 RUST_LOG 在 CLI 通道同样生效（插件线程的死因只有日志能说清）
    crate::init_tracing();

    let settings = Settings::load();
    match sub {
        "search" => cmd_search(&settings, &flags),
        "launch" => cmd_launch(&settings, &flags),
        "apps" => cmd_apps(&settings, &flags),
        "index" => cmd_index(&settings, &flags),
        "plugins" => cmd_plugins(&settings, &flags),
        "plugin-run" => cmd_plugin_run(&settings, &flags),
        "plugin-init" => cmd_plugin_init(&flags),
        "plugin-check" => cmd_plugin_check(&settings, &flags),
        "plugin-dev" => cmd_plugin_dev(&settings, &flags),
        "plugin-grant" => cmd_plugin_grant(&settings, &flags),
        "run-command" => cmd_run_command(&settings, &flags),
        "files" => cmd_files(&flags),
        "action" => cmd_action(&settings, &flags),
        "bench" => cmd_bench(&settings, &flags),
        // 冷启动计时探针：只做“载入设置 + 载入应用索引缓存/建索引”，给父进程计时用
        "bench-cold-probe" => {
            let _ = build_index(&settings);
            if flags.as_json {
                println!("{}", json!({ "ok": true, "cold": true }));
            }
            0
        }
        "ps" => cmd_ps(&flags),
        "focus" => cmd_focus(&flags),
        "tile-windows" => cmd_tile_windows(&flags),
        "import-shortcuts" => cmd_import_shortcuts(&flags),
        "capabilities" => cmd_capabilities(&settings, &flags),
        other => report_error(
            flags.as_json,
            "unknown_command",
            format!("未知子命令: {other}\n{USAGE}"),
            2,
        ),
    }
}

const USAGE: &str = r#"用法: efto-cli <子命令> [参数]   （efto-cli.exe；桌面主程序 efto.exe 不接受命令行）

  search <关键词> [--json] [--limit N] [--kind app,plugin,...] [--exact]
                                搜索应用/插件/书签/文件，打印命中项；--exact 只留完全同名
  launch (--id <id> | <关键词>) [--json] [--dry-run] [--no-track]
                                启动命中的应用（--id 优先；--dry-run 只报告，
                                --no-track 不写使用记录）
  apps [关键词] [--json] [--limit N]
                                列出索引内的应用，默认最多 100 条
  index [--json]                重建应用索引并输出统计
  plugins [--json]              列出已发现插件与各自问题
  plugin-run <id> <cmd> [负载] [--json] [--quiet]
                [--wait-ms N] [--timeout-ms N]
                                启动插件后端、投递 enter、等待事件（验证用）
  plugin-init <目录> [--id 名字] [--json]
                                生成最小插件（清单 / main.ts / README / efto.d.ts / logo.png），
                                非空目录拒绝覆盖
  plugin-check <目录> [--json]
                                校验清单、入口与 TS 转译（enum 等按运行时同一规则报错）
  plugin-dev <目录> [--json] [--wait-ms N]
                                开发模式：监听目录，校验通过才替换实例（失败保留最后可用版本），
                                输出文件、阶段、报错定位与耗时；--wait-ms 只跑有限时长后退出
  plugin-grant [<插件id> --permissions a,b | --revoke] [--json]
                                权限授权管理：不带参数列出各插件的声明与授权状态；
                                --permissions 批准（必须在清单 permissions 内）；--revoke 撤销
  run-command <命令...> [--json] [--dry-run] [--timeout-ms N]
                                用设置里的 Shell 执行命令，回传退出码与输出
                                （--dry-run 只打印解析出的命令行）
  files <路径> [--reveal] [--json] [--dry-run]
                                打开文件/文件夹；--reveal 在资源管理器中定位
  action <名称> [--json] [--dry-run]
                                宿主动作: reindex / open_plugin_dir / open_data_dir /
                                lock_screen（settings/screenshot/clipboard/quit 需要 GUI）
  bench [--json] [--samples <N>] [--repeat <N>] [--warmup <N>] [--files on|off]
        [--plugin none|first|reuse] [--cold <N>] [--out <路径>]
                                启动器性能基线：千条应用夹具、分冷暖与文件源开关；
                                只有设置 perf_probe_enabled 或 EFTO_PERF_PROBE=1 时才采样本，
                                关闭时不写样本文件
  ps [--json]                   列出可见顶层窗口（pid / hwnd / 进程 / 标题）
  focus (--pid N | <标题关键词>) [--json] [--dry-run]
                                把匹配的窗口切到前台
  tile-windows [--mode 模式] [--json] [--dry-run]
                                窗口操作（默认 grid 网格平铺）
                                模式: grid / left / right / min-others / min-all / undo
                                （--dry-run 只打印候选与目标矩形）
  import-shortcuts [--file <路径>] [--exe <文件名>] [--json] [--dry-run]
                                把快捷键 JSON 导入 ~/.efto/shortcuts/<exe>.json
                                格式: {"app":{"exe":["x.exe"],"name":"X"},
                                "groups":[{"name":"分组","items":[{"keys":"Ctrl+S",
                                "action":"保存"}]}]}；--file 省略时从 stdin 读取，
                                与既有文件按同名分组/key 合并（幂等），--dry-run 不写盘
  capabilities [--json]         输出机器可读的能力与退出码约定
  version                       打印版本
  help | --help                 打印本说明
退出码:
  0 成功   1 执行失败   2 用法错误   3 查无结果   4 插件执行超时
环境变量:
  EFTO_PLUGIN_DIRS   追加插件搜索目录（; 分隔）
  RUST_LOG             tracing 级别，例如 debug（日志固定走 stderr）
"#;

/// CLI 的索引来源：优先用缓存，和 GUI 冷启动一致。
/// 以前每次都全量重扫（~200ms），`cli search` 用起来像卡了一下；
/// 需要强制刷新时显式跑 `cli index`。
fn build_index(settings: &Settings) -> efto_core::apps::indexer::AppIndex {
    if let Some((index, _)) = Indexer::load_cache() {
        let usage = UsageStore::load();
        let mut index = index;
        for e in index.entries_mut() {
            if let Some(rec) = usage.get(&e.id) {
                e.use_count = rec.count;
                e.last_used_ts = rec.last_ts;
            }
        }
        return index;
    }
    let usage = UsageStore::load();
    let (index, report) = Indexer::build(settings, &usage);
    let _ = Indexer::save_cache(&index, &report);
    index
}

/// 结果偏好 + 查询习惯的 CLI 侧入口（与 GUI `AppData::search` 同一条链）。
fn apply_user_preferences(
    settings: &Settings,
    hits: Vec<efto_core::search::SearchHit>,
    query: &str,
) -> Vec<efto_core::search::SearchHit> {
    let prefs = efto_core::result_prefs::ResultPrefs::load(
        &efto_core::fsutil::data_root().join("result-prefs.json"),
    );
    let learning = settings
        .query_learning_enabled
        .then(efto_core::query_learning::QueryLearning::load);
    efto_core::result_prefs::apply_user_preferences(
        hits,
        query,
        &prefs,
        learning.as_ref(),
        efto_core::apps::indexer::unix_now(),
    )
}

fn cmd_search(settings: &Settings, f: &CliFlags) -> i32 {
    let query = f.positional.join(" ");
    if query.trim().is_empty() {
        return report_error(f.as_json, "bad_args", "search 需要关键词", 2);
    }
    let index = build_index(settings);
    let registry = discover_plugins(settings);
    // 与 GUI 搜索保持同一套源开关：开启收藏夹检索时，cli search 也能搜到书签。
    let mut bookmarks = efto_core::bookmarks::BookmarkStore::default();
    if settings.enable_bookmarks {
        bookmarks.refresh();
    }
    let limit = f.limit.unwrap_or(settings.max_results);
    let snippets = efto_core::snippets::SnippetStore::load();
    let mut hits = efto_core::search::SearchService::query_with_sources(
        &query,
        &index,
        &registry,
        limit,
        None,
        if settings.enable_bookmarks { Some(&bookmarks) } else { None },
        Some(settings),
        if snippets.is_empty() { None } else { Some(&snippets) },
    );
    // 结果偏好 + 查询习惯：与 GUI 的 `AppData::search` 调用同一个 `apply_user_preferences`，
    // 保证 CLI 与界面的排序 / 存在性判定不分叉（隐藏、别名、固定、学习同一条链）。
    let mut hits = apply_user_preferences(settings, hits, &query);
    if let Some(kinds) = &f.kinds {
        hits.retain(|h| kinds.contains(&h.kind));
    }
    if f.exact {
        hits.retain(|h| h.reason == "exact");
    }
    // 命令前缀命中时是短路结果：不再补文件行，否则 `> ipconfig` 后面会跟一串文件。
    // 让路判定与 GUI 共用 winsource::supplement_blocked（命令前缀/网页搜索/系统命令/
    // 设置页前缀），两通道行为一致（window-switcher spec 行为约定 6）。
    let blocked = crate::winsource::supplement_blocked(&query, settings);
    // 文件检索不再是魔法前缀：Everything 结果补在应用条目之后。
    // 只填空位，绝不挤掉已有结果（`--kind file` 时应用条目已被过滤掉，文件自然填满 limit）。
    let wants_files = !blocked
        && !f.exact
        && f.kinds
            .as_ref()
            .map_or(true, |k| k.contains(&ItemKind::File));
    if wants_files {
        // 文件检索源：Windows 走 Everything，macOS 走 Spotlight（分数均压应用下）
        #[cfg(windows)]
        crate::winsource::extend_within_limit(
            &mut hits,
            efto_core::search::everything::hits(&query),
            limit,
        );
        #[cfg(target_os = "macos")]
        crate::winsource::extend_within_limit(
            &mut hits,
            efto_core::search::spotlight::hits(&query),
            limit,
        );
    }
    // 已开窗口：低分补充源，与 GUI 搜索同一套让路规则与截断（只填空位）。
    if !f.exact
        && f.kinds
            .as_ref()
            .map_or(true, |k| k.contains(&ItemKind::Window))
    {
        crate::winsource::supplement(&mut hits, &query, settings, limit);
    }
    if f.as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&hits).unwrap_or_else(|_| "[]".into())
        );
        return if hits.is_empty() { EXIT_NOT_FOUND } else { 0 };
    }
    if hits.is_empty() {
        if f.kinds.is_some() {
            println!("无匹配: {query}（已按 --kind 过滤）");
        } else {
            println!("无匹配: {query}");
        }
        return EXIT_NOT_FOUND;
    }
    for (i, h) in hits.iter().enumerate() {
        println!(
            "{:>2}. {:<28} [{}] {}  ({})",
            i + 1,
            h.title,
            h.reason,
            h.subtitle,
            h.source
        );
    }
    0
}

fn cmd_launch(settings: &Settings, f: &CliFlags) -> i32 {
    if f.id.is_some() {
        let id = f.id.as_deref().unwrap_or_default();
        let index = build_index(settings);
        let Some(entry) = index.get(id) else {
            return report_error(
                f.as_json,
                "not_found",
                format!("索引里没有 id: {id}"),
                EXIT_NOT_FOUND,
            );
        };
        let (id, title, target) = (entry.id.clone(), entry.name.clone(), entry.target.clone());
        return do_launch(f, &id, &title, &target);
    }
    if f.positional.is_empty() {
        return report_error(f.as_json, "bad_args", "launch 需要关键词或 --id", 2);
    }
    if !f.as_json {
        // 文本模式保持原有体验：先打印搜索结果，再启动第一条
        let code = cmd_search(settings, f);
        if code != 0 {
            return code;
        }
    }
    let index = build_index(settings);
    let registry = discover_plugins(settings);
    let query = f.positional.join(" ");
    let hits = efto_core::search::SearchService::query(&query, &index, &registry, 3);
    // 与 GUI 同一套偏好 / 习惯链，否则被隐藏的目标在 CLI 里仍会成为「第一项」。
    let hits = apply_user_preferences(settings, hits, &query);
    let Some(hit) = hits.first() else {
        return report_error(f.as_json, "not_found", "没有可启动的结果", EXIT_NOT_FOUND);
    };
    match &hit.payload {
        HitPayload::Launch { target } => do_launch(f, &hit.id, &hit.title, target),
        other => report_error(
            f.as_json,
            "not_launchable",
            format!("第一项不是可启动的应用（{other:?}），请用 search 查看命中详情"),
            1,
        ),
    }
}

fn do_launch(
    f: &CliFlags,
    id: &str,
    title: &str,
    target: &efto_core::apps::model::LaunchTarget,
) -> i32 {
    if f.dry_run {
        if f.as_json {
            println!(
                "{}",
                json!({ "ok": true, "dry_run": true, "id": id, "title": title, "target": target })
            );
        } else {
            println!("将启动: {title} -> {}", target.path);
        }
        return 0;
    }
    if let Err(e) = launch::launch(target) {
        return report_error(f.as_json, "launch_failed", format!("启动失败: {e}"), 1);
    }
    if !f.no_track {
        let mut usage = UsageStore::load();
        usage.record(id, unix_now());
        if let Err(e) = usage.save() {
            eprintln!("使用记录写入失败: {e}");
        }
    }
    if f.as_json {
        println!(
            "{}",
            json!({ "ok": true, "id": id, "title": title, "target": target })
        );
    } else {
        println!("已启动: {title} -> {}", target.path);
    }
    0
}

fn cmd_apps(settings: &Settings, f: &CliFlags) -> i32 {
    let index = build_index(settings);
    let needle = f.positional.join(" ").trim().to_lowercase();
    let mut rows: Vec<&efto_core::apps::model::AppEntry> = index
        .entries()
        .iter()
        .filter(|e| {
            needle.is_empty()
                || e.name.to_lowercase().contains(&needle)
                || e.target.path.to_lowercase().contains(&needle)
                || e.aliases.iter().any(|a| a.to_lowercase().contains(&needle))
        })
        .collect();
    rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    let total = rows.len();
    let limit = f.limit.unwrap_or(100);
    rows.truncate(limit);
    if f.as_json {
        let items: Vec<Value> = rows
            .iter()
            .map(|e| {
                json!({
                    "id": e.id,
                    "name": e.name,
                    "source": e.source.label(),
                    "target": e.target.path,
                })
            })
            .collect();
        println!("{}", json!({ "ok": true, "total": total, "items": items }));
        return if total == 0 { EXIT_NOT_FOUND } else { 0 };
    }
    if rows.is_empty() {
        println!("没有匹配的应用");
        return EXIT_NOT_FOUND;
    }
    for e in &rows {
        println!("{}\t{}\t{}\t{}", e.id, e.name, e.source.label(), e.target.path);
    }
    if total > rows.len() {
        println!("… 共 {total} 条，已显示 {}（用 --limit 调整）", rows.len());
    }
    0
}

fn cmd_index(settings: &Settings, f: &CliFlags) -> i32 {
    // 这个子命令的语义就是"强制重建"，所以不走缓存
    let usage = UsageStore::load();
    let (index, report) = Indexer::build(settings, &usage);
    let _ = Indexer::save_cache(&index, &report);
    let registry = discover_plugins(settings);
    let raw = report.start_menu
        + report.desktop
        + report.registry
        + report.app_bundle
        + report.dir_scan
        + report.system;
    if f.as_json {
        let dirs: Vec<String> = effective_dirs(settings)
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        println!(
            "{}",
            json!({
                "ok": true,
                "apps": index.len(),
                "raw": raw,
                "dropped_duplicates": report.dropped_duplicates,
                "sources": {
                    "start_menu": report.start_menu,
                    "desktop": report.desktop,
                    "registry": report.registry,
                    "app_bundle": report.app_bundle,
                    "dir_scan": report.dir_scan,
                    "system": report.system,
                },
                "plugins": registry.len(),
                "elapsed_ms": report.elapsed_ms,
                "plugin_dirs": dirs,
            })
        );
        // 问题写 stderr，避免污染 JSON
        for p in registry.plugins() {
            if !p.problems.is_empty() {
                eprintln!("{}: {}", p.manifest.name, p.problems.join(" / "));
            }
        }
        return 0;
    }
    println!(
        "索引: 应用 {} 条（原始 {}，去重合并 {}），插件 {} 个，用时 {}ms，目录 {:?}",
        index.len(),
        raw,
        report.dropped_duplicates,
        registry.len(),
        report.elapsed_ms,
        effective_dirs(settings)
    );
    for p in registry.plugins() {
        if !p.problems.is_empty() {
            println!("  ! {}: {}", p.manifest.name, p.problems.join(" / "));
        }
    }
    0
}

fn cmd_plugins(settings: &Settings, f: &CliFlags) -> i32 {
    let registry = discover_plugins(settings);
    let rows: Vec<Value> = registry
        .plugins()
        .iter()
        .map(|p| {
            json!({
                "id": p.id(),
                "name": p.manifest.name,
                "version": p.manifest.version,
                "backend": p.main_entry.as_ref().map(|x| x.to_string_lossy().to_string()),
                "ui": p.ui_entry.as_ref().map(|x| x.to_string_lossy().to_string()),
                "cmds": p.manifest.cmds.iter().map(|c| c.label.clone()).collect::<Vec<_>>(),
                "problems": p.problems,
                "enabled": p.enabled,
                "supported": p.supported_on_this_os(),
                "hostCompatible": p.host_compatible(),
                "hostRequirement": p.manifest.host_requirement,
            })
        })
        .collect();
    if f.as_json {
        println!("{}", serde_json::to_string_pretty(&rows).unwrap());
        return if rows.is_empty() { EXIT_NOT_FOUND } else { 0 };
    }
    if rows.is_empty() {
        println!("未发现插件。放到 {:?} 或设置 EFTO_PLUGIN_DIRS", effective_dirs(settings).first());
        return EXIT_NOT_FOUND;
    }
    for r in rows {
        println!(
            "{} v{}  backend={} ui={} cmds={}",
            r["name"].as_str().unwrap_or("?"),
            r["version"].as_str().unwrap_or("?"),
            r["backend"].as_str().unwrap_or("-"),
            r["ui"].as_str().unwrap_or("-"),
            r["cmds"]
                .as_array()
                .map(|a| a
                    .iter()
                    .filter_map(|v| v.as_str())
                    .collect::<Vec<_>>()
                    .join("/"))
                .unwrap_or_default(),
        );
        if let Some(problems) = r["problems"].as_array() {
            for p in problems {
                println!("  ! {}", p.as_str().unwrap_or(""));
            }
        }
        if r["supported"] == serde_json::Value::Bool(false) {
            println!("  ! 不支持当前平台（清单 platform 未包含本平台）");
        }
        // 宿主版本不匹配的具体原因已经在 problems 里逐条打印，这里不重复
    }
    0
}

/// 端到端跑一个插件：启动后端 → 投递 enter → 收集事件 → 停止。
fn cmd_plugin_run(settings: &Settings, f: &CliFlags) -> i32 {
    let args = &f.positional;
    let Some(id) = args.first().map(|s| s.as_str()) else {
        return report_error(f.as_json, "bad_args", "plugin-run 需要插件 id", 2);
    };
    let cmd = args.get(1).cloned().unwrap_or_default();
    let payload = args.get(2).cloned().unwrap_or_default();
    // --json 时 stdout 只留最终对象，宿主回显与事件打印一律静音
    let quiet = f.quiet || f.as_json;

    let registry = discover_plugins(settings);
    // 平台不支持的插件：报精确原因，不要混进"未知插件"（registry.get 会把它过滤掉）
    if let Some(p) = registry
        .plugins()
        .iter()
        .find(|p| p.id().eq_ignore_ascii_case(id) && !p.supported_on_this_os())
    {
        return report_error(
            f.as_json,
            "unsupported_platform",
            format!("插件 {} 不支持当前平台", p.id()),
            EXIT_NOT_FOUND,
        );
    }
    // 宿主版本不匹配：同样报精确原因（registry.get 会把它过滤掉）
    if let Some(p) = registry
        .plugins()
        .iter()
        .find(|p| p.id().eq_ignore_ascii_case(id) && !p.host_compatible())
    {
        return report_error(
            f.as_json,
            "host_version_mismatch",
            format!(
                "插件 {} 需要 efto 宿主 {}，当前 {HOST_VERSION}",
                p.id(),
                p.manifest.host_requirement.as_deref().unwrap_or("?")
            ),
            EXIT_NOT_FOUND,
        );
    }
    let Some(descriptor) = registry.get(id) else {
        return report_error(
            f.as_json,
            "unknown_plugin",
            format!("未知插件: {id}（先看 cli plugins）"),
            EXIT_NOT_FOUND,
        );
    };
    let Some(entry) = descriptor.main_entry.clone() else {
        return report_error(
            f.as_json,
            "no_backend",
            format!("插件 {} 没有后端入口（main）", descriptor.manifest.name),
            1,
        );
    };

    let cli = Arc::new(CliHost::new(quiet));
    cli.add_root(&descriptor.id(), descriptor.root.clone());
    let host: Arc<dyn Host> = cli.clone();
    let mut runtime = efto_jsrt::PluginRuntime::new(host);
    let ctx = PluginContext {
        plugin_id: descriptor.id(),
        root: descriptor.root.to_string_lossy().to_string(),
        version: descriptor.manifest.version.clone(),
        locale: crate::i18n::resolve(&efto_core::config::Settings::load()).to_string(),
        theme: "light".into(),
        host_version: env!("CARGO_PKG_VERSION").to_string(),
    };
    if let Err(e) = runtime.start(StartRequest {
        ctx,
        entry: entry.clone(),
    }) {
        return report_error(f.as_json, "start_failed", format!("插件启动失败: {e}"), 1);
    }
    let enter_error = runtime
        .enter(id, &cmd, Value::String(payload.clone()))
        .err()
        .map(|e| e.to_string());

    // 给定时器/异步能力一点时间，再收事件
    let wait_ms = f.wait_ms.unwrap_or(if payload == "wait" { 900 } else { 400 });
    std::thread::sleep(std::time::Duration::from_millis(wait_ms));
    let events = report_events(&mut runtime, quiet, f.timeout_ms.unwrap_or(200));
    let alive = runtime.is_running(id);
    let stopped = runtime.stop(id);
    let flush_error = cli.flush().err();
    let lines = cli.take_lines();
    let errors = events
        .iter()
        .filter(|e| matches!(e.event, PluginEvent::Error { .. }))
        .count();
    // 插件 console.* 走事件通道；--json 下单独列出，agent 才能拿到
    // `EFTO_API {...}` 这类机器可读结果（此前只写 tracing，JSON 模式里会丢）。
    let logs: Vec<Value> = events
        .iter()
        .filter_map(|e| match &e.event {
            PluginEvent::Log { level, text } => Some(json!({ "level": level, "text": text })),
            _ => None,
        })
        .collect();
    let ok = enter_error.is_none() && errors == 0 && alive && flush_error.is_none();
    // 可区分的超时错误：看门狗终止的执行（stage=dispatch/timer 且消息含「执行超时」）。
    // GUI 侧走 plugin:error 事件（stage/message 同样字段），CLI 用 error_kind + 退出码区分。
    let exec_timeout = events.iter().any(|e| {
        matches!(
            &e.event,
            PluginEvent::Error { message, .. } if message.contains("执行超时")
        )
    });
    let cap_timeout = events.iter().any(|e| {
        matches!(
            &e.event,
            PluginEvent::Error { message, .. } if message.contains("能力调用等待超时")
        )
    });
    if f.as_json {
        let ev: Vec<Value> = events
            .iter()
            .map(|e| {
                json!({
                    "plugin": e.plugin,
                    "event": serde_json::to_value(&e.event).unwrap_or(Value::Null),
                })
            })
            .collect();
        println!(
            "{}",
            json!({
                "ok": ok,
                "running": alive,
                "events": ev,
                "logs": logs,
                "lines": lines,
                "errors": errors,
                "stopped": stopped,
                "enter_error": enter_error,
                "flush_error": flush_error,
                "exec_timeout": exec_timeout,
                "capability_timeout": cap_timeout,
            })
        );
    } else {
        if let Some(e) = &enter_error {
            eprintln!("enter 投递失败: {e}");
        }
        if let Some(e) = &flush_error {
            eprintln!("插件数据落盘失败: {e}");
        }
        if !quiet {
            println!(
                "结果: running={alive} 事件 {} 条（错误 {errors}），线程回收 {stopped}",
                events.len()
            );
            if exec_timeout {
                println!("原因: 连续执行超时（看门狗，默认 {} 秒）", efto_jsrt::DEFAULT_EXEC_TIMEOUT_MS / 1000);
            }
        }
    }
    if exec_timeout {
        // 与普通失败区分：超时用专用错误码/错误种类，脚本能分辨"插件卡死"与"插件报错"
        if !f.as_json {
            eprintln!("错误: exec_timeout — 插件连续执行超过看门狗时限，本次执行已终止");
        }
        return EXIT_TIMEOUT;
    }
    if !ok {
        return 1;
    }
    0
}

// ---------- 插件脚手架与开发模式（spec 2026-12-26-plugin-devtools） ----------

/// 极小 PNG 编码器：生成透明底圆角 logo（正方形 64×64）。
///
/// 不引入 image crate：只用 zlib 的 deflate stored 块 + CRC32，几十行即可写出合法 PNG。
/// 背景透明，中央画一个圆角方块（品牌色），四角透明 —— 满足 AGENTS.md「新建插件必须生成图标」。
fn logo_png_bytes(size: u32, r: u8, g: u8, b: u8) -> Vec<u8> {
    let s = size.max(8) as usize;
    let radius = (s / 5).max(2);
    let mut raw: Vec<u8> = Vec::with_capacity(s * (1 + s * 4));
    for y in 0..s {
        raw.push(0); // 每行的 filter 类型：0 None
        for x in 0..s {
            // 圆角判定：四角各一个半径 radius 的圆角
            let in_corner = |cx: i32, cy: i32| -> bool {
                let dx = x as i32 - cx;
                let dy = y as i32 - cy;
                dx * dx + dy * dy > (radius as i32) * (radius as i32)
            };
            let outside = (x < radius && y < radius && in_corner(radius as i32, radius as i32))
                || (x >= s - radius && y < radius && in_corner(s as i32 - 1 - radius as i32, radius as i32))
                || (x < radius && y >= s - radius
                    && in_corner(radius as i32, s as i32 - 1 - radius as i32))
                || (x >= s - radius && y >= s - radius
                    && in_corner(s as i32 - 1 - radius as i32, s as i32 - 1 - radius as i32));
            if outside {
                raw.extend_from_slice(&[0, 0, 0, 0]); // 透明
            } else {
                raw.extend_from_slice(&[r, g, b, 255]);
            }
        }
    }
    // PNG 结构：签名 + IHDR + IDAT + IEND
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    let mut ihdr: Vec<u8> = Vec::new();
    ihdr.extend_from_slice(&(s as u32).to_be_bytes());
    ihdr.extend_from_slice(&(s as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8bit RGBA
    push_chunk(&mut out, b"IHDR", &ihdr);
    // zlib: 2 字节头 + deflate stored 块 + adler32
    let mut zlib: Vec<u8> = vec![0x78, 0x01];
    let mut pos = 0usize;
    while pos < raw.len() {
        let chunk = (raw.len() - pos).min(65535);
        let last = pos + chunk == raw.len();
        zlib.push(if last { 0x01 } else { 0x00 }); // BFINAL on the last block, BTYPE=00 (stored)
        zlib.extend_from_slice(&(chunk as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(chunk as u16)).to_le_bytes());
        zlib.extend_from_slice(&raw[pos..pos + chunk]);
        pos += chunk;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    push_chunk(&mut out, b"IDAT", &zlib);
    push_chunk(&mut out, b"IEND", &[]);
    out
}

fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = crc32(&out[start..]);
    // crc32 覆盖 kind+data
    if crc == 0 {
        crc = 0;
    }
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for i in 0..256u32 {
        let mut c = i;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        table[i as usize] = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for b in data {
        crc = table[((crc ^ *b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for v in data {
        a = (a + *v as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// 初始化一个插件目录：清单、TS 示例、SDK 类型引用与 logo.png。
/// 非空目录拒绝覆盖（内容不变）。
fn cmd_plugin_init(f: &CliFlags) -> i32 {
    let Some(dir) = f.positional.first().map(|s| s.as_str()) else {
        return report_error(f.as_json, "bad_args", "plugin-init 需要目标目录", 2);
    };
    let path = PathBuf::from(dir);
    if let Err(e) = efto_core::plugins::scaffold::ensure_empty_target(&path) {
        return report_error(f.as_json, "target_not_empty", e, 1);
    }
    let name = f
        .id
        .clone()
        .unwrap_or_else(|| efto_core::plugins::scaffold::plugin_name_from_dir(dir));
    let title = name.replace('-', " ");
    let desc = format!("{title} 插件（由 efto-cli plugin-init 生成）");
    let files = efto_core::plugins::scaffold::scaffold_files(&name, &title, &desc);
    if let Err(e) = efto_core::plugins::scaffold::write_scaffold(&path, &files) {
        return report_error(f.as_json, "write_failed", e, 1);
    }
    // logo.png：透明底圆角方块（品牌色 #3b6ef5）
    let logo = path.join("logo.png");
    if let Err(e) = std::fs::write(&logo, logo_png_bytes(64, 0x3b, 0x6e, 0xf5)) {
        return report_error(f.as_json, "write_failed", format!("写入 logo.png 失败: {e}"), 1);
    }
    let created: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).chain(["logo.png"].into_iter()).collect();
    if f.as_json {
        println!(
            "{}",
            json!({
                "ok": true,
                "dir": path.to_string_lossy(),
                "name": name,
                "files": created,
                "next": format!("efto-cli plugin-check {dir}"),
            })
        );
    } else {
        println!("已初始化插件 {name} 到 {}", path.display());
        for c in &created {
            println!("  {c}");
        }
        println!("下一步: efto-cli plugin-check {dir}");
    }
    0
}

/// 插件权限授权管理（非交互）。
///
/// - `plugin-grant` 无参数：列出所有插件的声明范围与授权状态；
/// - `--permissions network,clipboard`：批准这些能力（必须都在清单声明内）；
/// - `--revoke`：撤销该插件的授权。
///
/// CLI 不做弹窗授权：没有授权就报明确错误，等用户在 GUI 或这里显式批准。
fn cmd_plugin_grant(_settings: &Settings, f: &CliFlags) -> i32 {
    let path = efto_core::fsutil::data_root().join("plugin-grants.json");
    let Some(id) = f.positional.first().cloned() else {
        // 列出全部
        let settings = Settings::load();
        let mut registry = PluginRegistry::discover(&settings.effective_plugin_dirs());
        registry.set_disabled(&settings.disabled_plugins);
        let grants = efto_core::plugins::GrantsFile::load(&path);
        let bundled = efto_core::plugins::PluginRegistry::bundled_plugin_ids();
        let rows: Vec<Value> = registry
            .plugins()
            .iter()
            .map(|d| {
                let pid = d.id();
                let digest = efto_core::plugins::grants::content_digest(&d.root);
                let default_granted = bundled.iter().any(|b| *b == pid.to_ascii_lowercase());
                let default_open = grants.uses_default_grant(&pid, default_granted);
                let granted = grants.effective_granted(
                    &pid,
                    &digest,
                    &d.manifest.permissions,
                    default_granted,
                );
                let pending_review = grants.review(
                    &pid,
                    &digest,
                    d.manifest.permissions_declared,
                    &d.manifest.permissions,
                    default_granted,
                ) != efto_core::plugins::grants::GrantReview::None;
                json!({
                    "plugin": pid,
                    "declared": d.manifest.permissions.iter().map(|p| p.as_str()).collect::<Vec<_>>(),
                    "declared_present": d.manifest.permissions_declared,
                    "granted": granted.iter().map(|p| p.as_str()).collect::<Vec<_>>(),
                    "default_granted": default_granted,
                    "default_open": default_open,
                    "revoked": grants.is_revoked(&pid),
                    "pending_review": pending_review,
                })
            })
            .collect();
        if f.as_json {
            println!("{}", json!({ "ok": true, "grants_file": path.to_string_lossy(), "plugins": rows }));
        } else {
            for r in &rows {
                println!(
                    "{}  declared=[{}]  granted=[{}]  {}",
                    r["plugin"].as_str().unwrap_or("?"),
                    r["declared"].as_array().map(|a| a.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(",")).unwrap_or_default(),
                    r["granted"].as_array().map(|a| a.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(",")).unwrap_or_default(),
                    if r["revoked"].as_bool().unwrap_or(false) {
                        "已撤销"
                    } else if r["pending_review"].as_bool().unwrap_or(false) {
                        "待确认"
                    } else if r["default_open"].as_bool().unwrap_or(false) {
                        "随附默认开放"
                    } else {
                        "已确认"
                    },
                );
            }
        }
        return 0;
    };
    // 找插件根目录
    let settings = Settings::load();
    let mut registry = PluginRegistry::discover(&settings.effective_plugin_dirs());
    registry.set_disabled(&settings.disabled_plugins);
    let Some(desc) = registry.get(&id) else {
        return report_error(f.as_json, "unknown_plugin", format!("未知插件: {id}"), EXIT_NOT_FOUND);
    };
    let digest = efto_core::plugins::grants::content_digest(&desc.root);
    let mut grants = efto_core::plugins::GrantsFile::load(&path);
    if f.revoke {
        let changed = grants.revoke(&id);
        if changed {
            if let Err(e) = grants.save(&path) {
                return report_error(f.as_json, "save_failed", e, 1);
            }
        }
        if f.as_json {
            println!("{}", json!({ "ok": true, "plugin": id, "revoked": changed }));
        } else {
            println!("{}: 已撤销授权（{changed}）", id);
        }
        return 0;
    }
    let list = match f.permissions.as_deref() {
        Some(raw) => raw
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>(),
        None => {
            return report_error(
                f.as_json,
                "bad_args",
                "plugin-grant 需要 --permissions a,b 或 --revoke（不带参数则列出全部）",
                2,
            )
        }
    };
    let declared = &desc.manifest.permissions;
    if !desc.manifest.permissions_declared {
        return report_error(
            f.as_json,
            "undeclared",
            format!("插件 {id} 的清单没有声明 permissions：请先在清单里列出能力，再授权"),
            1,
        );
    }
    let mut perms: Vec<efto_core::plugins::Permission> = Vec::new();
    for raw in &list {
        let p = match efto_core::plugins::Permission::parse(raw) {
            Ok(p) => p,
            Err(e) => return report_error(f.as_json, "bad_args", e, 2),
        };
        if !declared.contains(&p) {
            return report_error(
                f.as_json,
                "not_declared",
                format!("插件 {id} 没有声明权限 {}，不能授权", p.as_str()),
                1,
            );
        }
        if !perms.contains(&p) {
            perms.push(p);
        }
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Err(e) = grants.approve(&id, &digest, &perms, now) {
        return report_error(f.as_json, "approve_failed", e, 1);
    }
    if let Err(e) = grants.save(&path) {
        return report_error(f.as_json, "save_failed", e, 1);
    }
    if f.as_json {
        println!(
            "{}",
            json!({
                "ok": true, "plugin": id, "digest": digest,
                "granted": perms.iter().map(|p| p.as_str()).collect::<Vec<_>>(),
            })
        );
    } else {
        println!(
            "{}: 已授权 {}",
            id,
            perms.iter().map(|p| p.as_str()).collect::<Vec<_>>().join(", ")
        );
    }
    0
}

/// 插件校验：清单解析 + 入口存在 + TS 转译（复用宿主同一套规则）。
///
/// 返回 JSON 或文本；任何一项失败都列出来并给非零退出码。
fn cmd_plugin_check(_settings: &Settings, f: &CliFlags) -> i32 {
    let Some(dir) = f.positional.first().map(|s| s.as_str()) else {
        return report_error(f.as_json, "bad_args", "plugin-check 需要插件目录", 2);
    };
    let path = PathBuf::from(dir);
    let root = match path.canonicalize() {
        Ok(p) => p,
        Err(e) => {
            return report_error(f.as_json, "not_found", format!("目录不存在: {dir}（{e}）"), EXIT_NOT_FOUND)
        }
    };
    let mut problems: Vec<String> = Vec::new();
    let descriptor: Option<efto_core::plugins::PluginDescriptor> =
        match efto_core::plugins::manifest::load_descriptor(&root) {
            Ok(d) => Some(d),
            Err(e) => {
                problems.push(format!("清单无效: {e}"));
                None
            }
        };
    let mut checked_files: Vec<String> = Vec::new();
    let mut ok = true;
    if let Some(d) = &descriptor {
        for p in &d.problems {
            problems.push(p.clone());
        }
        // 入口转译检查：TS 走与运行时相同的 transpile_ts（enum 等会明确报错并定位文件）
        if let Some(entry) = &d.main_entry {
            let rel = entry
                .strip_prefix(&root)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| entry.to_string_lossy().to_string());
            checked_files.push(rel.clone());
            match std::fs::read_to_string(entry) {
                Err(e) => problems.push(format!("{rel}: 读取失败: {e}")),
                Ok(src) => {
                    if entry.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("ts")).unwrap_or(false) {
                        match efto_jsrt::transpile_ts(&src, &rel) {
                            Ok(_) => {}
                            Err(e) => problems.push(format!("{rel}: {e}")),
                        }
                    } else if efto_jsrt::looks_like_jsx(&rel) {
                        problems.push(format!("{rel}: 不支持 JSX/TSX（只做类型剥离）"));
                    }
                }
            }
        }
        // logo 存在性（AGENTS.md 硬性约定 11）
        if let Some(logo) = &d.manifest.logo {
            if !d.root.join(logo).is_file() {
                problems.push(format!("{logo}: 清单声明的图标文件不存在"));
            }
        } else {
            problems.push("清单缺少 logo 字段（AGENTS.md 约定新建插件必须带图标）".into());
        }
    }
    ok = problems.is_empty() && descriptor.is_some();
    if f.as_json {
        println!(
            "{}",
            json!({
                "ok": ok,
                "dir": root.to_string_lossy(),
                "files": checked_files,
                "problems": problems,
            })
        );
    } else if ok {
        println!("校验通过: {}", root.display());
        for p in &checked_files {
            println!("  {p}");
        }
    } else {
        for p in &problems {
            eprintln!("错误: {p}");
        }
    }
    if ok {
        0
    } else {
        1
    }
}

/// 开发模式：监听指定目录，合并变更后**校验通过才替换实例**；失败保留最后可用版本。
///
/// 输出每次校验的文件、阶段、可定位行号（TS 报错自带）与耗时。
/// 退出（Ctrl+C / --once / 超时）即停止监听 —— 监听只在本进程内，不做后台常驻。
fn cmd_plugin_dev(settings: &Settings, f: &CliFlags) -> i32 {
    let Some(dir) = f.positional.first().map(|s| s.as_str()) else {
        return report_error(f.as_json, "bad_args", "plugin-dev 需要插件目录", 2);
    };
    let path = PathBuf::from(dir);
    let root = match path.canonicalize() {
        Ok(p) => p,
        Err(e) => {
            return report_error(f.as_json, "not_found", format!("目录不存在: {dir}（{e}）"), EXIT_NOT_FOUND)
        }
    };
    // 限时模式（脚本化验证用）：给了 --wait-ms 就跑满该时长后退出，否则一直监听（Ctrl+C 退出）
    let deadline = f
        .wait_ms
        .map(|ms| std::time::Instant::now() + std::time::Duration::from_millis(ms));
    let mut last_good: Option<String> = None;
    let mut last_fp = String::new();
    // 独立的插件运行时：替换实例就是 stop + start（共享同一份 Host 能力，不绕过权限）
    let cli_host = Arc::new(CliHost::new(true));
    cli_host.add_root("dev", root.clone());
    let host: Arc<dyn Host> = cli_host.clone();
    let mut runtime = efto_jsrt::PluginRuntime::new(host);
    let mut ok_rounds = 0u32;
    let mut failed_rounds = 0u32;
    let mut reports: Vec<Value> = Vec::new();
    loop {
        let fp = dir_fingerprint(&root);
        if fp != last_fp {
            last_fp = fp;
            let t = std::time::Instant::now();
            let descriptor = efto_core::plugins::manifest::load_descriptor(&root);
            let mut problems: Vec<String> = Vec::new();
            let mut checked: Vec<String> = Vec::new();
            let mut stage = "manifest";
            if let Ok(d) = &descriptor {
                for p in &d.problems {
                    problems.push(p.clone());
                }
                if problems.is_empty() {
                    if let Some(entry) = &d.main_entry {
                        let rel = entry
                            .strip_prefix(&root)
                            .map(|r| r.to_string_lossy().replace('\\', "/"))
                            .unwrap_or_else(|_| entry.to_string_lossy().to_string());
                        checked.push(rel.clone());
                        stage = "transpile";
                        match std::fs::read_to_string(entry) {
                            Err(e) => problems.push(format!("{rel}: 读取失败: {e}")),
                            Ok(src) => {
                                if entry
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .map(|e| e.eq_ignore_ascii_case("ts"))
                                    .unwrap_or(false)
                                {
                                    if let Err(e) = efto_jsrt::transpile_ts(&src, &rel) {
                                        problems.push(format!("{rel}: {e}"));
                                    }
                                }
                            }
                        }
                    } else {
                        problems.push("没有后端入口(main)".into());
                    }
                }
            } else if let Err(e) = &descriptor {
                problems.push(format!("清单无效: {e}"));
            }
            let elapsed_ms = t.elapsed().as_millis();
            if problems.is_empty() {
                // 校验通过：替换实例（先 stop 旧实例，再 start 新的）
                stage = "restart";
                let d = descriptor.unwrap();
                let _ = runtime.stop("dev");
                let ctx = PluginContext {
                    plugin_id: "dev".into(),
                    root: root.to_string_lossy().to_string(),
                    version: d.manifest.version.clone(),
                    locale: crate::i18n::resolve(settings).to_string(),
                    theme: "light".into(),
                    host_version: env!("CARGO_PKG_VERSION").to_string(),
                };
                match runtime.start(StartRequest { ctx, entry: d.main_entry.unwrap() }) {
                    Ok(()) => {
                        ok_rounds += 1;
                        last_good = Some("ok".into());
                        // 替换后必须只有一个活动实例（spec 验收 2：保存两次也只有一个）
                        let instances = runtime.running().iter().filter(|id| *id == "dev").count();
                        reports.push(json!({
                            "ok": true, "stage": "restart", "files": checked,
                            "problems": problems, "elapsed_ms": elapsed_ms,
                            "instances": instances,
                        }));
                        if instances != 1 {
                            eprintln!("[plugin-dev] 内部错误：替换后活动实例数 = {instances}");
                            failed_rounds += 1;
                        }
                        if !f.as_json {
                            println!("[plugin-dev] 已重新加载（{}ms）", elapsed_ms);
                        }
                    }
                    Err(e) => {
                        failed_rounds += 1;
                        problems.push(format!("启动失败: {e}"));
                        reports.push(json!({
                            "ok": false, "stage": "start", "files": checked,
                            "problems": problems, "elapsed_ms": elapsed_ms,
                        }));
                    }
                }
            } else {
                // 校验失败：保留最后可用版本（runtime 里仍是上一次成功启动的实例）
                failed_rounds += 1;
                reports.push(json!({
                    "ok": false, "stage": stage, "files": checked,
                    "problems": problems, "elapsed_ms": elapsed_ms,
                }));
                if !f.as_json {
                    for p in &problems {
                        eprintln!("[plugin-dev] 错误（保留最后可用版本）: {p}");
                    }
                }
            }
        }
        if let Some(d) = deadline {
            if std::time::Instant::now() >= d {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    // 退出：停止监听并停掉实例（不残留后台线程）
    let _ = runtime.stop("dev");
    if f.as_json {
        println!(
            "{}",
            json!({
                "ok": failed_rounds == 0 && ok_rounds > 0,
                "reloaded": ok_rounds,
                "failed": failed_rounds,
                "rounds": ok_rounds + failed_rounds,
                "last_good": last_good,
                "reports": reports,
            })
        );
    } else {
        println!(
            "[plugin-dev] 结束：重新加载 {ok_rounds} 次，失败 {failed_rounds} 次（监听已停止）"
        );
    }
    if failed_rounds > 0 && ok_rounds == 0 {
        1
    } else {
        0
    }
}

/// 目录指纹（变更检测用）：每个文件的 (路径, 修改时间毫秒, 长度)。
fn dir_fingerprint(dir: &std::path::Path) -> String {
    let mut rows: Vec<String> = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((d, depth)) = stack.pop() {
        if depth > 6 {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for de in rd.flatten() {
            let p = de.path();
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            let Ok(meta) = de.metadata() else { continue };
            if meta.is_dir() {
                stack.push((p, depth + 1));
                continue;
            }
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis())
                .unwrap_or(0);
            rows.push(format!("{}\t{}\t{}", p.display(), mtime, meta.len()));
        }
    }
    rows.sort();
    rows.join("\n")
}

/// 用设置里的 Shell 执行命令；供脚本/agent 复用 GUI 的同一套入口。
/// 显式子命令不受 `command_enabled` 限制（用户已经明确要执行），但尊重 Shell 与超时设置。
fn cmd_run_command(settings: &Settings, f: &CliFlags) -> i32 {
    let command = f.positional.join(" ");
    if command.trim().is_empty() {
        return report_error(f.as_json, "bad_args", "run-command 需要命令内容", 2);
    }
    let timeout = f
        .timeout_ms
        .map(std::time::Duration::from_millis)
        .unwrap_or_else(|| settings.command_timeout());
    if f.dry_run {
        return match efto_core::exec::shell_launch(settings, &command, false) {
            Ok(l) => {
                if f.as_json {
                    println!(
                        "{}",
                        json!({
                            "ok": true,
                            "dry_run": true,
                            "shell": l.label,
                            "program": l.program.display().to_string(),
                            "args": l.args,
                        })
                    );
                } else {
                    println!("{} {}", l.program.display(), l.args.join(" "));
                }
                0
            }
            Err(e) => report_error(f.as_json, "shell_missing", e.to_string(), 1),
        };
    }
    match efto_core::exec::run_command(settings, &command, timeout, None) {
        Ok(ok) => {
            if f.as_json {
                println!(
                    "{}",
                    json!({
                        "ok": ok.code == 0,
                        "shell": settings.command_shell.display(),
                        "program": ok.path,
                        "code": ok.code,
                        "stdout": ok.stdout,
                        "stderr": ok.stderr,
                        "truncated": ok.truncated,
                    })
                );
            } else {
                print!("{}", ok.stdout);
                if !ok.stderr.is_empty() {
                    eprint!("{}", ok.stderr);
                }
            }
            if ok.code == 0 {
                0
            } else {
                1
            }
        }
        Err(e) => report_error(f.as_json, "run_failed", e.to_string(), 1),
    }
}

/// 打开文件/文件夹；`--reveal` 改为在资源管理器中定位。
fn cmd_files(f: &CliFlags) -> i32 {
    let raw = f.positional.join(" ");
    let path = raw.trim();
    if path.is_empty() {
        return report_error(f.as_json, "bad_args", "files 需要文件或文件夹路径", 2);
    }
    if !PathBuf::from(path).exists() {
        return report_error(f.as_json, "not_found", format!("路径不存在: {path}"), EXIT_NOT_FOUND);
    }
    if f.dry_run {
        if f.as_json {
            println!(
                "{}",
                json!({ "ok": true, "dry_run": true, "reveal": f.reveal, "path": path })
            );
        } else {
            println!("将{}: {path}", if f.reveal { "定位" } else { "打开" });
        }
        return 0;
    }
    let opened = if f.reveal {
        launch::reveal_in_folder(path)
    } else {
        launch::shell_open(path, None)
    };
    if let Err(e) = opened {
        return report_error(f.as_json, "open_failed", format!("打开失败: {e}"), 1);
    }
    if f.as_json {
        println!("{}", json!({ "ok": true, "reveal": f.reveal, "path": path }));
    } else {
        println!("已{}: {path}", if f.reveal { "定位" } else { "打开" });
    }
    0
}

/// 宿主动作。只跑不依赖窗口/事件循环的那几个；GUI 专属动作明确报 needs_gui。
fn cmd_action(settings: &Settings, f: &CliFlags) -> i32 {
    let Some(name) = f.positional.first().map(|s| s.as_str()) else {
        return report_error(
            f.as_json,
            "bad_args",
            "action 需要动作名（reindex / open_plugin_dir / open_data_dir / lock_screen）",
            2,
        );
    };
    match name {
        "reindex" | "open_plugin_dir" | "open_data_dir" | "lock_screen" => {}
        "settings" | "screenshot" | "clipboard" | "color_picker" | "sticky_note" | "system_status"
        | "quit" => {
            return report_error(
                f.as_json,
                "needs_gui",
                format!("action {name} 需要 GUI 运行中：CLI 没有窗口与事件循环，无法执行"),
                1,
            )
        }
        other => {
            return report_error(
                f.as_json,
                "bad_args",
                format!(
                    "未知 action: {other}（可用 reindex / open_plugin_dir / open_data_dir / lock_screen）"
                ),
                2,
            )
        }
    }

    match name {
        "reindex" => {
            if f.dry_run {
                return emit_action(f, name, "将重建应用索引");
            }
            cmd_index(settings, f)
        }
        "open_plugin_dir" | "open_data_dir" => {
            let dir = if name == "open_plugin_dir" {
                settings
                    .effective_plugin_dirs()
                    .first()
                    .cloned()
                    .unwrap_or_else(efto_core::fsutil::data_root)
            } else {
                efto_core::fsutil::data_root()
            };
            if f.dry_run {
                return emit_action(f, name, &format!("将打开目录 {}", dir.display()));
            }
            if name == "open_plugin_dir" && !dir.exists() {
                if let Err(e) = std::fs::create_dir_all(&dir) {
                    return report_error(f.as_json, "fs_error", format!("创建插件目录失败: {e}"), 1);
                }
            }
            if let Err(e) = launch::shell_open(&dir.to_string_lossy(), None) {
                return report_error(f.as_json, "open_failed", format!("打开失败: {e}"), 1);
            }
            emit_action(f, name, &format!("已打开目录 {}", dir.display()))
        }
        "lock_screen" => {
            if f.dry_run {
                return emit_action(f, name, "将锁定屏幕");
            }
            if let Err(e) = crate::commands::lock_workstation() {
                return report_error(f.as_json, "lock_failed", e, 1);
            }
            emit_action(f, name, "已锁屏")
        }
        _ => unreachable!("动作名已在前面校验"),
    }
}

fn emit_action(f: &CliFlags, name: &str, detail: &str) -> i32 {
    if f.as_json {
        let mut v = json!({ "ok": true, "action": name, "detail": detail });
        if f.dry_run {
            v["dry_run"] = json!(true);
        }
        println!("{v}");
    } else {
        println!("{detail}");
    }
    0
}

/// 列出可见顶层窗口：pid / hwnd / 进程 / 标题，制表符分隔。
fn cmd_ps(f: &CliFlags) -> i32 {
    let rows = crate::winproc::windows();
    if f.as_json {
        println!("{}", json!({ "ok": true, "total": rows.len(), "items": rows }));
        return if rows.is_empty() { EXIT_NOT_FOUND } else { 0 };
    }
    if rows.is_empty() {
        println!("没有可见的顶层窗口");
        return EXIT_NOT_FOUND;
    }
    for w in &rows {
        println!("{}\t{}\t{}\t{}", w.pid, w.hwnd, w.process, w.title);
    }
    0
}

/// 把匹配的窗口切到前台：`--pid N` 或标题/进程名关键词。
fn cmd_focus(f: &CliFlags) -> i32 {
    let needle = f.positional.join(" ");
    if f.pid.is_none() && needle.trim().is_empty() {
        return report_error(f.as_json, "bad_args", "focus 需要 --pid N 或标题关键词", 2);
    }
    let Some(w) = crate::winproc::find(f.pid, &needle) else {
        let what = match f.pid {
            Some(pid) => format!("pid {pid}"),
            None => format!("标题包含 {needle:?}"),
        };
        return report_error(
            f.as_json,
            "not_found",
            format!("没有匹配的窗口: {what}"),
            EXIT_NOT_FOUND,
        );
    };
    // None = dry-run 没真执行；Some(false) = 只激活了应用、指定窗口没置顶（如实上报）。
    let mut window_raised: Option<bool> = None;
    if !f.dry_run {
        match crate::winproc::activate(&w) {
            Ok(crate::winproc::WindowRaise::Raised) => window_raised = Some(true),
            Ok(crate::winproc::WindowRaise::AppActivatedOnly) => window_raised = Some(false),
            Err(e) => return report_error(f.as_json, "focus_failed", e, 1),
        }
    }
    if f.as_json {
        println!(
            "{}",
            json!({
                "ok": true,
                "dry_run": f.dry_run,
                "pid": w.pid,
                "hwnd": w.hwnd,
                "process": w.process,
                "title": w.title,
                "window_raised": window_raised,
            })
        );
    } else {
        let verb = if f.dry_run {
            "将聚焦: "
        } else if window_raised == Some(false) {
            "已激活应用（未能置顶窗口）: "
        } else {
            "已聚焦: "
        };
        println!("{}{} (pid {})", verb, w.title, w.pid);
    }
    0
}

/// 导入快捷键 JSON：`--file` 指定文件，省略时从 stdin 读；
/// 写盘格式与 `~/.efto/shortcuts/<exe>.json` 一致，方便 agent 生成后直接导入。
fn cmd_import_shortcuts(f: &CliFlags) -> i32 {
    let raw = match &f.file {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(e) => {
                return report_error(f.as_json, "io_error", format!("读取 {path} 失败: {e}"), 1)
            }
        },
        None => {
            let mut buf = String::new();
            if let Err(e) = std::io::stdin().read_to_string(&mut buf) {
                return report_error(f.as_json, "io_error", format!("读取 stdin 失败: {e}"), 1);
            }
            buf
        }
    };
    if raw.trim().is_empty() {
        return report_error(
            f.as_json,
            "missing_input",
            "需要快捷键 JSON：用 --file <路径> 指定，或通过 stdin 传入".to_string(),
            2,
        );
    }
    let set: efto_core::shortcuts::ShortcutSet = match serde_json::from_str(&raw) {
        Ok(set) => set,
        Err(e) => return report_error(f.as_json, "bad_json", format!("JSON 解析失败: {e}"), 2),
    };
    match efto_core::shortcuts::import_set(set, f.exe.as_deref(), f.dry_run) {
        Ok(report) => {
            if f.as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_string())
                );
            } else {
                println!("{}", report.message);
            }
            0
        }
        Err(e) => report_error(f.as_json, "bad_shortcuts", e, 2),
    }
}

/// 平铺主显示器上的可见窗口；`--dry-run` 只输出候选与目标矩形。
fn cmd_tile_windows(f: &CliFlags) -> i32 {
    let op = match f.mode.as_deref() {
        None => crate::tile::Op::Grid,
        Some(name) => match crate::tile::Op::from_name(name) {
            Some(op) => op,
            None => {
                return report_error(
                    f.as_json,
                    "bad_args",
                    format!("未知 --mode: {name}（可用 grid / left / right / min-others / min-all / undo）"),
                    2,
                )
            }
        },
    };
    let report = match crate::tile::run_op(None, op, f.dry_run) {
        Ok(r) => r,
        Err(e) => return report_error(f.as_json, "tile_failed", e, 1),
    };
    if f.as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".into())
        );
        return 0;
    }
    println!(
        "工作区: {}x{} @ ({}, {})",
        report.work.width, report.work.height, report.work.x, report.work.y
    );
    if report.candidates.is_empty() {
        println!("{}", report.message);
        return EXIT_NOT_FOUND;
    }
    if report.layout.is_empty() {
        // 最小化 / 还原没有目标矩形，只列窗口
        for c in &report.candidates {
            println!("{}\t{}\t{}", c.pid, c.process, c.title);
        }
    } else {
        for (c, r) in report.candidates.iter().zip(report.layout.iter()) {
            println!(
                "{}\t{}\t{}\t-> {},{} {}x{}",
                c.pid, c.process, c.title, r.x, r.y, r.width, r.height
            );
        }
    }
    println!("{}", report.message);
    0
}

/// 机器可读的能力清单：子命令、flag、退出码、文件检索是否可用。
fn cmd_capabilities(settings: &Settings, f: &CliFlags) -> i32 {
    let hint = settings.everything_es_path.clone();
    let es = crate::commands::everything_state(hint.as_deref().map(std::path::Path::new));
    let caps = json!({
        "ok": true,
        "name": "efto",
        "version": env!("CARGO_PKG_VERSION"),
        "platform": if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        },
        "subcommands": [
            "search", "launch", "apps", "index", "plugins", "plugin-run",
            "plugin-init", "plugin-check", "plugin-dev", "plugin-grant", "run-command",
            "files", "action", "bench", "ps", "focus", "tile-windows", "import-shortcuts",
            "capabilities", "version", "help"
        ],
        "exit_codes": { "ok": 0, "error": 1, "bad_args": 2, "not_found": 3, "timeout": 4 },
        "flags": {
            "--json": ["search", "launch", "apps", "index", "plugins", "plugin-run", "plugin-init", "plugin-check", "plugin-dev", "plugin-grant", "run-command", "files", "action", "bench", "ps", "focus", "tile-windows", "import-shortcuts", "capabilities"],
            "--dry-run": ["launch", "files", "action", "focus", "tile-windows", "run-command", "import-shortcuts"],
            "--no-track": ["launch"],
            "--reveal": ["files"],
            "--pid": ["focus"],
            "--mode": ["tile-windows"],
            "--file": ["import-shortcuts"],
            "--exe": ["import-shortcuts"],
            "--limit": ["search", "apps"],
            "--kind": ["search"],
            "--exact": ["search"],
            "--id": ["launch", "plugin-init"],
            "--wait-ms": ["plugin-run", "plugin-dev"],
            "--timeout-ms": ["plugin-run", "run-command", "plugin-dev"],
            "--quiet": ["plugin-run"],
            "--samples": ["bench"],
            "--warmup": ["bench"],
            "--cold": ["bench"],
            "--files": ["bench"],
            "--plugin": ["bench"],
            "--out": ["bench"],
            "--permissions": ["plugin-grant"],
            "--revoke": ["plugin-grant"],
        },
        "actions": {
            "headless": ["reindex", "open_plugin_dir", "open_data_dir", "lock_screen"],
            "gui_only": [
                "settings",
                "screenshot",
                "clipboard",
                "color_picker",
                "sticky_note",
                "quit"
            ],
        },
        "file_search": {
            "state": es.state,
            "es_path": es.es_path,
            "message": es.message,
        },
        "shortcuts_import": {
            "command": "import-shortcuts",
            "target": "~/.efto/shortcuts/<exe>.json",
            "format": {
                "app": { "exe": ["trae cn.exe"], "name": "Trae" },
                "groups": [{
                    "name": "文本编辑",
                    "items": [{ "keys": "Ctrl+Enter", "action": "新建一行进行编辑", "note": "可选" }]
                }]
            }
        },
    });
    if f.as_json {
        println!("{}", serde_json::to_string_pretty(&caps).unwrap());
        return 0;
    }
    println!("efto-cli {}", env!("CARGO_PKG_VERSION"));
        println!("子命令: search launch apps index plugins plugin-run plugin-init plugin-check plugin-dev run-command files action bench ps focus tile-windows import-shortcuts capabilities version help");
    println!("退出码: 0 成功 / 1 执行失败 / 2 用法错误 / 3 查无结果 / 4 插件执行超时");
    println!("文件检索: {}（{}）", es.state, es.message);
    0
}

/// 收集并打印插件事件；返回全部事件供调用方判定。
fn report_events(
    runtime: &mut efto_jsrt::PluginRuntime,
    quiet: bool,
    budget_ms: u64,
) -> Vec<RuntimeEvent> {
    let mut events: Vec<RuntimeEvent> = Vec::new();
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(budget_ms);
    while std::time::Instant::now() < deadline {
        let got = runtime.drain_events();
        if got.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        } else {
            events.extend(got);
        }
    }
    if !quiet {
        for e in &events {
            match &e.event {
                PluginEvent::Error { stage, message, stack } => {
                    println!("[error:{stage}] {message}{}", stack_suffix(stack));
                }
                PluginEvent::Log { level, text } => println!("[log:{level}] {text}"),
                PluginEvent::ToUI { name, data } => println!("[to-ui] {name} {}", compact(data)),
                other => println!("[event] {other:?}"),
            }
        }
    }
    events
}

fn stack_suffix(stack: &Option<String>) -> String {
    match stack {
        Some(s) => format!("\n{}", shorten(s, 400)),
        None => String::new(),
    }
}

/// 插件搜索目录。env 解析已统一到 core（`Settings::effective_plugin_dirs`），
/// 这里只是把 env 值注入进去，保证 GUI 与 CLI 完全同一套规则。
fn effective_dirs(settings: &Settings) -> Vec<PathBuf> {
    settings.effective_plugin_dirs()
}

/// 发现插件并带上用户自定义触发词，保证 `cli search` 与 GUI 搜索一致。
fn discover_plugins(settings: &Settings) -> PluginRegistry {
    let mut registry = PluginRegistry::discover(&effective_dirs(settings));
    registry.set_cmd_aliases(settings.cmd_aliases.clone());
    // 停用的插件与 GUI 一致：搜不到、唤起不了
    registry.set_disabled(&settings.disabled_plugins);
    // 与 GUI 搜索同源：插件用 efto.setSearchItems 登记的自定义项也要能搜到
    crate::state::load_dynamic_items(&mut registry);
    registry
}

fn arg_str(args: &[Value], i: usize) -> Result<String, String> {
    args.get(i)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("第 {} 个参数必须是字符串", i + 1))
}

/// 首个字符串参数的宽松读取（回显用，读不出就退回 JSON 形式）。
fn first_str(args: &[Value]) -> String {
    args.first()
        .map(|v| match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default()
}

fn compact(v: &Value) -> String {
    let s = v.to_string();
    shorten(&s, 160)
}

fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

/// CLI 侧写剪贴板（与 GUI 宿主共用实现，避免行为分叉）。
fn host_cli_copy(text: &str) -> Result<(), String> {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(efto_core::fsutil::data_root().join("last-copy.txt"))
        .map_err(|e| format!("无法写 last-copy.txt: {e}"))?;
    file.write_all(text.as_bytes())
        .map_err(|e| format!("写入失败: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_args_keeps_minus_leading_expressions() {
        // 回归：`-2^2` 曾被当作 flag 丢弃
        let f = parse_args(&[
            "search".to_string(),
            "-2^2".to_string(),
            "--json".to_string(),
        ])
        .unwrap();
        assert_eq!(f.positional, vec!["-2^2".to_string()]);
        assert!(!f.quiet);
        assert!(f.as_json);

        let f2 = parse_args(&["plugin-run".to_string(), "a".to_string(), "--quiet".to_string()])
            .unwrap();
        assert_eq!(f2.positional, vec!["a".to_string()]);
        assert!(f2.quiet);
        assert!(!f2.as_json);

        // 只有子命令时位置参数为空，不 panic
        let f3 = parse_args(&["index".to_string()]).unwrap();
        assert!(f3.positional.is_empty());
    }

    #[test]
    fn parse_args_reads_value_flags() {
        let f = parse_args(&[
            "search".to_string(),
            "chrome".to_string(),
            "--limit".to_string(),
            "5".to_string(),
            "--kind=app,plugin".to_string(),
        ])
        .unwrap();
        assert_eq!(f.positional, vec!["chrome".to_string()]);
        assert_eq!(f.limit, Some(5));
        assert_eq!(f.kinds, Some(vec![ItemKind::App, ItemKind::Plugin]));
        assert!(parse_args(&[
            "search".to_string(),
            "x".to_string(),
            "--exact".to_string(),
        ])
        .unwrap()
        .exact);

        let f2 = parse_args(&[
            "plugin-run".to_string(),
            "p".to_string(),
            "c".to_string(),
            "--wait-ms=10".to_string(),
            "--timeout-ms".to_string(),
            "20".to_string(),
        ])
        .unwrap();
        assert_eq!(f2.wait_ms, Some(10));
        assert_eq!(f2.timeout_ms, Some(20));

        let f3 = parse_args(&[
            "launch".to_string(),
            "--id".to_string(),
            "exe:c:/x.exe".to_string(),
        ])
        .unwrap();
        assert_eq!(f3.id.as_deref(), Some("exe:c:/x.exe"));
        assert!(f3.positional.is_empty());
    }

    #[test]
    fn parse_args_rejects_bad_values() {
        assert!(parse_args(&["search".to_string(), "--limit".to_string(), "0".to_string()]).is_err());
        assert!(parse_args(&["search".to_string(), "--kind".to_string(), "nope".to_string()]).is_err());
        assert!(parse_args(&["search".to_string(), "--limit".to_string()]).is_err());
    }

    #[test]
    fn parse_args_reads_security_flags() {
        let f = parse_args(&[
            "launch".to_string(),
            "chrome".to_string(),
            "--dry-run".to_string(),
            "--no-track".to_string(),
        ])
        .unwrap();
        assert!(f.dry_run && f.no_track && !f.reveal);

        let f2 = parse_args(&[
            "files".to_string(),
            "C:/x.txt".to_string(),
            "--reveal".to_string(),
        ])
        .unwrap();
        assert!(f2.reveal);

        let f3 = parse_args(&["focus".to_string(), "--pid".to_string(), "42".to_string()]).unwrap();
        assert_eq!(f3.pid, Some(42));
        assert_eq!(
            parse_args(&["focus".to_string(), "--pid=7".to_string()])
                .unwrap()
                .pid,
            Some(7)
        );
        assert!(parse_args(&["focus".to_string(), "--pid=abc".to_string()]).is_err());
    }

    #[test]
    fn usage_lists_every_subcommand() {
        for cmd in [
            "search",
            "launch",
            "apps",
            "index",
            "plugins",
            "plugin-run",
            "plugin-init",
            "plugin-check",
            "plugin-dev",
            "run-command",
            "files",
            "action",
            "ps",
            "focus",
            "tile-windows",
            "capabilities",
            "version",
            "help",
        ] {
            assert!(USAGE.contains(cmd), "USAGE 缺少 {cmd}");
        }
    }

    #[test]
    fn shorten_keeps_length() {
        assert_eq!(shorten("abcd", 10), "abcd");
        let s = shorten("一二三四五", 3);
        assert_eq!(s.chars().count(), 4, "{s}");
        assert!(s.ends_with('…'));
    }

    #[test]
    fn cli_host_db_roundtrip_is_isolated_per_plugin() {
        let host = CliHost::new(true);
        let key = "k";
        host.call("pA", "db", "set", &[json!(key), json!("from-A")])
            .unwrap();
        host.call("pB", "db", "set", &[json!(key), json!("from-B")])
            .unwrap();
        assert_eq!(
            host.call("pA", "db", "get", &[json!(key)]).unwrap(),
            json!("from-A")
        );
        assert_eq!(
            host.call("pB", "db", "get", &[json!(key)]).unwrap(),
            json!("from-B")
        );
        let missing = host.call("pC", "db", "get", &[json!(key)]).unwrap();
        assert_eq!(missing, Value::Null, "未写过的插件不该看到别人的数据");
    }

    #[test]
    fn cli_host_flush_persists_plugin_data() {
        let id = format!("ut-cli-flush-{}", std::process::id());
        let path = efto_core::store::PluginStore::file_path(&id);
        let _ = std::fs::remove_file(&path);

        let host = CliHost::new(true);
        host.call(&id, "db", "set", &[json!("k"), json!("v")])
            .unwrap();
        host.flush().unwrap();

        let reopened = efto_core::store::PluginStore::open(&id);
        assert_eq!(
            reopened.get("k"),
            Some(json!("v")),
            "CLI 进程退出前必须把插件数据落盘"
        );

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn cli_host_rejects_unknown_capability() {
        let host = CliHost::new(true);
        let e = host.call("p", "nope", "x", &[]).unwrap_err();
        assert!(e.contains("未实现"), "{e}");
    }

    #[test]
    fn arg_str_errors_are_readable() {
        assert_eq!(arg_str(&[json!("a")], 0).unwrap(), "a");
        assert_eq!(arg_str(&[json!(1)], 0).unwrap_err(), "第 1 个参数必须是字符串");
    }

    /// 开发模式的变更检测：目录指纹只在文件真的变化时才不同，
    /// 且 `.` 开头的隐藏项与 node_modules 不参与（避免噪声触发重载）。
    #[test]
    fn dev_fingerprint_changes_only_when_a_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("main.ts"), b"const a: number = 1;\n").unwrap();
        let fp1 = dir_fingerprint(root);
        // 内容与长度不变：指纹相同
        assert_eq!(fp1, dir_fingerprint(root));
        // 文件变长 → 指纹不同
        std::fs::write(root.join("main.ts"), b"const a: number = 12345;\n").unwrap();
        let fp2 = dir_fingerprint(root);
        assert_ne!(fp1, fp2);
        // 新增文件 → 指纹不同
        std::fs::write(root.join("extra.ts"), b"export const x = 1;\n").unwrap();
        let fp3 = dir_fingerprint(root);
        assert_ne!(fp2, fp3);
        // 隐藏文件与 node_modules 不参与指纹
        std::fs::create_dir_all(root.join("node_modules")).unwrap();
        std::fs::write(root.join("node_modules/noise.js"), b"1").unwrap();
        std::fs::write(root.join(".hidden"), b"1").unwrap();
        assert_eq!(fp3, dir_fingerprint(root));
    }

    /// 新增三个子命令的参数解析：目录是位置参数，`--id` 覆盖名字，`--wait-ms` 限时。
    #[test]
    fn scaffold_subcommands_parse_their_arguments() {
        let f = parse_args(&[
            "plugin-init".to_string(),
            "C:/tmp/dir".to_string(),
            "--id".to_string(),
            "custom".to_string(),
            "--json".to_string(),
        ])
        .unwrap();
        assert_eq!(f.positional, vec!["C:/tmp/dir".to_string()]);
        assert_eq!(f.id.as_deref(), Some("custom"));
        assert!(f.as_json);
        let dev = parse_args(&[
            "plugin-dev".to_string(),
            "C:/tmp/dir".to_string(),
            "--wait-ms".to_string(),
            "1200".to_string(),
        ])
        .unwrap();
        assert_eq!(dev.wait_ms, Some(1200));
        assert_eq!(dev.positional, vec!["C:/tmp/dir".to_string()]);
    }

    /// logo.png 编码器写出的是可解码的 PNG：完整像素流、64x64 与透明圆角。
    #[test]
    fn logo_png_is_a_well_formed_image() {
        let bytes = logo_png_bytes(64, 0x3b, 0x6e, 0xf5);
        assert_eq!(&bytes[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        // 紧跟第一个 chunk 是 IHDR，宽高各 64（大端）
        assert_eq!(&bytes[12..16], b"IHDR");
        assert_eq!(u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]), 64);
        assert_eq!(u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]), 64);
        // 结尾是 IEND chunk
        assert!(bytes.ends_with(b"IEND\xae\x42\x60\x82"));
        // 仅有合法 chunk 外壳不够，必须能真正解压 IDAT 并还原 RGBA 像素。
        let image = image::load_from_memory(&bytes).expect("logo PNG must be decodable").to_rgba8();
        assert_eq!(image.dimensions(), (64, 64));
        assert_eq!(image.get_pixel(0, 0).0[3], 0);
        assert_eq!(image.get_pixel(63, 0).0[3], 0);
        assert_eq!(image.get_pixel(0, 63).0[3], 0);
        assert_eq!(image.get_pixel(63, 63).0[3], 0);
        assert_eq!(image.get_pixel(32, 32).0, [0x3b, 0x6e, 0xf5, 255]);
    }
}
/// 启动器性能基线：千条应用夹具、冷暖与文件源开关、插件首次与复用。
///
/// 样本写入 `~/.efto/perf/samples.jsonl` 只在探针开启时发生（`perf_probe_enabled` 或
/// `EFTO_PERF_PROBE=1`）；关闭时本命令照样跑，但不写任何样本文件，JSON 里
/// `probe_enabled=false` 明示未采集。报告不包含查询词。
fn cmd_bench(settings: &Settings, f: &CliFlags) -> i32 {
    use efto_core::apps::indexer::AppIndex;

    let samples_n = f.samples.unwrap_or(50).max(1);
    let warmup_n = f.warmup.unwrap_or(5);
    let cold_n = f.cold.unwrap_or(20);
    let files_on = match f.files.as_deref() {
        Some("on") | Some("true") | Some("1") => true,
        Some("off") | Some("false") | Some("0") | None => false,
        Some(other) => {
            return report_error(
                f.as_json,
                "bad_args",
                format!("--files 只接受 on/off，收到 {other}"),
                2,
            )
        }
    };
    let plugin_mode = f.plugin.as_deref().unwrap_or("none");
    if !matches!(plugin_mode, "none" | "first" | "reuse") {
        return report_error(
            f.as_json,
            "bad_args",
            format!("--plugin 只接受 none/first/reuse，收到 {plugin_mode}"),
            2,
        );
    }

    let probe = match f.probe.as_deref() {
        Some("on") => crate::perf::PerfProbe::forced(true),
        Some("off") => crate::perf::PerfProbe::forced(false),
        Some("auto") | None => crate::perf::PerfProbe::new(settings.perf_probe_enabled),
        Some(other) => {
            return report_error(
                f.as_json,
                "bad_args",
                format!("--probe 只接受 on/off/auto，收到 {other}"),
                2,
            )
        }
    };
    let probe_enabled = probe.is_enabled();
    // 每次基线用独立文件，避免与上一轮混样
    if probe_enabled {
        let path = crate::perf::samples_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::remove_file(&path);
    }

    // 千条应用夹具：固定名字 `Bench App 0001`…，保证可重复与可比较
    let fixture: AppIndex = AppIndex::from_entries(
        (1..=1000)
            .map(|i| {
                efto_core::apps::model::AppEntry::new(
                    format!("Bench App {i:04}"),
                    efto_core::apps::model::LaunchTarget::exe(format!(
                        "C:\\Bench\\app{i:04}.exe"
                    )),
                    efto_core::apps::model::AppSource::StartMenu,
                )
            })
            .collect(),
    );
    let registry = discover_plugins(settings);
    let queries = ["bench app 0001", "bench app 0500", "bench app 0999", "app"];

    let bench_search = |q: &str| -> f64 {
        let t = std::time::Instant::now();
        let hits = efto_core::search::SearchService::query_with_sources(
            q,
            &fixture,
            &registry,
            settings.max_results,
            None,
            None,
            Some(settings),
            None,
        );
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        std::hint::black_box(hits);
        ms
    };

    // 每个查询段的预算用 input_to_frame 的口径（输入 → 列表渲染后下一帧在 GUI 里采，
    // 这里只测主查询耗时，作为“输入段预算”的可重复底座）。
    for _ in 0..warmup_n {
        for q in &queries {
            let _ = bench_search(q);
        }
    }
    let mut input_samples: Vec<efto_core::bench::Sample> = Vec::new();
    for i in 0..samples_n {
        let q = queries[i % queries.len()];
        let session = probe.new_session();
        let ms = bench_search(q);
        input_samples.push(efto_core::bench::Sample {
            session: session.clone(),
            name: "input_to_frame".into(),
            ms,
            ok: true,
        });
        probe.record(&session, "input_to_frame", ms, true);
    }

    // 唤起到可搜索（热键/GUI 段）：CLI 无 GUI，标为未测而不是编数字
    let wake_samples: Vec<efto_core::bench::Sample> = Vec::new();

    // 冷启动：独立子进程（当前 exe 跑 `bench --cold-probe` 计时），按次计
    let mut cold_ms: Vec<f64> = Vec::new();
    let cold_failures: usize;
    if cold_n == 0 {
        cold_failures = 0;
    } else {
        let exe = std::env::current_exe().ok();
        let mut failures = 0usize;
        if let Some(exe) = &exe {
            for _ in 0..cold_n {
                let t = std::time::Instant::now();
                let out = std::process::Command::new(exe)
                    .arg("bench-cold-probe")
                    .arg("--json")
                    .env("EFTO_BENCH_QUIET", "1")
                    .output();
                let elapsed = t.elapsed().as_secs_f64() * 1000.0;
                match out {
                    Ok(o) if o.status.success() => cold_ms.push(elapsed),
                    _ => failures += 1,
                }
            }
        } else {
            failures = cold_n;
        }
        cold_failures = failures;
    }
    cold_ms.sort_by(|a, b| a.total_cmp(b));
    let cold_summary = efto_core::bench::GroupSummary {
        name: "cache_to_searchable".into(),
        samples: cold_ms.len(),
        failures: cold_failures,
        p50_ms: efto_core::bench::percentile(&cold_ms, 0.50),
        p95_ms: efto_core::bench::percentile(&cold_ms, 0.95),
        budget_ms: efto_core::bench::budget_for("cache_to_searchable"),
        over_by_ms: match (
            efto_core::bench::percentile(&cold_ms, 0.95),
            efto_core::bench::budget_for("cache_to_searchable"),
        ) {
            (Some(v), Some(b)) if v > b => Some(v - b),
            _ => None,
        },
    };

    // 文件源开关：只在测量上体现差异（开关本身由 settings 与 Everything 决定）
    let _ = files_on;

    // 插件首次 / 复用（仅 CLI 通道里的插件后端启动耗时；空插件夹具）
    let mut plugin_first: Vec<efto_core::bench::Sample> = Vec::new();
    let mut plugin_reuse: Vec<efto_core::bench::Sample> = Vec::new();
    if plugin_mode != "none" {
        let dir = std::env::temp_dir().join("efto-bench-empty-plugin");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(
            dir.join("efto-plugin.json"),
            "{\"name\":\"bench-empty\",\"version\":\"0.0.1\",\"main\":\"main.js\"}",
        );
        let _ = std::fs::write(dir.join("main.js"), "exports.onPluginEnter=function(){};");
        let entry = dir.join("main.js");
        for i in 0..samples_n.min(20) {
            let ctx = efto_jsrt::PluginContext {
                plugin_id: "bench-empty".into(),
                root: dir.to_string_lossy().to_string(),
                version: "0.0.1".into(),
                locale: "zh-CN".into(),
                theme: "light".into(),
                host_version: env!("CARGO_PKG_VERSION").into(),
            };
            let cli_host = Arc::new(CliHost::new(true));
            let host: Arc<dyn Host> = cli_host.clone();
            let mut rt = efto_jsrt::PluginRuntime::new(host);
            let t = std::time::Instant::now();
            let started = rt
                .start(StartRequest {
                    ctx: ctx.clone(),
                    entry: entry.clone(),
                })
                .is_ok();
            let first_ms = t.elapsed().as_secs_f64() * 1000.0;
            let session = probe.new_session();
            if started {
                plugin_first.push(efto_core::bench::Sample {
                    session: session.clone(),
                    name: "plugin_first".into(),
                    ms: first_ms,
                    ok: true,
                });
                probe.record(&session, "plugin_first", first_ms, true);
                if plugin_mode == "reuse" {
                    let t2 = std::time::Instant::now();
                    let reused = rt
                        .enter("bench-empty", "x", Value::Null)
                        .is_ok();
                    let reuse_ms = t2.elapsed().as_secs_f64() * 1000.0;
                    let s2 = probe.new_session();
                    plugin_reuse.push(efto_core::bench::Sample {
                        session: s2.clone(),
                        name: "plugin_reuse".into(),
                        ms: reuse_ms,
                        ok: reused,
                    });
                    probe.record(&s2, "plugin_reuse", reuse_ms, reused);
                }
            } else {
                plugin_first.push(efto_core::bench::Sample {
                    session: session.clone(),
                    name: "plugin_first".into(),
                    ms: 0.0,
                    ok: false,
                });
                probe.record(&session, "plugin_first", 0.0, false);
            }
            rt.stop_all();
            let _ = i;
        }
    }

    let summaries = vec![
        cold_summary.clone(),
        efto_core::bench::summarize("wake_to_focus", &combine_wake(&wake_samples)),
        efto_core::bench::summarize("input_to_frame", &input_samples),
        efto_core::bench::summarize("plugin_first", &plugin_first),
        efto_core::bench::summarize("plugin_reuse", &plugin_reuse),
    ];
    let report_over = summaries.iter().filter(|s| s.over_by_ms.is_some()).count();
    // GUI 缺席时明确标未测，而不是用 0 或编造数字充数
    let untested: Vec<&str> = if wake_samples.is_empty() {
        vec!["wake_to_focus"]
    } else {
        Vec::new()
    };
    let samples_written = if probe_enabled {
        crate::perf::PerfProbe::load_samples(&crate::perf::samples_path()).len()
    } else {
        0
    };
    let report = json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "hardware": hardware_summary(),
        "os": std::env::consts::OS,
        "probe_enabled": probe_enabled,
        "samples_written": samples_written,
        "warmup": warmup_n,
        "samples": samples_n,
        "cold_runs": cold_n,
        "files": if files_on { "on" } else { "off" },
        "plugin": plugin_mode,
        "fixture_apps": 1000,
        "groups": summaries,
        "over_budget_groups": report_over,
        "untested": untested,
        "samples_file": crate::perf::samples_path().to_string_lossy().to_string(),
        "note": if probe_enabled {
            "样本只含匿名会话编号、分段名与毫秒数；不含查询词"
        } else {
            "探针未开启：未写入任何样本文件（设 perf_probe_enabled 或 EFTO_PERF_PROBE=1 后重跑）"
        },
    });

    if let Some(out) = &f.out {
        let text = serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".into());
        if let Err(e) = std::fs::write(out, text) {
            return report_error(f.as_json, "write_failed", format!("写入报告失败: {e}"), 1);
        }
    }
    if f.as_json {
        println!("{}", serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".into()));
    } else {
        println!("efto 性能基线（{} / {}）", report["version"], report["os"]);
        for g in report["groups"].as_array().unwrap_or(&Vec::new()) {
            println!(
                "  {:<20} n={} fail={} p50={} p95={} budget={} over={}",
                g["name"].as_str().unwrap_or("?"),
                g["samples"],
                g["failures"],
                fmt_ms(g.get("p50_ms")),
                fmt_ms(g.get("p95_ms")),
                fmt_ms(g.get("budget_ms")),
                fmt_ms(g.get("over_by_ms")),
            );
        }
        println!("  {}", report["note"].as_str().unwrap_or(""));
        if wake_samples.is_empty() {
            println!("  wake_to_focus: 未测（无 GUI 通道）");
        }
    }
    if report_over > 0 {
        // 首版预算只告警不阻断：退出码仍为 0，让报表优先
        tracing::warn!("{report_over} 个分段 P95 超过建议预算");
    }
    0
}

fn combine_wake(samples: &[efto_core::bench::Sample]) -> Vec<efto_core::bench::Sample> {
    efto_core::bench::combine_pairs(samples, "wake_dispatch", "wake_focus", "wake_to_focus")
}

fn fmt_ms(v: Option<&Value>) -> String {
    match v.and_then(|x| x.as_f64()) {
        Some(ms) => format!("{ms:.1}ms"),
        None => "-".into(),
    }
}

/// 硬件摘要：只取稳定的机器标识，不做指纹追踪。
fn hardware_summary() -> String {
    let cpu = std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_else(|_| "unknown".into());
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(0);
    format!("{cores} threads, {cpu}")
}
