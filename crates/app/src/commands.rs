//! 前端与插件 UI 页面调用的命令。
//!
//! 约定（与 tauri-macros 的默认参数命名一致）：所有参数都用**单个单词**，
//! 这样 JS 侧的 key 与 Rust 侧完全相同，不依赖 camelCase 转换规则。

use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use efto_core::apps::indexer::ScanReport;
use efto_core::config::Settings;
use efto_core::search::SearchHit;

use crate::state::{self, Shared};
use crate::windows;

/// 前端搜索。
#[tauri::command]
pub fn search(query: String, data: State<'_, Shared>) -> Vec<SearchHit> {
    if crate::windows::update_busy() { return Vec::new(); }
    let mut hits = data.search(&query, None);
    // 已开窗口作为低分补充源：命令/网页搜索/系统命令/设置页前缀命中时让路；
    // 与文件源一样只追加在后面、只填空位，不重新排序。GUI 与 CLI 共用
    // winsource::supplement 的让路判定与截断（window-switcher spec 行为约定 6）。
    let settings = data.settings.lock().clone();
    crate::winsource::supplement(&mut hits, &query, &settings, settings.max_results);
    // 内置动作（截图/剪贴板/便签纸…）的标题在 core 里写死中文，按当前语言在出口翻。
    let lang = crate::i18n::resolve(&data.settings.lock());
    crate::i18n::localize_action_hits(&mut hits, lang);
    hits
}

/// 文件检索（Everything）。单独一条异步命令：es 是子进程，必须离开 UI 线程；
/// 而且晚到的文件行只补在应用结果后面，不能拖慢应用结果先上屏。
/// 不可用时返回空列表（状态在设置页看）。
#[tauri::command]
pub async fn search_files(
    query: String,
    data: State<'_, Shared>,
) -> Result<Vec<SearchHit>, String> {
    let settings = data.settings.lock().clone();
    let hits = tauri::async_runtime::spawn_blocking(move || {
        // 命令前缀命中时文件源必须让路，否则 `> ipconfig` 后面会补一串文件；
        // 网页搜索触发词与系统命令同理，保持一屏只有用户要的那类结果。
        // 让路判定与窗口源共用 winsource::supplement_blocked。
        if crate::winsource::supplement_blocked(&query, &settings) {
            return Vec::new();
        }
        // 文件检索源：Windows 走 Everything/es.exe，macOS 走 Spotlight/mdfind
        //（均在 core::search 内，分数压应用下）；其它平台无文件源，返回空。
        #[cfg(windows)]
        {
            efto_core::search::everything::hits(&query)
        }
        #[cfg(target_os = "macos")]
        {
            efto_core::search::spotlight::hits(&query)
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            Vec::new()
        }
    })
    .await
    .map_err(|e| format!("文件检索失败: {e}"))?;
    Ok(hits)
}

/// 清空"最近使用"；前端随后重新 search 即可拿到去掉 recent 分组的面板。
#[tauri::command]
pub fn clear_recent(data: State<'_, Shared>) {
    data.clear_recent();
}

/// 清空本地查询习惯学习记录（设置页「清空」）。返回清空后的词数（恒为 0）。
#[tauri::command]
pub fn clear_query_learning(data: State<'_, Shared>) -> usize {
    data.clear_query_learning();
    data.query_learning.lock().len()
}

/// 当前本地查询习惯规模（设置页展示用）：词数与开关状态。
#[tauri::command]
pub fn query_learning_status(data: State<'_, Shared>) -> Value {
    let enabled = data.settings.lock().query_learning_enabled;
    let words = data.query_learning.lock().len();
    json!({ "enabled": enabled, "words": words })
}

/// 执行一条搜索结果。返回 Err 时前端展示失败原因，避免"点了没反应"。
#[tauri::command]
pub fn invoke_hit(
    hit: SearchHit,
    query: Option<String>,
    app: AppHandle,
    data: State<'_, Shared>,
) -> Result<InvokeOutcome, String> {
    use efto_core::search::HitPayload;
    match &hit.payload {
        HitPayload::Launch { target } => {
            efto_core::apps::launch::launch(target).map_err(|e| e.to_string())?;
            data.record_usage(&hit.id);
            data.record_recent(&hit);
            // 本地查询习惯：只有应用启动成功后才计一次（失败不进文件）。
            // 查询词在宿主侧会再过一遍 normalize_word，命令/路径/插件参数不会写入。
            if let Some(q) = query.as_deref() {
                data.record_query_success(q, &hit.id);
            }
            windows::hide_main(&app);
            Ok(InvokeOutcome::now(format!("已启动 {}", hit.title)))
        }
        HitPayload::Open { path } => {
            efto_core::apps::launch::shell_open(path, None).map_err(|e| e.to_string())?;
            windows::hide_main(&app);
            Ok(InvokeOutcome::now(format!("已打开 {path}")))
        }
        HitPayload::Plugin {
            plugin_id,
            cmd,
            feature,
        } => {
            let out = open_plugin(&app, &data, plugin_id, cmd, feature)?;
            data.record_recent(&hit);
            Ok(out)
        }
        HitPayload::Action { name } => {
            let msg = run_action(&app, &data, name)?;
            data.record_recent(&hit);
            Ok(InvokeOutcome::now(msg))
        }
        HitPayload::CopyText { text, .. } => {
            // 计算器结果：复制并收起窗口
            crate::host::copy_text(text).map_err(|e| e.to_string())?;
            windows::hide_main(&app);
            Ok(InvokeOutcome::now(format!("已复制 {text} 到剪贴板")))
        }
        HitPayload::Snippet { id: _, text } => {
            // 片段：复制后粘贴回唤起前的窗口；没有前台记录时只复制。
            crate::host::copy_text(text).map_err(|e| e.to_string())?;
            windows::hide_main(&app);
            match crate::guide::last().map(|w| w.hwnd) {
                Some(hwnd) => {
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(160));
                        let _ = crate::winclip::paste_to(hwnd);
                    });
                    Ok(InvokeOutcome::now("已粘贴片段"))
                }
                None => Ok(InvokeOutcome::now("已复制片段")),
            }
        }
        HitPayload::WebSearch { url } => {
            efto_core::apps::launch::shell_open(url, None).map_err(|e| e.to_string())?;
            data.record_usage(&hit.id);
            data.record_recent(&hit);
            windows::hide_main(&app);
            Ok(InvokeOutcome::now("已在浏览器中打开搜索"))
        }
        HitPayload::SystemAction { action } => {
            let action = efto_core::system::SystemAction::from_id(action)
                .ok_or_else(|| format!("未知系统命令: {action}"))?;
            // 先收起搜索框，确认框才不会被主窗口盖住
            windows::hide_main(&app);
            let msg = crate::system::run(action)?;
            Ok(InvokeOutcome::now(msg))
        }
        HitPayload::FocusWindow { pid, hwnd } => {
            // 按句柄重新取一次：结果行是枚举时的快照，窗口可能已经关了。
            let w = crate::winproc::info(*hwnd)
                .filter(|w| w.pid == *pid)
                .ok_or_else(|| "该窗口已关闭或已不可见".to_string())?;
            let raised = crate::winproc::activate(&w)?;
            windows::hide_main(&app);
            Ok(InvokeOutcome::now(match raised {
                crate::winproc::WindowRaise::Raised => format!("已切换到 {}", w.title),
                crate::winproc::WindowRaise::AppActivatedOnly => format!(
                    "已激活 {} 的应用，但未能置顶该窗口（可能未授权辅助功能）",
                    w.title
                ),
            }))
        }
        HitPayload::RunCommand { command } => {
            let settings = data.settings.lock().clone();
            if command.trim().is_empty() {
                return Err("命令不能为空".into());
            }
            if settings.command_run_mode == efto_core::config::CommandRunMode::Terminal {
                efto_core::exec::run_command_terminal(&settings, command)
                    .map_err(|e| e.to_string())?;
                windows::hide_main(&app);
                // 终端模式没有输出回传，但也发一条结果，让前端清掉"执行中"状态
                let _ = app.emit_to(
                    tauri::EventTarget::window(windows::MAIN_LABEL),
                    "command:result",
                    json!({ "ok": true, "terminal": true, "command": command }),
                );
                return Ok(InvokeOutcome::now("已在终端窗口中执行"));
            }
            let cancel = Arc::new(AtomicBool::new(false));
            *data.command_cancel.lock() = Some(cancel.clone());
            let shared = data.inner().clone();
            let handle = app.clone();
            let command = command.clone();
            // 执行可能持续到超时：必须离开 UI 线程，结果通过事件回填下拉列表
            std::thread::spawn(move || {
                let res = efto_core::exec::run_command(
                    &settings,
                    &command,
                    settings.command_timeout(),
                    Some(&cancel),
                );
                {
                    let mut slot = shared.command_cancel.lock();
                    let same = slot
                        .as_ref()
                        .map(|cur| Arc::ptr_eq(cur, &cancel))
                        .unwrap_or(false);
                    if same {
                        *slot = None;
                    }
                }
                let payload = match res {
                    Ok(ok) => json!({
                        "ok": true,
                        "command": command,
                        "shell": settings.command_shell.display(),
                        "code": ok.code,
                        "stdout": ok.stdout,
                        "stderr": ok.stderr,
                        "truncated": ok.truncated,
                    }),
                    Err(e) => json!({
                        "ok": false,
                        "command": command,
                        "shell": settings.command_shell.display(),
                        "error": e.to_string(),
                    }),
                };
                let _ = handle.emit_to(
                    tauri::EventTarget::window(windows::MAIN_LABEL),
                    "command:result",
                    payload,
                );
            });
            Ok(InvokeOutcome::now("执行中…"))
        }
    }
}

/// 取消正在执行的搜索框命令（Esc）。返回是否有命令被取消。
#[tauri::command]
pub fn cancel_command(data: State<'_, Shared>) -> bool {
    if let Some(c) = data.command_cancel.lock().as_ref() {
        c.store(true, Ordering::Relaxed);
        true
    } else {
        false
    }
}

/// 预览当前选中的结果（按住 Shift）。返回 false 表示该条目不支持预览，前端静默。
#[tauri::command]
pub async fn preview_show(hit: SearchHit, app: AppHandle) -> Result<bool, String> {
    show_hit(hit, &app).await
}

/// Shift 开关：宿主按真实窗口状态决定这次按下是收起预览，还是展示当前选中项。
///
/// 返回 `shown` / `hidden` / `unsupported`。开关判定放在宿主侧：前端只保留一份
/// 缓存副本，漏掉 keyup 或事件晚到时它会和真实状态脱节，表现就是"再按 Shift 没反应"。
#[tauri::command]
pub async fn preview_toggle(hit: SearchHit, app: AppHandle) -> Result<String, String> {
    let same = windows::preview_visible()
        && crate::preview::current_id().as_deref() == Some(hit.id.as_str());
    if same {
        preview_hide(app);
        return Ok("hidden".into());
    }
    Ok(if show_hit(hit, &app).await? {
        "shown"
    } else {
        "unsupported"
    }
    .into())
}

async fn show_hit(hit: SearchHit, app: &AppHandle) -> Result<bool, String> {
    let hit_id = hit.id.clone();
    let payload = tauri::async_runtime::spawn_blocking(move || crate::preview::build(&hit))
        .await
        .map_err(|e| format!("预览失败: {e}"))?;
    match payload {
        Some(p) => {
            // 图片/视频由 asset 协议直接伺服，scope 未配通配，必须逐个放行
            if p.kind == "image" || p.kind == "video" || p.kind == "pdf" {
                if let Some(path) = p.path.as_deref() {
                    let _ = app.asset_protocol_scope().allow_file(path);
                }
            }
            // 本地 html 在 iframe 里加载，相对引用的样式/图片也要放行：
            // 只放行文件本身会让页面缺图缺样式（与浏览器直接打开的效果不一致）
            if p.kind == "html" {
                if let Some(path) = p.path.as_deref() {
                    let _ = app.asset_protocol_scope().allow_file(path);
                    if let Some(dir) = std::path::Path::new(path).parent() {
                        let _ = app.asset_protocol_scope().allow_directory(dir, true);
                    }
                }
            }
            windows::show_preview(app, &hit_id, p);
            Ok(true)
        }
        None => {
            windows::hide_preview(app);
            Ok(false)
        }
    }
}

/// 预览页加载完成后主动来取最新内容：窗口是懒创建的，事件可能比监听先到。
#[tauri::command]
pub fn preview_ready() -> Option<crate::preview::PreviewPayload> {
    crate::preview::current()
}

/// 松开 Shift：预览窗口留着不关，只退出"按住预览"状态
/// （主窗口的失焦隐藏要恢复正常，否则预览一开就再也收不起搜索框）。
#[tauri::command]
pub fn preview_release() {
    windows::release_preview();
}

/// 预览窗口的关闭按钮：收起预览，并把焦点还给搜索框。
#[tauri::command]
pub fn preview_hide(app: AppHandle) {
    windows::hide_preview(&app);
    // 主窗口不知道用户已经在预览页点过关，通知它清掉 Shift/选中项的缓存
    let _ = app.emit_to(
        tauri::EventTarget::window(windows::MAIN_LABEL),
        "preview:closed",
        (),
    );
}

/// 预览窗口的打开按钮：交给系统默认程序打开文件 / 浏览器打开网址。
#[tauri::command]
pub fn preview_open() -> Result<(), String> {
    let payload = crate::preview::current().ok_or("没有可打开的预览内容")?;
    // 本地文件优先用 path（本地 html 同时有 path 与 file:// url）
    let target = payload
        .path
        .as_deref()
        .or(payload.url.as_deref())
        .ok_or("预览内容没有可打开的地址")?;
    efto_core::apps::launch::shell_open(target, None).map_err(|e| e.to_string())
}

/// 唤起结果。`wait_output` 只对"没有 UI 的后端插件"为 true：
/// 前端先等 `plugin:output`，超时没等到才收起搜索框。
#[derive(Debug, Clone, serde::Serialize)]
pub struct InvokeOutcome {
    pub message: String,
    pub wait_output: bool,
}

impl InvokeOutcome {
    fn now(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            wait_output: false,
        }
    }
}

/// 唤起插件：必要时启动后端 + 打开 UI 窗口。
pub(crate) fn open_plugin(
    app: &AppHandle,
    data: &Shared,
    plugin_id: &str,
    cmd: &str,
    feature: &str,
) -> Result<InvokeOutcome, String> {
    if crate::windows::update_busy() { return Err("程序正在更新，暂不接受新的插件调用".into()); }
    // 一次性把需要的信息取出来，避免在后续步骤里长时间持有注册表读锁
    let snapshot = {
        let registry = data.registry.read();
        let p = registry
            .get(plugin_id)
            .ok_or_else(|| format!("插件未安装或清单无效: {plugin_id}"))?;
        PluginSnapshot {
            root: p.root.clone(),
            version: p.manifest.version.clone(),
            has_backend: p.has_backend(),
            has_ui: p.has_ui(),
            main_entry: p.main_entry.clone(),
            ui_rel: p
                .ui_entry
                .as_ref()
                .and_then(|ui| ui.strip_prefix(&p.root).ok())
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|| "index.html".into()),
            problems: p.problems.clone(),
        }
    };

    data.invalidate_grant_digest(Some(plugin_id));
    if !snapshot.has_backend && !snapshot.has_ui {
        return Err(format!(
            "插件 {plugin_id} 无可执行入口：{}",
            snapshot.problems.join("；")
        ));
    }

    if snapshot.has_backend {
        let entry = snapshot
            .main_entry
            .clone()
            .ok_or_else(|| format!("插件 {plugin_id} 缺少 main 入口"))?;
        let ctx = efto_jsrt::PluginContext {
            plugin_id: plugin_id.to_string(),
            root: snapshot.root.to_string_lossy().to_string(),
            version: snapshot.version.clone(),
            locale: crate::i18n::resolve(&data.settings.lock()).to_string(),
            theme: theme_of(),
            host_version: app.package_info().version.to_string(),
        };
        let mut runtime = data.runtime.lock();
        runtime
            .start(efto_jsrt::StartRequest { ctx, entry })
            .map_err(|e| format!("插件启动失败: {e}"))?;
        runtime
            .enter(plugin_id, cmd, serde_json::json!(feature))
            .map_err(|e| format!("插件唤起失败: {e}"))?;
    }

    if snapshot.has_ui {
        let title = data.plugin_name(plugin_id);
        windows::open_plugin_ui(
            app,
            plugin_id,
            &snapshot.ui_rel,
            &title,
            780.0,
            520.0,
            false,
        )?;
    }
    // 无 UI：不在这里收起。前端会等插件输出；确认没有输出（或没等）时才 hide。
    Ok(InvokeOutcome {
        message: format!("已唤起 {plugin_id}"),
        wait_output: snapshot.has_backend && !snapshot.has_ui,
    })
}

/// 打开 `--open-file` 传入的文件：优先用注册时指定的插件，否则按扩展名路由。
///
/// 由系统「打开方式」直接调用时没有前端参与，所以这里自己收起主窗口。
pub(crate) fn open_file_with_plugin(
    app: &AppHandle,
    data: &Shared,
    path: &str,
    plugin: Option<&str>,
) -> Result<(), String> {
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .ok_or_else(|| format!("无法识别文件类型: {path}"))?;
    let plugin_id = match plugin {
        Some(id) => {
            let registry = data.registry.read();
            let p = registry
                .get(id)
                .ok_or_else(|| format!("插件未安装或清单无效: {id}"))?;
            if !p.manifest.file_types.iter().any(|t| t == &ext) {
                return Err(format!("插件 {id} 未声明打开 .{ext} 文件"));
            }
            id.to_string()
        }
        None => {
            let registry = data.registry.read();
            registry
                .plugins()
                .iter()
                .find(|p| p.enabled && p.manifest.file_types.iter().any(|t| t == &ext))
                .map(|p| p.id())
                .ok_or_else(|| format!("没有插件声明打开 .{ext} 文件"))?
        }
    };
    // 用户是为这个文件点的「打开方式」，等同于拖入：授权该插件读回这份文件
    data.file_grants
        .grant(&plugin_id, [PathBuf::from(path)]);
    windows::hide_main(app);
    open_plugin(app, data, &plugin_id, "open-file", path)?;
    Ok(())
}

/// 取插件声明的扩展名；空清单直接报错，避免写一堆没用的注册表项。
fn assoc_exts(data: &Shared, plugin: &str) -> Result<Vec<String>, String> {
    let registry = data.registry.read();
    let p = registry
        .get(plugin)
        .ok_or_else(|| format!("插件未安装或清单无效: {plugin}"))?;
    if p.manifest.file_types.is_empty() {
        return Err(format!("插件 {plugin} 没有在清单里声明 fileTypes"));
    }
    Ok(p.manifest.file_types.clone())
}

fn current_exe() -> Result<String, String> {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .map_err(|e| format!("取 exe 路径失败: {e}"))
}

/// 设置页「开机启动」开关的初始状态。事实来源是注册表本身，不问 `settings.json`。
///
/// 读注册表失败（极少见）时 `error` 带上原因，前端据此在说明行里提示，不倒推成"已开启"。
#[tauri::command]
pub fn autostart_status() -> serde_json::Value {
    let exe = current_exe().ok();
    let want = exe.as_deref().map(|e| {
        efto_core::autostart::command_line(std::path::Path::new(e))
    });
    let st = efto_core::autostart::state();
    json!({
        "available": efto_core::autostart::available(),
        "enabled": st.enabled,
        // 值存在但指向别的 exe：设置页提示"下次启动会被校准"
        "stale": st.enabled && want.is_some() && st.command.as_deref() != want.as_deref(),
        "command": st.command,
    })
}

/// 打开/关闭开机启动。`enabled=false` 只删 efto 自己写的 Run 值。
#[tauri::command]
pub fn set_autostart(enabled: bool) -> Result<serde_json::Value, String> {
    if !efto_core::autostart::available() {
        return Err("当前平台不支持开机启动".into());
    }
    if enabled {
        let exe = current_exe()?;
        let line = efto_core::autostart::command_line(std::path::Path::new(&exe));
        efto_core::autostart::set_command(&line).map_err(|e| e.to_string())?;
    } else {
        efto_core::autostart::clear().map_err(|e| e.to_string())?;
    }
    Ok(autostart_status())
}

/// 把插件的扩展名注册到系统「打开方式」（HKCU，免管理员，不改默认程序）。
#[tauri::command]
pub fn register_file_assoc(
    plugin: String,
    data: State<'_, Shared>,
) -> Result<Vec<state::PluginView>, String> {
    let exts = assoc_exts(&data, &plugin)?;
    let title = format!("{} (efto)", data.plugin_name(&plugin));
    let exe = current_exe()?;
    efto_core::apps::assoc::register(&plugin, &title, &exe, &exts)
        .map_err(|e| e.to_string())?;
    Ok(state::plugin_views(&data))
}

/// 取消注册：只删本插件写的项，不动 `.md` 键上的其他程序。
#[tauri::command]
pub fn unregister_file_assoc(
    plugin: String,
    data: State<'_, Shared>,
) -> Result<Vec<state::PluginView>, String> {
    let exts = assoc_exts(&data, &plugin)?;
    efto_core::apps::assoc::unregister(&plugin, &exts).map_err(|e| e.to_string())?;
    Ok(state::plugin_views(&data))
}

struct PluginSnapshot {
    root: std::path::PathBuf,
    version: String,
    has_backend: bool,
    has_ui: bool,
    main_entry: Option<std::path::PathBuf>,
    ui_rel: String,
    problems: Vec<String>,
}

fn theme_of() -> String {
    // 深色模式由 WebView2 的 prefers-color-scheme 决定；后端侧只提供提示值
    "light".into()
}

/// 单项热键的执行入口：热键回调可能在主线程，`run_action` 里有截图/平铺这类
/// 阻塞动作，统一挪到独立线程，失败只记日志（热键没有地方展示错误）。
pub(crate) fn run_tool_from_hotkey(app: &AppHandle, tool: &str) {
    let app = app.clone();
    let tool = tool.to_string();
    std::thread::spawn(move || {
        let data = app.state::<Shared>().inner().clone();
        if let Err(e) = run_action(&app, &data, &tool) {
            tracing::warn!("单项热键执行 {tool} 失败: {e}");
        }
    });
}

pub(crate) fn run_action(app: &AppHandle, data: &Shared, name: &str) -> Result<String, String> {
    match name {
        "settings" => {
            windows::show_settings(app);
            Ok("已打开设置".into())
        }
        "reindex" => {
            let report = data.rebuild();
            Ok(format!("索引已重建：{} 条应用", report.merged))
        }
        "open_plugin_dir" => {
            let dir = {
                let s = data.settings.lock();
                s.effective_plugin_dirs()
                    .first()
                    .cloned()
                    .unwrap_or_else(efto_core::fsutil::data_root)
            };
            if !dir.exists() {
                std::fs::create_dir_all(&dir).map_err(|e| format!("创建插件目录失败: {e}"))?;
            }
            efto_core::apps::launch::shell_open(&dir.to_string_lossy(), None)
                .map_err(|e| e.to_string())?;
            Ok(format!("已打开插件目录 {}", dir.display()))
        }
        "open_data_dir" => {
            let dir = efto_core::fsutil::data_root();
            efto_core::apps::launch::shell_open(&dir.to_string_lossy(), None)
                .map_err(|e| e.to_string())?;
            Ok(format!("已打开数据目录 {}", dir.display()))
        }
        "quit" => {
            let app = app.clone();
            std::thread::spawn(move || {
                app.state::<Shared>().flush_stores();
                app.state::<Shared>().runtime.lock().stop_all();
                app.exit(0);
            });
            Ok("正在退出".into())
        }
        "lock_screen" => {
            windows::hide_main(app);
            lock_workstation()?;
            Ok("已锁屏".into())
        }
        "clipboard" => {
            windows::show_clipboard(app);
            windows::hide_main(app);
            Ok("已打开剪贴板".into())
        }
        "tile_windows" => run_window_op(app, crate::tile::Op::Grid),
        "window_min_others" => run_window_op(app, crate::tile::Op::MinimizeOthers),
        "window_min_all" => run_window_op(app, crate::tile::Op::MinimizeAll),
        "window_half_left" => run_window_op(app, crate::tile::Op::HalfLeft),
        "window_half_right" => run_window_op(app, crate::tile::Op::HalfRight),
        "window_undo_tile" => run_window_op(app, crate::tile::Op::Undo),
        "shortcut_guide" => {
            windows::show_shortcuts(app);
            windows::hide_main(app);
            Ok("已打开快捷键指南".into())
        }
        "system_status" => {
            windows::show_sysstat(app);
            windows::hide_main(app);
            Ok("已打开系统状态".into())
        }
        "snippets" => {
            windows::show_settings(app);
            let _ = app.emit_to(
                tauri::EventTarget::window(windows::SETTINGS_LABEL),
                "settings:page",
                "snippets",
            );
            windows::hide_main(app);
            Ok("已打开片段设置".into())
        }
        "universal_actions" => {
            crate::universal::from_clipboard(app);
            windows::hide_main(app);
            Ok("已打开通用动作".into())
        }
        "file_buffer" => {
            windows::show_files(app);
            windows::hide_main(app);
            Ok("已打开文件缓冲".into())
        }
        "color_picker" => {
            windows::close_screenshot_overlays(app);
            let shot = capture_after_hiding_main(app)?;
            *data.shot.lock() = Some(shot.clone());
            if let Err(e) = windows::open_color_picker_overlay(app, &shot) {
                *data.shot.lock() = None;
                return Err(e);
            }
            Ok("移动光标取色，单击复制色值".into())
        }
        "sticky_note" => {
            let note = {
                let mut store = data.notes.lock();
                let note = store.create();
                store.save();
                note
            };
            windows::open_note(app, &note, true)?;
            windows::hide_main(app);
            Ok("已新建便签".into())
        }
        "command_hint" => Ok("输入要执行的命令".into()),
        "websearch_hint" => Ok("在触发词后加空格和关键词，例如 g rust".into()),
        "screenshot" => {
            windows::close_color_picker_overlay(app);
            // 新一次截图会话：清掉上一次的控件识别降级，重新允许 smart
            data.shot_detect.lock().reset();
            // 上一次长截图还没收尾时先叫停，避免它把新的覆盖层截进结果
            if let Some(lc) = data.long_capture.lock().as_ref() {
                lc.request_stop();
            }
            let shot = capture_after_hiding_main(app)?;
            // 覆盖层页面会立刻调 screenshot_begin 取图，所以先存再开窗
            *data.shot.lock() = Some(shot.clone());
            windows::open_screenshot_overlay(app, &shot)?;
            // 截图期间主窗口必须一直收着：会话中万一又被显示出来就重新收起
            // （插件输出、单实例转发等都可能在会话里请求显示主窗口）。
            let app2 = app.clone();
            let _ = std::thread::Builder::new()
                .name("shot-guard".into())
                .spawn(move || {
                    for tick in 0..300 {
                        std::thread::sleep(std::time::Duration::from_millis(200));
                        if !windows::screenshot_session_active(&app2) {
                            break;
                        }
                        let Some(w) = app2.get_webview_window(windows::MAIN_LABEL) else {
                            break;
                        };
                        if w.is_visible().unwrap_or(false) {
                            tracing::warn!(
                                "截图会话中主窗口又显示了（{}ms 后），重新收起",
                                (tick + 1) * 200
                            );
                            windows::hide_main(&app2);
                        }
                    }
                });
            Ok("拖拽选择截图区域".into())
        }
        other => Err(format!("未知指令: {other}")),
    }
}

/// 收起搜索框并抓一张整屏图（截图与颜色提取器共用）。
fn capture_after_hiding_main(app: &AppHandle) -> Result<crate::screenshot::Shot, String> {
    // Windows 全局热键通常无需收起主窗，立即冻结，避免短暂弹窗在等待中消失。
    #[cfg(windows)]
    if !windows::main_visible(app) {
        return crate::screenshot::capture_virtual_screen();
    }
    // 先把搜索框收起来，否则它会被截进图里（拍进去就再也去不掉了）。
    //
    // 判据必须是**窗口服务器**，不是 `is_visible()`：后者在 `orderOut`
    // 之后立刻为假，但合成器还要再画一两帧——用户看到的正是"截图里
    // 带着启动器"。最多等 600ms，之后无条件继续（宁可拍到也不能不响应）。
    windows::hide_main(app);
    // `hide_main` 在主线程上同步把窗口挪出屏 + orderOut，随后等 AppKit 确认
    // 不可见（通常第一次就过）。**不能**按窗口服务器的在屏列表来等：
    // 实测有环境里 orderOut 之后服务器仍把窗口列在旧位置好几分钟，
    // 那条记录只是簿记滞后，画面早就不画了——照它等会一直等到超时。
    for _ in 0..60 {
        if !windows::main_visible(app) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // orderOut 到合成器真正重绘这块屏之间还有一帧间隙
    std::thread::sleep(std::time::Duration::from_millis(150));
    let shot = crate::screenshot::capture_virtual_screen()?;
    // 窗口服务器仍把主窗口画在画面上时（AppKit 已 orderOut、服务器表面状态
    // 卡住），普通显示器捕获会把启动器拍进底图。改从"主窗口之下"合成：
    // 这样拍不到它，代价是同一层之上的系统菜单栏也不在结果里。
    #[cfg(target_os = "macos")]
    let shot = if windows::main_on_screen(app) {
        tracing::warn!("主窗口已收起但窗口服务器仍画着：{}", windows::main_state(app));
        match windows::main_window_number(app)
            .map(crate::screenshot::capture_virtual_screen_below)
        {
            Some(Ok(alt)) => alt,
            Some(Err(e)) => {
                tracing::warn!("按下层合成重抓失败，退回普通捕获: {e}");
                shot
            }
            None => shot,
        }
    } else {
        shot
    };
    Ok(shot)
}

/// 窗口操作统一入口：先执行再隐藏搜索框。
///
/// 顺序不能反：hide_main 会把主窗口挪到屏幕外，之后
/// MonitorFromWindow 就找不到搜索框所在的那块屏了。
fn run_window_op(app: &AppHandle, op: crate::tile::Op) -> Result<String, String> {
    #[cfg(windows)]
    let main_hwnd = app
        .get_webview_window(windows::MAIN_LABEL)
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);
    #[cfg(not(windows))]
    let main_hwnd = None;
    let report = crate::tile::run_op(main_hwnd, op, false)?;
    windows::hide_main(app);
    Ok(report.message)
}

#[cfg(windows)]
pub(crate) fn lock_workstation() -> Result<(), String> {
    use windows_sys::Win32::System::Shutdown::LockWorkStation;
    if unsafe { LockWorkStation() } == 0 {
        return Err("锁屏失败：系统拒绝了 LockWorkStation（需要交互式登录会话）".into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn lock_workstation() -> Result<(), String> {
    // 显示器睡眠即锁定（"唤醒后立即需要密码"由系统设置保证）。pmset 是系统自带工具，
    // 固定参数无用户输入，直接 spawn（同 shell_open 的先例），不走 exec 白名单。
    std::process::Command::new("pmset")
        .arg("displaysleepnow")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("锁屏失败：pmset displaysleepnow：{e}"))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn lock_workstation() -> Result<(), String> {
    Err("锁屏仅支持 Windows / macOS".into())
}

#[tauri::command]
pub fn refresh_index(data: State<'_, Shared>) -> ScanReport {
    data.rebuild()
}

#[tauri::command]
pub fn index_status(data: State<'_, Shared>) -> serde_json::Value {
    let report = data.report.lock().clone();
    let watch = data.index_watch.lock().clone();
    serde_json::json!({
        "apps": data.index.read().len(),
        "plugins": data.registry.read().len(),
        "report": report,
        // 变更监听状态：watching=false 表示已回退定时/手动策略，last_error 说明原因
        "watch": {
            "watching": watch.watching,
            "last_error": watch.last_error,
            "last_generation": watch.last_generation,
            "last_count": watch.last_count,
        },
    })
}

#[tauri::command]
pub fn list_plugins(data: State<'_, Shared>) -> Vec<state::PluginView> {
    state::plugin_views(&data)
}

// ---------- 插件权限授权（spec 2026-12-26-plugin-grants） ----------

/// 设置页用的权限状态：每个插件的来源、声明范围、当前批准范围与待审状态。
#[derive(Debug, Clone, serde::Serialize)]
pub struct PluginGrantsView {
    pub plugin: String,
    pub name: String,
    pub version: String,
    pub root: String,
    /// 内容摘要（sha256，供页面显示"内容已变化"）
    pub digest: String,
    /// 清单声明的权限（`permissions`）；空 = 旧插件（待审）
    pub declared: Vec<String>,
    /// 当前摘要下已批准的能力
    pub granted: Vec<String>,
    pub trust_source: String,
    /// 实际加载目录通过可信来源校验
    pub default_granted: bool,
    /// 当前是否按可信默认范围开放全部声明权限
    pub default_open: bool,
    /// 用户显式撤销过（跨内容摘要保持，直到重新确认）
    pub revoked: bool,
    /// 待审：没有声明任何权限，或内容变了需要重新确认
    pub pending_review: bool,
    /// 待审原因（面前展示的迁移说明）
    pub reason: String,
    /// 每个声明能力的中文说明（安装 / 授权页展示「请求范围」）
    pub scope: Vec<(String, String)>,
}

fn plugin_grants_view(data: &Shared) -> Vec<PluginGrantsView> {
    let mut out: Vec<PluginGrantsView> = Vec::new();
    type Row = (
        String,
        String,
        String,
        std::path::PathBuf,
        Vec<efto_core::plugins::Permission>,
        bool,
    );
    let descriptors: Vec<Row> = {
        let reg = data.registry.read();
        reg.plugins()
            .iter()
            .map(|d| {
                (
                    d.id(),
                    d.manifest.name.clone(),
                    d.manifest.version.clone(),
                    d.root.clone(),
                    d.manifest.permissions.clone(),
                    d.manifest.permissions_declared,
                )
            })
            .collect()
    };
    for (id, name, version, root, declared, declared_present) in descriptors {
        data.invalidate_grant_digest(Some(&id));
        let digest = data.grant_digest(&id, &root);
        let revoked = data.plugin_grants.lock().is_revoked(&id);
        let decision = data.permission_decision(&id,&root,&digest,&declared,declared_present);
        let (decision,failure)=crate::plugin_trust::Decision::for_display(decision);
        let default_granted=decision.trusted();
        let default_open = decision.default_open;
        let granted = decision.granted;
        let (pending_review, reason) = match decision.review {
            efto_core::plugins::grants::GrantReview::None => (false, String::new()),
            efto_core::plugins::grants::GrantReview::Undeclared => (
                true,
                "旧版插件未声明 permissions：先在清单里按需列出能力（迁移说明：network / exec / file / clipboard / context / ui），再在 设置 → 插件 确认范围；在此之前它的受控能力一律被拒绝，不会静默放行".to_string(),
            ),
            efto_core::plugins::grants::GrantReview::Revoked => (
                true,
                "已撤销该插件的授权：重新勾选并确认后它的能力才可用".to_string(),
            ),
            efto_core::plugins::grants::GrantReview::DigestChanged => (
                true,
                "插件内容已变化（升级或被替换）：旧授权不继承，请重新确认请求范围".to_string(),
            ),
            efto_core::plugins::grants::GrantReview::NotGranted => (
                true,
                "尚未确认该插件的请求范围：逐项批准后它的能力才可用".to_string(),
            ),
        };
        out.push(PluginGrantsView {
            plugin: id,
            name,
            version,
            root: root.to_string_lossy().to_string(),
            digest,
            declared: declared.iter().map(|p| p.as_str().to_string()).collect(),
            granted: granted.iter().map(|p| p.as_str().to_string()).collect(),
            default_granted,
            default_open,
            revoked,
            pending_review,
            reason: failure.unwrap_or(reason),
            trust_source: decision.source.to_string(),
            scope: declared
                .iter()
                .map(|p| (p.as_str().to_string(), p.describe().to_string()))
                .collect(),
        });
    }
    out.sort_by(|a, b| a.plugin.cmp(&b.plugin));
    out
}

/// 列出所有插件的权限状态（设置 → 插件 用）。
#[tauri::command]
pub fn list_plugin_grants(data: State<'_, Shared>) -> Vec<PluginGrantsView> {
    plugin_grants_view(&data)
}

/// 敏感设置类命令的调用方校验：只允许宿主自己的窗口（设置页 / 主窗口）。
///
/// 插件 UI 页面可以 invoke 任意自定义命令（capabilities 只约束插件自带 API 的白名单），
/// 所以「授权 / 撤销授权 / 改插件源」这类命令必须自己确认调用方不是插件窗口 ——
/// 否则一个被授权了 `file` 的插件就能给自己加 `exec`。
fn require_host_window(window: &tauri::WebviewWindow) -> Result<(), String> {
    require_host_label(window.label())
}

/// 纯函数部分（可单测）：插件窗口 label 一律拒绝。
fn require_host_label(label: &str) -> Result<(), String> {
    if label.starts_with(crate::windows::UI_PREFIX) || label == crate::plugin_view::VIEW_LABEL {
        return Err(format!("插件窗口 {label} 不能调用宿主设置命令"));
    }
    Ok(())
}

/// 批准某插件的能力范围（整份替换）。
#[tauri::command]
pub fn approve_plugin_grants(
    plugin: String,
    granted: Vec<String>,
    window: tauri::WebviewWindow,
    data: State<'_, Shared>,
) -> Result<(), String> {
    require_host_window(&window)?;
    let plugin = plugin.trim().to_string();
    let (root, declared) = {
        let reg = data.registry.read();
        let d = reg
            .get(&plugin)
            .ok_or_else(|| format!("未知插件: {plugin}"))?;
        (d.root.clone(), d.manifest.permissions.clone())
    };
    // 只能批准清单里声明过的能力：调用方伪造 extra 一律拒绝
    let mut perms: Vec<efto_core::plugins::Permission> = Vec::new();
    for raw in &granted {
        let p = efto_core::plugins::Permission::parse(raw)?;
        if !declared.contains(&p) {
            return Err(format!(
                "插件 {plugin} 没有声明权限 {}，不能授权",
                p.as_str()
            ));
        }
        if !perms.contains(&p) {
            perms.push(p);
        }
    }
    data.approve_plugin_grants(&plugin, &root, &declared, &perms)?;
    // 授权变更后下次能力检查立即用新记录（摘要已按当前内容算好）
    Ok(())
}

/// 撤销某插件的全部授权。
#[tauri::command]
pub fn revoke_plugin_grants(
    plugin: String,
    window: tauri::WebviewWindow,
    data: State<'_, Shared>,
) -> Result<bool, String> {
    require_host_window(&window)?;
    data.revoke_plugin_grants(plugin.trim())
}

/// 设置某个插件命令的自定义触发词（空字符串 = 删除，恢复清单原词）。
///
/// 与原词并存：两个词都能搜到；命中后仍然按原始 `cmd` 唤醒插件，插件无感。
#[tauri::command]
pub fn set_plugin_cmd_alias(
    plugin: String,
    cmd: String,
    alias: String,
    data: State<'_, Shared>,
) -> Result<String, String> {
    let alias = alias.trim().to_string();
    if alias.chars().any(char::is_whitespace) {
        return Err("触发词不能包含空格".into());
    }
    if alias.chars().count() > 24 {
        return Err("触发词最多 24 个字符".into());
    }
    let plugin = plugin.trim().to_string();
    // 先确认命令真实存在，避免手改 settings.json 留下永远匹配不上的死键
    let exists = data
        .registry
        .read()
        .get(&plugin)
        .map(|p| p.manifest.cmds.iter().any(|c| c.cmd == cmd))
        .unwrap_or(false);
    if !exists {
        return Err(format!("插件 {plugin} 里没有命令 {cmd}"));
    }
    let aliases = {
        let mut settings = data.settings.lock();
        let drop_plugin = {
            let entry = settings.cmd_aliases.entry(plugin.clone()).or_default();
            if alias.is_empty() {
                entry.remove(&cmd);
            } else {
                entry.insert(cmd.clone(), alias.clone());
            }
            entry.is_empty()
        };
        if drop_plugin {
            settings.cmd_aliases.remove(&plugin);
        }
        settings.save().map_err(|e| e.to_string())?;
        settings.cmd_aliases.clone()
    };
    data.registry.write().set_cmd_aliases(aliases);
    Ok(alias)
}

/// 启用 / 停用一个插件。
///
/// 停用写进设置里的停用名单：立即释放已加载的 isolate，并从搜索与唤起入口消失，
/// 但目录与清单保留（设置页要能重新启用）。启用后重新发现，下次唤起时按需加载。
#[tauri::command]
pub fn set_plugin_enabled(
    plugin: String,
    enabled: bool,
    app: AppHandle,
    data: State<'_, Shared>,
) -> Result<Vec<state::PluginView>, String> {
    let plugin = plugin.trim().to_string();
    // 只接受已安装的插件，避免手改 settings.json 留下永远匹配不上的死条目
    let known = data
        .registry
        .read()
        .plugins()
        .iter()
        .any(|p| p.id().eq_ignore_ascii_case(&plugin));
    if !known {
        return Err(format!("插件未安装: {plugin}"));
    }
    {
        let mut settings = data.settings.lock();
        settings
            .disabled_plugins
            .retain(|id| !id.eq_ignore_ascii_case(&plugin));
        if !enabled {
            settings.disabled_plugins.push(plugin.clone());
        }
        settings.save().map_err(|e| e.to_string())?;
    }
    if !enabled {
        // 先收插件自己的窗口（此时 isolate 还活着，能收到 ui_closed 收尾）
        windows::close_plugin_ui(&app, &plugin, "");
        // 停用即让它的传递引用失效（spec 2026-12-26-plugin-pipeline 边界）
        crate::pipeline::drop_plugin(&data, &plugin);
    }
    data.reload_plugins();
    Ok(state::plugin_views(&data))
}

#[tauri::command]
pub fn open_settings(app: AppHandle) {
    windows::show_settings(&app);
}

/// Deep link is UI navigation only. Network checks still require the user's click.
#[tauri::command]
pub fn open_update_center(app: AppHandle) {
    windows::show_settings(&app);
    let _ = app.emit("official-update:open", ());
}

#[tauri::command]
pub fn official_update_state(window: tauri::WebviewWindow) -> Result<serde_json::Value, String> {
    require_host_window(&window)?;
    crate::official_update::snapshot(&crate::official_update::root(), env!("CARGO_PKG_VERSION"))
}

#[tauri::command]
pub async fn official_update_check(window: tauri::WebviewWindow, automatic: Option<bool>) -> Result<serde_json::Value, String> {
    require_host_window(&window)?;
    let auto = automatic.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        crate::official_update::check(&crate::official_update::Service::new(env!("CARGO_PKG_VERSION")), env!("CARGO_PKG_VERSION"), auto)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn official_update_download(window: tauri::WebviewWindow, name: String, permissions: Option<Vec<String>>, data: State<'_, Shared>) -> Result<serde_json::Value, String> {
    require_host_window(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let service = crate::official_update::Service::new(env!("CARGO_PKG_VERSION"));
        crate::official_update::approve_asset(&service, &name, permissions.as_deref())?;
        crate::official_update::stage(&service, &[name], &Default::default())
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn official_update_discard(window: tauri::WebviewWindow) -> Result<serde_json::Value, String> {
    require_host_window(&window)?;
    tauri::async_runtime::spawn_blocking(|| crate::official_update::discard_staged(&crate::official_update::Service::new(env!("CARGO_PKG_VERSION")), env!("CARGO_PKG_VERSION"))).await.map_err(|e| e.to_string())?
}

fn drain_and_exit_for_update(app: &AppHandle, data: &Shared, root: std::path::PathBuf, plan: crate::official_update::RebootPlan) -> Result<(), String> {
    crate::windows::mark_update_busy(true);
    if let Err(e) = crate::update_apply::wait_helper_ready(&root, &plan.token, std::time::Duration::from_secs(12)) {
        crate::windows::mark_update_busy(false);
        let _ = crate::update_apply::cancel_handoff(&root, &plan, &e);
        return Err(e);
    }
    let pending = data.runtime.lock().stop_all_checked(std::time::Duration::from_secs(4));
    if !pending.is_empty() {
        data.runtime.lock().resume();
        crate::windows::mark_update_busy(false);
        let e = format!("插件 {} 尚未退出，未切换程序；请稍后重试", pending.join("、"));
        let _ = crate::update_apply::cancel_handoff(&root, &plan, &e);
        return Err(e);
    }
    if let Err(why) = data.flush_stores_checked() {
        data.runtime.lock().resume();
        crate::windows::mark_update_busy(false);
        let e = format!("插件数据未能保存（{why}），未退出程序、未改动文件");
        let _ = crate::update_apply::cancel_handoff(&root, &plan, &e);
        return Err(e);
    }
    if let Err(e) = crate::update_apply::publish_handoff(&root, &plan) {
        data.runtime.lock().resume();
        crate::windows::mark_update_busy(false);
        let _ = crate::update_apply::cancel_handoff(&root, &plan, &e);
        return Err(e);
    }
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub fn official_update_apply(window: tauri::WebviewWindow, app: AppHandle, data: State<'_, Shared>, defer: Option<bool>) -> Result<serde_json::Value, String> {
    require_host_window(&window)?;
    let root = crate::official_update::root();
    let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).ok_or("无法确定当前程序目录")?;
    crate::update_apply::prepare_plan(&root, &exe, env!("CARGO_PKG_VERSION"), defer.unwrap_or(false))?;
    if defer == Some(true) { return Ok(serde_json::json!({"deferred":true})); }
    let plan = crate::official_update::read_state(&root)?.reboot.ok_or("更新计划未落盘")?;
    if let Err(e) = crate::update_apply::spawn_helper(&exe.join("efto.exe"), &root, false, true) {
        let _ = crate::update_apply::cancel_handoff(&root, &plan, &e);
        return Err(e);
    }
    let data2 = data.inner().clone();
    std::thread::spawn(move || {
        if let Err(e) = drain_and_exit_for_update(&app, &data2, root, plan) {
            tracing::warn!("更新退出已取消: {e}");
            let _ = app.emit("official-update:changed", serde_json::json!({"error": e}));
        }
    });
    Ok(serde_json::json!({"queued":true}))
}

#[tauri::command]
pub fn official_update_rollback(window: tauri::WebviewWindow, app: AppHandle, data: State<'_, Shared>) -> Result<serde_json::Value, String> {
    require_host_window(&window)?;
    let root = crate::official_update::root();
    let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).ok_or("无法确定当前程序目录")?;
    crate::update_apply::prepare_rollback(&root, &exe, env!("CARGO_PKG_VERSION"), None)?;
    let plan = crate::official_update::read_state(&root)?.reboot.ok_or("恢复计划未落盘")?;
    if let Err(e) = crate::update_apply::spawn_helper(&exe.join("efto.exe"), &root, true, true) {
        let _ = crate::update_apply::cancel_handoff(&root, &plan, &e);
        return Err(e);
    }
    let data2 = data.inner().clone();
    std::thread::spawn(move || {
        if let Err(e) = drain_and_exit_for_update(&app, &data2, root, plan) {
            tracing::warn!("回退退出已取消: {e}");
            let _ = app.emit("official-update:changed", serde_json::json!({"error": e}));
        }
    });
    Ok(serde_json::json!({"queued":true}))
}

/// 导入插件包（目录或 `.zip`，包内可有多个插件），导入后立即重建注册表。
#[tauri::command]
pub fn import_plugin(
    path: String,
    data: State<'_, Shared>,
) -> Result<efto_core::plugins::ImportBatch, String> {
    let target_root = efto_core::fsutil::data_root().join("plugins");
    let report = efto_core::plugins::import_path(std::path::Path::new(path.trim()), &target_root)
        .map_err(|e| e.to_string())?;
    // 本地导入也记录来源类型与内容摘要（spec 2026-12-26-plugin-distribution 行为约定 1）
    for p in &report.imported {
        crate::source::record_local_install(
            &p.name,
            &p.version,
            &p.target,
            path.trim(),
        );
    }
    if !report.imported.is_empty() {
        let visible: Vec<_> = { data.registry.read().plugins().iter().map(|p| (p.id(), p.manifest.version.clone(), p.root.clone(), p.manifest.permissions.iter().map(|p| p.as_str().to_string()).collect())).collect() };
        let _ = crate::official_update::refresh_receipts(&crate::official_update::Service::new(env!("CARGO_PKG_VERSION")), &visible);
    }
    data.rebuild();
    Ok(report)
}

/// 打开系统选择框，返回插件来源路径（`.zip` 文件或插件目录）；取消返回 `None`。
///
/// rfd 是阻塞式对话框，放到阻塞线程池里跑，避免卡住 Tauri 的异步运行时。
#[tauri::command]
pub async fn pick_plugin_source(
    kind: String,
    window: tauri::WebviewWindow,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || -> Result<Option<String>, String> {
        let dialog = rfd::FileDialog::new().set_parent(&window);
        let picked = match kind.as_str() {
            "file" => dialog
                .set_title("选择插件 .zip 包")
                .add_filter("插件压缩包", &["zip"])
                .pick_file(),
            "dir" => dialog.set_title("选择插件目录").pick_folder(),
            _ => return Err(format!("未知的选择类型：{kind}")),
        };
        Ok(picked.map(|p| p.to_string_lossy().to_string()))
    })
    .await
    .map_err(|e| format!("文件选择框失败：{e}"))?
}

#[tauri::command]
pub async fn pick_index_dir(
    window: tauri::WebviewWindow,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_parent(&window)
            .set_title("选择要加入索引的目录")
            .pick_folder()
            .map(|p| p.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| format!("文件选择框失败：{e}"))
}

/// 选截图保存目录：只返回路径，不做任何索引操作。
#[tauri::command]
pub async fn pick_shot_dir(
    window: tauri::WebviewWindow,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_parent(&window)
            .set_title("选择截图保存目录")
            .pick_folder()
            .map(|p| p.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| format!("文件选择框失败：{e}"))
}

#[tauri::command]
pub fn open_plugin_dir(app: AppHandle, data: State<'_, Shared>) -> Result<String, String> {
    run_action(&app, &data, "open_plugin_dir")
}

#[tauri::command]
pub fn open_data_dir(app: AppHandle, data: State<'_, Shared>) -> Result<String, String> {
    run_action(&app, &data, "open_data_dir")
}

// ---------- 截图 ----------

#[derive(Debug, Clone, serde::Serialize)]
pub struct ShotInfo {
    /// Windows 单个覆盖层跨屏，工作区按图内物理像素返回。
    #[cfg(windows)]
    pub work_areas: Vec<(i32, i32, u32, u32)>,
    /// 整屏 PNG 的 data URL，选区窗口用它当背景
    pub data_url: String,
    pub width: u32,
    pub height: u32,
    /// 覆盖层窗口在截图坐标系里的偏移与跨度（物理像素）。
    /// macOS 上窗口会被菜单栏下推、跨屏摆放也未必对齐图原点——
    /// 前端按这四个值换算选区：图内坐标 = 窗口坐标 × (跨度/窗口宽) + 偏移。
    pub off_x: i32,
    pub off_y: i32,
    pub view_w: u32,
    pub view_h: u32,
}

/// 选区窗口启动后取回被截的整屏图。`window` 是发起调用的覆盖层窗口（mac 上
/// 每屏一个），偏移/跨度按它在图内的实际位置换算。
#[tauri::command]
pub fn screenshot_begin(
    window: tauri::WebviewWindow,
    data: State<'_, Shared>,
) -> Result<ShotInfo, String> {
    let shot = data.shot.lock();
    let shot = shot.as_ref().ok_or("没有待裁剪的截图")?;
    let (off_x, off_y, view_w, view_h) = overlay_mapping(&window, shot)?;
    Ok(ShotInfo {
        #[cfg(windows)]
        work_areas: window.available_monitors().unwrap_or_default().iter().map(|m| {
            let a = m.work_area();
            (a.position.x - shot.origin_x, a.position.y - shot.origin_y,
             a.size.width, a.size.height)
        }).collect(),
        data_url: crate::screenshot::data_url(&shot.to_image()?)?,
        width: shot.width,
        height: shot.height,
        off_x,
        off_y,
        view_w,
        view_h,
    })
}

/// 覆盖层窗口在截图坐标系里的偏移与跨度（图内物理像素）。
///
/// 图坐标 = 全局点 × 主屏 scale；窗口的物理坐标按**本窗** scale 记，
/// 混合缩放多屏下二者不同源，先换算到同一单位再作差。
fn overlay_mapping(
    window: &tauri::WebviewWindow,
    shot: &crate::screenshot::Shot,
) -> Result<(i32, i32, u32, u32), String> {
    // macOS：覆盖层是"每屏一窗"，窗口就是从 `displays()[idx]` 摆出来的，映射
    // 直接按显示器矩形算。**不读窗口几何**——tao 的 outer_position/inner_size
    // 是 async setter 的快照、scale_factor 在 1x 屏上还会报成主屏的 2.0，
    // "点击瞬间对、一会后偏移"就是读了过期几何（补偿量按旧位置算）。
    #[cfg(target_os = "macos")]
    if let Some(m) = display_mapping(window.label(), shot) {
        return Ok(m);
    }
    let pos = window
        .outer_position()
        .map_err(|e| format!("取截图窗口位置失败: {e}"))?;
    let size = window
        .inner_size()
        .map_err(|e| format!("取截图窗口尺寸失败: {e}"))?;
    #[cfg(target_os = "macos")]
    let k = crate::tile::ax::display_scale() / window.scale_factor().unwrap_or(1.0);
    #[cfg(not(target_os = "macos"))]
    let k = 1.0f64;
    Ok((
        (pos.x as f64 * k).round() as i32 - shot.origin_x,
        (pos.y as f64 * k).round() as i32 - shot.origin_y,
        ((size.width as f64 * k).round() as u32).max(1),
        ((size.height as f64 * k).round() as u32).max(1),
    ))
}

/// macOS 覆盖层窗口 → 图内偏移/跨度，按标签里的显示器下标查 `displays()`。
///
/// 图坐标口径是"点 × 主屏 scale"，与 [`crate::screenshot::capture_virtual_screen`]
/// 的合成槽位一致；窗口几何由 `open_screenshot_overlay` 直接对 NSWindow 设定，
/// 与之同源，因此这里是确定性映射而不是读回。
#[cfg(target_os = "macos")]
fn display_mapping(label: &str, shot: &crate::screenshot::Shot) -> Option<(i32, i32, u32, u32)> {
    let rest = label
        .strip_prefix(crate::windows::SCREENSHOT_LABEL)
        .or_else(|| label.strip_prefix(crate::windows::COLOR_PICKER_LABEL))?;
    let idx: usize = rest.strip_prefix('-')?.parse().ok()?;
    let displays = crate::tile::ax::displays();
    let (_, r) = displays.get(idx)?;
    let s = crate::tile::ax::display_scale();
    Some((
        (r.x as f64 * s).round() as i32 - shot.origin_x,
        (r.y as f64 * s).round() as i32 - shot.origin_y,
        ((r.width as f64 * s).round() as u32).max(1),
        ((r.height as f64 * s).round() as u32).max(1),
    ))
}

/// 覆盖层窗口落位后偏移会变（异步摆放、菜单栏约束重算都会挪窗口）——
/// 前端轮询/提交前刷新用的轻量版 [`screenshot_begin`]（不带整图）。
#[tauri::command]
pub fn screenshot_offset(
    window: tauri::WebviewWindow,
    data: State<'_, Shared>,
) -> Result<serde_json::Value, String> {
    let shot = data.shot.lock();
    let shot = shot.as_ref().ok_or("截图已失效，请重新开始")?;
    let (off_x, off_y, view_w, view_h) = overlay_mapping(&window, shot)?;
    Ok(serde_json::json!({
        "off_x": off_x, "off_y": off_y, "view_w": view_w, "view_h": view_h,
    }))
}

/// 完成截图。`x/y/w/h` 是相对该显示器的**物理像素**。
/// `overlay` 是前端标注层合成的 PNG data URL：有标注时整张图以它为准
/// （钉图的摆放位置仍按选区的 `x/y` 计算）。
#[tauri::command]
pub fn screenshot_finish(
    action: String,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    overlay: Option<String>,
    app: AppHandle,
    data: State<'_, Shared>,
) -> Result<String, String> {
    let shot = data.shot.lock().clone().ok_or("截图已失效，请重新开始")?;
    let img = match overlay {
        Some(url) => crate::screenshot::overlay_png(&url)?,
        None => shot.crop(x, y, w, h)?,
    };
    let settings = data.settings.lock().clone();
    let now = chrono::Local::now();
    let result = match action.as_str() {
        "copy" => {
            copy_image(&img)?;
            windows::close_screenshot_overlays(&app);
            if settings.shot_also_save_on_copy {
                match save_shot_image(&settings, &img, &settings.shot_name_template, now) {
                    Ok((path, note)) => Ok(with_shot_note(
                        format!("已复制到剪贴板，并保存到 {}", path.display()),
                        note,
                    )),
                    Err(e) => Ok(format!("已复制到剪贴板（保存失败：{e}）")),
                }
            } else {
                Ok("已复制到剪贴板".into())
            }
        }
        "ocr" => {
            // OCR 插件未安装/停用/无入口时直接报错，覆盖层保留，用户可改点复制或取消。
            let has_plugin = {
                let registry = data.registry.read();
                registry.get("ocr").map(|p| p.has_backend() || p.has_ui()).unwrap_or(false)
            };
            if !has_plugin {
                return Err("OCR 插件未安装或不可用".into());
            }
            let dir = std::env::temp_dir().join("efto");
            std::fs::create_dir_all(&dir).map_err(|e| format!("创建临时目录失败: {e}"))?;
            let path = dir.join(format!("shot-ocr-{}.png", now.timestamp_millis()));
            std::fs::write(&path, crate::screenshot::png_bytes(&img)?)
                .map_err(|e| format!("写入临时图片失败: {e}"))?;
            let path = path.to_string_lossy().to_string();
            // 唤起插件成功后才关覆盖层：启动失败时截图区保留，用户可重试或改点复制/取消。
            match open_plugin(&app, &data, "ocr", "ocr", &path) {
                Ok(_out) => {
                    windows::close_screenshot_overlays(&app);
                    Ok("已送入 OCR".into())
                }
                Err(e) => Err(e),
            }
        }
        "save" => {
            let (path, note) =
                save_shot_image(&settings, &img, &settings.shot_name_template, now)?;
            windows::close_screenshot_overlays(&app);
            Ok(with_shot_note(
                format!("已保存到 {}", path.display()),
                note,
            ))
        }
        "pin" => {
            let id = pin_new_id();
            let dir = pins_dir();
            std::fs::create_dir_all(&dir).map_err(|e| format!("创建钉图目录失败: {e}"))?;
            std::fs::write(
                dir.join(format!("{id}.png")),
                crate::screenshot::png_bytes(&img)?,
            )
            .map_err(|e| format!("保存钉图失败: {e}"))?;
            windows::open_pin(
                &app,
                &id,
                img.width(),
                img.height(),
                shot.origin_x + x,
                shot.origin_y + y,
            )?;
            windows::close_screenshot_overlays(&app);
            if settings.shot_also_save_on_copy {
                match save_shot_image(&settings, &img, &settings.shot_name_template, now) {
                    Ok((path, note)) => Ok(with_shot_note(
                        format!("已钉在屏幕上，并保存到 {}", path.display()),
                        note,
                    )),
                    Err(e) => Ok(format!("已钉在屏幕上（保存失败：{e}）")),
                }
            } else {
                Ok("已钉在屏幕上".into())
            }
        }
        other => Err(format!("未知截图动作: {other}")),
    };
    // 成功就把整屏图释放掉（4K 下 33MB）；失败保留，方便用户重试
    if result.is_ok() {
        *data.shot.lock() = None;
    }
    result
}

/// 截图选区：识别鼠标下的窗口/界面元素。
///
/// 前端传入图内物理像素 `x/y`（与选区 `sel` 同一套换算），命令加上 `Shot` 原点转成
/// 虚拟桌面全局物理坐标后交给 `detect::detect_at`，返回时再减掉原点换回图内物理像素。
/// `mode` 为 `off | window | smart`，缺省时读当前设置；会话级降级状态保存在 `shot_detect`。
#[tauri::command]
pub fn shot_detect(
    x: i32,
    y: i32,
    mode: Option<String>,
    data: State<'_, Shared>,
) -> crate::detect::DetectOutcome {
    let origin = match data.shot.lock().as_ref() {
        Some(s) => (s.origin_x, s.origin_y),
        None => return crate::detect::DetectOutcome::none(),
    };
    let requested = match mode.as_deref() {
        Some(raw) => efto_core::config::ShotDetectMode::from_raw(raw),
        None => data.settings.lock().shot_detect_mode,
    };
    let mut session = data.shot_detect.lock();
    let mut outcome = crate::detect::detect_at(origin.0 + x, origin.1 + y, requested, &mut session);
    if outcome.rect.kind != crate::detect::DetectKind::None {
        outcome.rect.x -= origin.0;
        outcome.rect.y -= origin.1;
    }
    outcome
}

#[tauri::command]
pub fn screenshot_cancel(app: AppHandle, data: State<'_, Shared>) -> Result<(), String> {
    if let Some(lc) = data.long_capture.lock().as_ref() {
        lc.request_stop();
    }
    *data.shot.lock() = None;
    windows::close_screenshot_overlays(&app);
    Ok(())
}

/// 颜色提取器：把色值写进剪贴板并关掉覆盖层。
#[tauri::command]
pub fn color_picker_finish(
    color: String,
    app: AppHandle,
    data: State<'_, Shared>,
) -> Result<String, String> {
    let color = color.trim().to_string();
    if color.is_empty() {
        return Err("色值为空".into());
    }
    crate::host::copy_text(&color).map_err(|e| e.to_string())?;
    *data.shot.lock() = None;
    windows::close_color_picker_overlay(&app);
    Ok(format!("已复制 {color}"))
}

#[tauri::command]
pub fn color_picker_cancel(app: AppHandle, data: State<'_, Shared>) {
    *data.shot.lock() = None;
    windows::close_color_picker_overlay(&app);
}

/// 长截图：确认选区后覆盖层继续留在屏幕上（鼠标穿透），后台按固定选区连续抓帧，
/// 用相邻帧的重叠内容估计滚动位移、把底部新露出的行拼到结果上。
///
/// 交互：默认自动向目标窗口发送滚轮（可暂停/切换手动）；也可一开始就传 `mode="manual"`
/// 由用户自己在目标窗口滚动；停止滚动约 2.5 秒后自动结束并保存 + 复制；Esc 取消。
/// `x/y/w/h` 是相对虚拟桌面的物理像素。
#[tauri::command]
pub fn screenshot_long_start(
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    mode: Option<String>,
    window: tauri::WebviewWindow,
    app: AppHandle,
    data: State<'_, Shared>,
) -> Result<String, String> {
    let shot = data.shot.lock().clone().ok_or("截图已失效，请重新开始")?;
    let x = x.clamp(0, shot.width as i32 - 1);
    let y = y.clamp(0, shot.height as i32 - 1);
    let w = w.clamp(1, shot.width - x as u32);
    let h = h.clamp(1, shot.height - y as u32);
    let (px, py) = (shot.origin_x + x, shot.origin_y + y);
    let requested_manual = mode.as_deref() == Some("manual");

    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let rows = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let live = std::sync::Arc::new(parking_lot::Mutex::new(crate::screenshot::LongLive::default()));
    {
        let mut slot = data.long_capture.lock();
        if slot.is_some() {
            return Err("已有一个长截图在进行".into());
        }
        *slot = Some(crate::screenshot::LongCapture::new(
            stop.clone(),
            rows.clone(),
            live.clone(),
        ));
    }
    // 只保留发起长图的这一个覆盖层（画边框和提示），其余屏的先关掉；
    // 鼠标事件全部透传给底下的窗口，用户才能拖动滚动条；
    // 同时把自己从屏幕捕获里排除，否则边框和提示会进结果图。
    {
        let prefix = format!("{}-", windows::SCREENSHOT_LABEL);
        for (label, w) in app.webview_windows() {
            if (label == windows::SCREENSHOT_LABEL || label.starts_with(&prefix))
                && w.label() != window.label()
            {
                let _ = w.close();
            }
        }
    }
    let _ = window.set_ignore_cursor_events(true);
    windows::exclude_from_capture(&window);
    // 整屏图到这里就用完了，先释放（4K 下几十 MB）
    *data.shot.lock() = None;

    // 覆盖层鼠标穿透，暂停/继续与切换手动的按钮要放到独立的浮动小窗里
    let scale = window.scale_factor().unwrap_or(1.0);
    let lx = ((px as f64 + w as f64) / scale - 316.0).max(px as f64 / scale + 4.0);
    let ly = ((py as f64 + h as f64) / scale - 52.0).max(py as f64 / scale + 4.0);
    windows::open_long_controls(&app, lx, ly);

    let shared = data.inner().clone();
    let app2 = app.clone();
    let exclude = windows::window_number(&window);
    if let Err(e) = std::thread::Builder::new()
        .name("efto-longshot".into())
        .spawn(move || {
            run_long_capture(
                app2,
                shared,
                px,
                py,
                w,
                h,
                exclude,
                stop,
                rows,
                live,
                requested_manual,
            )
        })
    {
        *data.long_capture.lock() = None;
        windows::close_long_controls(&app);
        let _ = window.set_ignore_cursor_events(false);
        return Err(format!("无法启动长截图线程: {e}"));
    }
    Ok("长截图已开始：自动滚动目标窗口，可暂停或切换手动滚动，Esc 取消".into())
}

/// 长截图实时进度与状态。
#[derive(serde::Serialize)]
pub struct LongStatus {
    pub running: bool,
    pub rows: u32,
    pub state: crate::screenshot::LongState,
    /// 已本地化的短语键（前端 `tf`/`T` 展开）
    pub message: String,
    pub can_pause: bool,
    pub can_manual: bool,
}

fn long_status_snapshot(
    snap: Option<(u32, (crate::screenshot::LongState, &'static str, bool, bool, bool))>,
) -> LongStatus {
    match snap {
        Some((rows, (state, message, _paused, can_pause, can_manual))) => LongStatus {
            running: true,
            rows,
            state,
            message: message.to_string(),
            can_pause,
            can_manual,
        },
        None => LongStatus {
            running: false,
            rows: 0,
            state: crate::screenshot::LongState::Done,
            message: crate::screenshot::MSG_DONE.to_string(),
            can_pause: false,
            can_manual: false,
        },
    }
}

#[tauri::command]
pub fn screenshot_long_status(data: State<'_, Shared>) -> LongStatus {
    let snap = {
        let slot = data.long_capture.lock();
        slot.as_ref().map(|lc| (lc.extra_rows(), lc.snapshot()))
    };
    long_status_snapshot(snap)
}

/// 暂停/继续自动滚动；`paused=None` 为切换。
#[tauri::command]
pub fn screenshot_long_pause(paused: Option<bool>, data: State<'_, Shared>) -> LongStatus {
    {
        let slot = data.long_capture.lock();
        if let Some(lc) = slot.as_ref() {
            lc.request_pause(paused);
        }
    }
    screenshot_long_status(data)
}

/// 切到手动滚动（自动阶段有效）。
#[tauri::command]
pub fn screenshot_long_manual(data: State<'_, Shared>) -> LongStatus {
    {
        let slot = data.long_capture.lock();
        if let Some(lc) = slot.as_ref() {
            lc.request_manual();
        }
    }
    screenshot_long_status(data)
}

/// 初始化长图状态机：手动 / mac 未授权 / 找不到外部窗口都退化成 `LongPlan::manual`，不静默。
#[cfg(target_os = "macos")]
fn init_long_plan(
    requested_manual: bool,
    height: u32,
    cx: i32,
    cy: i32,
) -> (
    crate::screenshot::LongPlan,
    Option<crate::scroll::ScrollTarget>,
) {
    use crate::screenshot::{LongPlan, MSG_MANUAL, MSG_PERMISSION};
    if requested_manual {
        return (LongPlan::manual(MSG_MANUAL), None);
    }
    if !crate::permissions::accessibility_trusted() {
        return (LongPlan::manual(MSG_PERMISSION), None);
    }
    let base = ((height as f32 * 0.5).round() as u32).clamp(40, 400);
    match crate::scroll::target_at(cx, cy) {
        Some(t) => (LongPlan::auto(base), Some(t)),
        None => (LongPlan::manual(MSG_MANUAL), None),
    }
}

#[cfg(not(target_os = "macos"))]
fn init_long_plan(
    requested_manual: bool,
    height: u32,
    cx: i32,
    cy: i32,
) -> (
    crate::screenshot::LongPlan,
    Option<crate::scroll::ScrollTarget>,
) {
    use crate::screenshot::{LongPlan, MSG_MANUAL};
    if requested_manual {
        return (LongPlan::manual(MSG_MANUAL), None);
    }
    let base = ((height as f32 * 0.5).round() as u32).clamp(40, 400);
    match crate::scroll::target_at(cx, cy) {
        Some(t) => (LongPlan::auto(base), Some(t)),
        None => (LongPlan::manual(MSG_MANUAL), None),
    }
}

/// 把状态机状态写回共享快照（保留控制面的 `manual_requested` 标志）。
fn publish_long_live(
    live: &parking_lot::Mutex<crate::screenshot::LongLive>,
    plan: &crate::screenshot::LongPlan,
) {
    let next = plan.live();
    let mut l = live.lock();
    l.state = next.state;
    l.message = next.message;
    l.paused = next.paused;
    l.can_pause = next.can_pause;
    l.can_manual = next.can_manual;
}

/// 可被停止标志打断的睡眠；返回 true 表示中途被停止。
fn sleep_interruptible(stop: &std::sync::atomic::AtomicBool, total_ms: u64) -> bool {
    use std::sync::atomic::Ordering;
    let mut left = total_ms;
    while left > 0 {
        if stop.load(Ordering::SeqCst) {
            return true;
        }
        let chunk = left.min(40);
        std::thread::sleep(std::time::Duration::from_millis(chunk));
        left -= chunk;
    }
    stop.load(Ordering::SeqCst)
}

/// 长截图后台循环：发送滚轮（或手动模式等待）→ 抓帧 → 估计位移/方向 → 追加/截断 → 收尾保存。
fn run_long_capture(
    app: AppHandle,
    data: Shared,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))] exclude: Option<u32>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    rows_done: std::sync::Arc<std::sync::atomic::AtomicU32>,
    live: std::sync::Arc<parking_lot::Mutex<crate::screenshot::LongLive>>,
    requested_manual: bool,
) {
    use crate::screenshot::{LongEnd, LongMode, LongState, MSG_DONE, MSG_MANUAL, MSG_PAUSED, MSG_SCROLLING};
    use std::sync::atomic::Ordering;
    use std::time::Instant;

    /// 手动模式抓帧间隔（毫秒）。太快没有意义，太慢会漏掉快速滚动的内容。
    const INTERVAL_MS: u64 = 180;
    /// 自动模式发送滚轮后等待页面滚动稳定的时间（毫秒）。
    const AUTO_STEP_WAIT_MS: u64 = 260;
    /// 手动模式有过追加后，多久没新增内容就收尾。
    const IDLE_END_MS: u64 = 2500;
    /// 手动模式一直没滚动时的等待上限。
    const NEVER_SCROLL_END_MS: u64 = 30_000;
    /// 硬上限，防止忘记结束。
    const HARD_LIMIT_MS: u64 = 90_000;
    /// 自动/手动总步数上限。
    const MAX_STEPS: u32 = 300;
    /// 结果总像素上限（约 120MB RGBA），超过就提前收尾。
    const MAX_PIXELS: u64 = 30_000_000;

    let (mut plan, target) =
        init_long_plan(requested_manual, height, x + width as i32 / 2, y + height as i32 / 2);
    publish_long_live(&live, &plan);

    // 让覆盖层的鼠标穿透与"排除捕获"先生效，再抓第一帧
    if sleep_interruptible(&stop, 120) {
        plan.on_cancelled();
    }
    let esc = crate::hotkey::bind_temporary(&app, "Escape", {
        let stop = stop.clone();
        move || stop.store(true, Ordering::SeqCst)
    });
    let space = crate::hotkey::bind_temporary(&app, "Space", {
        let live = live.clone();
        move || {
            let mut l = live.lock();
            if l.can_pause {
                let next = !l.paused;
                l.paused = next;
                l.state = if next { LongState::Paused } else { LongState::Scrolling };
                l.message = if next { MSG_PAUSED } else { MSG_SCROLLING };
            }
        }
    });

    let row_bytes = width as usize * 4;
    let start = Instant::now();
    let mut rows: Vec<u8> = Vec::new();
    let mut last_frame: Option<Vec<u8>> = None;
    let mut extra_rows: u32 = 0;
    let mut last_append = Instant::now();
    let mut has_first = false;

    while plan.end.is_none() {
        if stop.load(Ordering::SeqCst) {
            plan.on_cancelled();
            break;
        }
        if start.elapsed().as_millis() as u64 >= HARD_LIMIT_MS || plan.steps >= MAX_STEPS {
            plan.on_time_limit();
            break;
        }
        let was_auto = plan.mode == LongMode::Auto;

        // 同步控制面：切换手动 / 暂停请求
        {
            let mut l = live.lock();
            if l.manual_requested && plan.can_manual() {
                l.manual_requested = false;
                plan.switch_manual(MSG_MANUAL);
            }
            if plan.can_pause() {
                if l.paused != plan.paused {
                    plan.set_paused(l.paused);
                }
            } else if l.paused {
                l.paused = false;
            }
        }
        if was_auto && plan.mode == LongMode::Manual {
            // 刚降级为手动：给用户重新留出完整的空闲等待窗口
            last_append = Instant::now();
        }
        if plan.paused {
            publish_long_live(&live, &plan);
            if sleep_interruptible(&stop, 40) {
                plan.on_cancelled();
            }
            continue;
        }
        publish_long_live(&live, &plan);

        // 自动模式：先向目标窗口发送固定步长滚轮，再等页面滚动稳定
        if plan.mode == LongMode::Auto {
            if !has_first {
                if sleep_interruptible(&stop, 120) {
                    plan.on_cancelled();
                    break;
                }
            } else {
                let Some(t) = target.as_ref() else {
                    plan.switch_manual(MSG_MANUAL);
                    last_append = Instant::now();
                    publish_long_live(&live, &plan);
                    continue;
                };
                if let Err(e) = t.scroll_down(plan.step_px) {
                    tracing::warn!("长截图发送滚轮失败: {e}");
                    plan.on_send_failed();
                    publish_long_live(&live, &plan);
                    if plan.mode == LongMode::Auto {
                        plan.steps += 1;
                        if sleep_interruptible(&stop, 120) {
                            plan.on_cancelled();
                            break;
                        }
                        continue;
                    }
                    last_append = Instant::now();
                } else if sleep_interruptible(&stop, AUTO_STEP_WAIT_MS) {
                    plan.on_cancelled();
                    break;
                }
            }
        } else if has_first {
            if sleep_interruptible(&stop, INTERVAL_MS) {
                plan.on_cancelled();
                break;
            }
        } else if sleep_interruptible(&stop, 120) {
            plan.on_cancelled();
            break;
        }
        if stop.load(Ordering::SeqCst) {
            plan.on_cancelled();
            break;
        }
        // 等待期间控制面可能请求了切换手动/暂停，抓帧前再同步一次
        {
            let mut l = live.lock();
            if l.manual_requested && plan.can_manual() {
                l.manual_requested = false;
                plan.switch_manual(MSG_MANUAL);
                last_append = Instant::now();
            }
            if plan.can_pause() && l.paused != plan.paused {
                plan.set_paused(l.paused);
            }
        }
        if plan.paused {
            publish_long_live(&live, &plan);
            continue;
        }

        // mac 上覆盖层必须从帧里排除：`NSWindowSharingNone` 对显示器捕获无效，
        // 只能"在这个覆盖层窗口之下"合成——覆盖层在屏幕保护级，比菜单栏高，
        // 所以菜单栏仍在结果里。
        #[cfg(target_os = "macos")]
        let frame = match exclude {
            Some(id) => crate::screenshot::capture_region_below(x, y, width, height, id),
            None => crate::screenshot::capture_region(x, y, width, height),
        };
        #[cfg(not(target_os = "macos"))]
        let frame = crate::screenshot::capture_region(x, y, width, height);
        plan.steps += 1;
        let shot = match frame {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("长截图抓帧失败: {e}");
                continue;
            }
        };

        if !has_first {
            rows = shot.rgba.clone();
            last_frame = Some(shot.rgba);
            has_first = true;
            last_append = Instant::now();
            publish_long_live(&live, &plan);
            continue;
        }

        let prev = last_frame.as_ref().expect("has_first 保证已有首帧");
        let band_h = if plan.mode == LongMode::Manual { 96 } else { 48 };
        let allow_reverse = plan.mode == LongMode::Manual;
        match crate::screenshot::scroll_delta(prev, &shot.rgba, width, height, band_h, allow_reverse) {
            Some(delta) if delta.reverse => {
                // 只可能手动模式：往回滚则截掉已拼末尾，回滚超过已拼部分提示过快
                if plan.on_reverse(delta.rows, extra_rows) && delta.rows > 0 {
                    let cut_rows = delta.rows.min(extra_rows);
                    let cut = cut_rows as usize * row_bytes;
                    if cut <= rows.len() {
                        rows.truncate(rows.len() - cut);
                    }
                    extra_rows -= cut_rows;
                    rows_done.store(extra_rows, Ordering::SeqCst);
                    last_append = Instant::now();
                    last_frame = Some(shot.rgba);
                }
                publish_long_live(&live, &plan);
            }
            Some(delta) if delta.rows > 0 && delta.rows < height => {
                let d = delta.rows;
                let from = (height - d) as usize * row_bytes;
                rows.extend_from_slice(&shot.rgba[from..]);
                extra_rows += d;
                rows_done.store(extra_rows, Ordering::SeqCst);
                last_append = Instant::now();
                last_frame = Some(shot.rgba);
                plan.on_appended();
                if (width as u64) * (height + extra_rows) as u64 > MAX_PIXELS {
                    tracing::info!("长截图达到尺寸上限，提前结束");
                    plan.on_max_pixels();
                }
                publish_long_live(&live, &plan);
            }
            Some(_) => {
                // 匹配成功但没有新增行（静止/加载中）
                if plan.mode == LongMode::Manual {
                    last_frame = Some(shot.rgba);
                }
                plan.on_static();
                publish_long_live(&live, &plan);
            }
            None => {
                // 匹配失败：自动模式降步长/降级手动，手动模式提示滚得过快；保留旧锚点帧
                plan.on_match_failed();
                publish_long_live(&live, &plan);
            }
        }

        if plan.end.is_some() {
            break;
        }
        if plan.mode == LongMode::Manual {
            if extra_rows > 0
                && last_append.elapsed().as_millis() as u64 >= IDLE_END_MS
            {
                plan.on_manual_idle();
                publish_long_live(&live, &plan);
                break;
            }
            if extra_rows == 0
                && start.elapsed().as_millis() as u64 >= NEVER_SCROLL_END_MS
            {
                plan.on_no_scroll();
                publish_long_live(&live, &plan);
                break;
            }
        }
    }
    if plan.end.is_none() {
        if stop.load(Ordering::SeqCst) {
            plan.on_cancelled();
        } else {
            plan.on_time_limit();
        }
    }
    plan.state = LongState::Done;
    plan.message = MSG_DONE;
    publish_long_live(&live, &plan);

    if let Some(s) = esc {
        crate::hotkey::unbind_temporary(&app, s);
    }
    if let Some(s) = space {
        crate::hotkey::unbind_temporary(&app, s);
    }
    // 只清自己的会话：用户可能已经开了下一个长截图
    {
        let mut slot = data.long_capture.lock();
        let mine = slot
            .as_ref()
            .map(|cur| std::sync::Arc::ptr_eq(&cur.stop, &stop))
            .unwrap_or(false);
        if mine {
            *slot = None;
        }
    }
    windows::close_screenshot_overlays(&app);

    let cancelled = stop.load(Ordering::SeqCst) || plan.end == Some(LongEnd::Cancelled);
    if cancelled {
        notify(&app, "长截图已取消", "已按 Esc 取消");
        return;
    }
    if plan.end == Some(LongEnd::NoScroll) {
        notify(&app, "长截图已取消", "30 秒内没有滚动，未生成图片");
        return;
    }
    if plan.end == Some(LongEnd::ReachedEnd) && extra_rows == 0 {
        notify(&app, "长截图已取消", "未检测到可滚动内容");
        return;
    }
    if extra_rows == 0 {
        notify(&app, "长截图已取消", "没有检测到滚动，未生成图片");
        return;
    }
    let reason = match plan.end {
        Some(LongEnd::ReachedEnd) => "已到达页面底部",
        Some(LongEnd::MaxLength) => "已达长度上限",
        Some(LongEnd::Idle) => "手动滚动结束",
        Some(LongEnd::NoScroll) => "30 秒内没有滚动",
        Some(LongEnd::TimeLimit) => "已达时间或步数上限",
        Some(LongEnd::Cancelled) | None => "",
    };
    let total_h = height + extra_rows;
    let Some(img) = image::RgbaImage::from_raw(width, total_h, rows) else {
        notify(&app, "长截图失败", "拼接结果尺寸无效");
        return;
    };
    // 长图与普通截图共用同一套目录回落 / 编码 / 命名规则
    let settings = data.settings.lock().clone();
    let (path, note) = match save_shot_image(
        &settings,
        &img,
        &settings.shot_long_name_template,
        chrono::Local::now(),
    ) {
        Ok(v) => v,
        Err(e) => {
            notify(&app, "长截图失败", &e);
            return;
        }
    };
    let path = with_shot_note(path.display().to_string(), note);
    let body = match copy_image_retry(&img) {
        Ok(()) => format!(
            "{} × {}，{}，已复制到剪贴板 · {}",
            width, total_h, reason, path
        ),
        Err(e) => format!(
            "{} × {}，{}，已保存（复制失败：{e}）· {}",
            width, total_h, reason, path
        ),
    };
    notify(&app, "长截图已保存", &body);
    tracing::info!("长截图完成: {}x{} -> {}", width, total_h, path);
}

/// 写文件（顺带建目录）；错误里带上路径，便于用户反馈"没权限"时定位。
fn write_file(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("创建目录 {} 失败：{e}", dir.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("写入 {} 失败：{e}", path.display()))
}

/// 剪贴板常被输入法/剪贴板管理工具短暂占用，失败时重试几次。
fn copy_image_retry(img: &image::RgbaImage) -> Result<(), String> {
    let mut last = String::new();
    for attempt in 0..3 {
        match copy_image(img) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = e;
                if attempt < 2 {
                    std::thread::sleep(std::time::Duration::from_millis(150));
                }
            }
        }
    }
    Err(last)
}

fn notify(app: &AppHandle, title: &str, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    if let Err(e) = app
        .notification()
        .builder()
        .title(title)
        .body(body)
        .show()
    {
        tracing::warn!("通知发送失败: {e}");
    }
}

fn copy_image(img: &image::RgbaImage) -> Result<(), String> {
    use std::borrow::Cow;
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("剪贴板不可用: {e}"))?;
    clipboard
        .set_image(arboard::ImageData {
            width: img.width() as usize,
            height: img.height() as usize,
            bytes: Cow::Borrowed(img.as_raw().as_slice()),
        })
        .map_err(|e| format!("写入图片到剪贴板失败: {e}"))
}

/// 截图保存候选目录：用户设置 → 系统 Pictures/efto/Screenshots →
/// 兜底数据目录/Screenshots；去重后按顺序返回。
fn shot_dir_candidates(configured: Option<&std::path::Path>) -> Vec<std::path::PathBuf> {
    let mut out: Vec<std::path::PathBuf> = Vec::new();
    if let Some(d) = configured {
        if !d.as_os_str().is_empty() {
            out.push(d.to_path_buf());
        }
    }
    let pictures = dirs::picture_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(efto_core::fsutil::data_root)
        .join("efto")
        .join("Screenshots");
    out.push(pictures);
    out.push(efto_core::fsutil::data_root().join("Screenshots"));
    let mut dedup: Vec<std::path::PathBuf> = Vec::new();
    for p in out {
        if !dedup.iter().any(|x| x == &p) {
            dedup.push(p);
        }
    }
    dedup
}

/// 确认目录存在且可写：建目录后写一个临时探针再删掉。
fn probe_shot_dir(dir: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("创建目录失败：{e}"))?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let probe = dir.join(format!(".efto-write-probe-{}-{nanos}", std::process::id()));
    std::fs::write(&probe, b"").map_err(|e| format!("目录不可写：{e}"))?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

/// 依次探测候选目录，返回第一个可写目录；全部失败时返回每条路径与原因。
fn resolve_shots_dir(
    candidates: &[std::path::PathBuf],
) -> Result<std::path::PathBuf, Vec<(std::path::PathBuf, String)>> {
    let mut failures = Vec::new();
    for dir in candidates {
        match probe_shot_dir(dir) {
            Ok(()) => return Ok(dir.clone()),
            Err(e) => failures.push((dir.clone(), e)),
        }
    }
    Err(failures)
}

/// 把模板里的已知占位符展开；未知占位符原样保留。
/// `seq` 为 `None` 时 `{seq}` 退化为 `{datetime}`（序号扫满后的兜底）。
fn expand_shot_template(
    template: &str,
    now: &chrono::DateTime<chrono::Local>,
    seq: Option<u32>,
) -> String {
    let date = now.format("%Y%m%d").to_string();
    let time = now.format("%H%M%S").to_string();
    let datetime = now.format("%Y%m%d_%H%M%S").to_string();
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(pos) = rest.find('{') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        if let Some(end) = after.find('}') {
            let token = &after[1..end];
            match token {
                "date" => out.push_str(&date),
                "time" => out.push_str(&time),
                "datetime" => out.push_str(&datetime),
                "seq" => match seq {
                    Some(n) => out.push_str(&n.to_string()),
                    None => out.push_str(&datetime),
                },
                _ => out.push_str(&after[..=end]),
            }
            rest = &after[end + 1..];
        } else {
            out.push_str(after);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

/// 文件名非法字符（Windows 保留字符与控制字符）替换为 `_`，去首尾空白与结尾点。
fn sanitize_shot_name(raw: &str) -> String {
    let replaced: String = raw
        .chars()
        .map(|c| {
            if c.is_control()
                || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    replaced.trim().trim_end_matches(['.', ' ']).to_string()
}

/// 同名已存在时追加 `_2`、`_3`…；不存在原样返回。
fn next_available_path(path: &std::path::Path) -> std::path::PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let parent = path.parent().unwrap_or_else(|| std::path::Path::new(""));
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|s| format!(".{}", s.to_string_lossy()))
        .unwrap_or_default();
    for n in 2..=100_000u32 {
        let candidate = parent.join(format!("{stem}_{n}{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!(
        "{stem}_{}{ext}",
        chrono::Local::now().format("%Y%m%d%H%M%S%3f")
    ))
}

/// 按模板在指定目录生成落盘路径（已跳过已存在文件）。
///
/// 含 `{seq}` 时按"当天 + 展开后的基础名"从 1 扫到 9999 取第一个空闲序号；
/// 扫满则放弃 `{seq}` 改用 `{datetime}`，并在第二项返回提示。
/// 不含 `{seq}` 时重名追加 `_2`、`_3`…
fn build_shot_path(
    dir: &std::path::Path,
    template: &str,
    now: &chrono::DateTime<chrono::Local>,
    ext: &str,
) -> (std::path::PathBuf, Option<String>) {
    let tpl = template.trim();
    let tpl = if tpl.is_empty() {
        efto_core::config::DEFAULT_SHOT_NAME_TEMPLATE
    } else {
        tpl
    };
    let clean = |expanded: String| -> String {
        let name = sanitize_shot_name(&expanded);
        if name.is_empty() {
            format!("Screenshot_{}", now.format("%Y%m%d_%H%M%S"))
        } else {
            name
        }
    };
    if tpl.contains("{seq}") {
        for n in 1..=9999u32 {
            let name = clean(expand_shot_template(tpl, now, Some(n)));
            let candidate = dir.join(format!("{name}.{ext}"));
            if !candidate.exists() {
                return (candidate, None);
            }
        }
        let name = clean(expand_shot_template(tpl, now, None));
        let candidate = next_available_path(&dir.join(format!("{name}.{ext}")));
        return (
            candidate,
            Some("序号已用尽（1–9999），已改用 {datetime}".to_string()),
        );
    }
    let name = clean(expand_shot_template(tpl, now, None));
    let candidate = next_available_path(&dir.join(format!("{name}.{ext}")));
    (candidate, None)
}

fn with_shot_note(mut msg: String, note: Option<String>) -> String {
    if let Some(n) = note {
        msg.push_str(&format!("（{n}）"));
    }
    msg
}

/// 截图落盘统一入口：按设置编码（PNG/JPEG+质量），候选目录逐级回落，
/// 返回真实落盘路径与可选提示（如 `{seq}` 用尽）。
fn save_shot_image(
    settings: &Settings,
    img: &image::RgbaImage,
    template: &str,
    now: chrono::DateTime<chrono::Local>,
) -> Result<(std::path::PathBuf, Option<String>), String> {
    let bytes = crate::screenshot::encode_shot(img, settings.shot_format, settings.shot_jpeg_quality)?;
    let candidates = shot_dir_candidates(settings.shot_dir.as_deref());
    let mut pending = candidates;
    let mut failures: Vec<String> = Vec::new();
    while !pending.is_empty() {
        let dir = match resolve_shots_dir(&pending) {
            Ok(d) => d,
            Err(errs) => {
                for (p, e) in errs {
                    let msg = format!("{}（{e}）", p.display());
                    if !failures.contains(&msg) {
                        failures.push(msg);
                    }
                }
                break;
            }
        };
        if let Some(pos) = pending.iter().position(|p| p == &dir) {
            pending.remove(pos);
        }
        let (path, note) = build_shot_path(&dir, template, &now, settings.shot_format.ext());
        match write_file(&path, &bytes) {
            Ok(()) => return Ok((path, note)),
            Err(e) => {
                tracing::warn!("保存截图到 {} 失败: {e}", path.display());
                failures.push(format!("{}（{e}）", path.display()));
            }
        }
    }
    Err(format!("保存截图失败：{}", failures.join("；")))
}

fn pins_dir() -> std::path::PathBuf {
    efto_core::fsutil::data_root().join("pins")
}

fn pin_path(id: &str) -> std::path::PathBuf {
    pins_dir().join(format!("{id}.png"))
}

fn pin_new_id() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{ms}")
}

// ---------- 钉图窗口 ----------

#[tauri::command]
pub fn pin_load(id: String) -> Result<String, String> {
    use base64::Engine as _;
    let bytes = std::fs::read(pin_path(&id)).map_err(|e| format!("读取钉图失败: {e}"))?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

#[tauri::command]
pub fn pin_drag(id: String, app: AppHandle) -> Result<(), String> {
    let w = app
        .get_webview_window(&windows::pin_label(&id))
        .ok_or("钉图窗口不存在")?;
    w.start_dragging().map_err(|e| e.to_string())
}

/// 校验钉图缩放入参：NaN / 无穷 / 非正数直接拒绝。
fn validate_pin_scale(scale: f64) -> Result<f64, String> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err("缩放值非法".into());
    }
    Ok(scale)
}

/// 缩放对齐到 0.1 倍数并夹到 [0.3, 4]。
fn normalize_pin_scale(scale: f64) -> f64 {
    let s = scale.clamp(0.3, 4.0);
    (s * 10.0).round() / 10.0
}

/// 钉图窗口尺寸 = 原图物理像素 × zoom（四舍五入），最小 16×16。
fn pin_window_size(w: u32, h: u32, scale: f64) -> (u32, u32) {
    let s = normalize_pin_scale(scale);
    let ww = ((w as f64) * s).round().max(16.0) as u32;
    let hh = ((h as f64) * s).round().max(16.0) as u32;
    (ww, hh)
}

/// 缩放钉图窗口：改窗口宽高（左上角不动，越出当前显示器工作区时往左上夹紧）。
#[tauri::command]
pub fn pin_zoom(id: String, scale: f64, app: AppHandle) -> Result<(), String> {
    let scale = validate_pin_scale(scale)?;
    let w = app
        .get_webview_window(&windows::pin_label(&id))
        .ok_or_else(|| "钉图窗口已关闭".to_string())?;
    // 原图物理尺寸取自已落盘的临时 png（建窗时传入的 width/height 同源）
    let (bw, bh) = image::image_dimensions(pin_path(&id))
        .map_err(|e| format!("读取钉图失败: {e}"))?;
    let (nw, nh) = pin_window_size(bw, bh, scale);
    w.set_size(tauri::PhysicalSize::new(nw, nh))
        .map_err(|e| e.to_string())?;
    // 按窗口当前所在显示器的工作区夹紧位置，不跨屏搬移
    if let (Ok(pos), Ok(Some(mon))) = (w.outer_position(), w.current_monitor()) {
        let area = mon.work_area();
        let max_x = area.position.x + area.size.width as i32 - nw as i32;
        let max_y = area.position.y + area.size.height as i32 - nh as i32;
        let min_x = area.position.x.min(max_x);
        let max_x = area.position.x.max(max_x);
        let min_y = area.position.y.min(max_y);
        let max_y = area.position.y.max(max_y);
        let nx = pos.x.clamp(min_x, max_x);
        let ny = pos.y.clamp(min_y, max_y);
        if nx != pos.x || ny != pos.y {
            let _ = w.set_position(tauri::PhysicalPosition::new(nx, ny));
        }
    }
    Ok(())
}

#[tauri::command]
pub fn pin_close(id: String, app: AppHandle) {
    windows::close_window(&app, &windows::pin_label(&id));
}

#[tauri::command]
pub fn note_load(id: String, data: State<'_, Shared>) -> Result<Value, String> {
    let store = data.notes.lock();
    let note = store.get(&id).ok_or("便签不存在")?;
    Ok(json!({
        "title": note.title,
        "text": note.text,
        "collapsed": note.collapsed,
    }))
}

#[tauri::command]
pub fn note_save(id: String, title: String, text: String, app: AppHandle, data: State<'_, Shared>) {
    let geometry = app.get_webview_window(&windows::note_label(&id)).and_then(|w| {
        let pos = w.outer_position().ok()?;
        let size = w.inner_size().ok()?;
        Some((pos.x, pos.y, size.width, size.height))
    });
    let mut store = data.notes.lock();
    let collapsed = store.get(&id).map(|n| n.collapsed).unwrap_or(false);
    store.set_title(&id, title);
    store.set_text(&id, text);
    if let Some((x, y, w, h)) = geometry {
        // 折叠时窗口只有标题栏高：位置/宽度照记，高度保留展开态的值
        let h = if collapsed { store.get(&id).and_then(|n| n.height).unwrap_or(h) } else { h };
        store.set_geometry(&id, x, y, w, h);
    }
    store.save();
}

/// 折叠 / 展开：窗口在标题栏高度与存储的展开高度之间切换。
#[tauri::command]
pub fn note_toggle(
    id: String,
    collapsed: bool,
    app: AppHandle,
    data: State<'_, Shared>,
) -> Result<(), String> {
    let w = app
        .get_webview_window(&windows::note_label(&id))
        .ok_or("便签窗口不存在")?;
    let size = w.inner_size().map_err(|e| e.to_string())?;
    let pos = w.outer_position().ok();
    let width = size.width.max(220);
    let height = {
        let mut store = data.notes.lock();
        if collapsed {
            // 收起前把当前几何整个记下来（含刚拖过、还没保存的情况），展开按它还原
            if let Some(pos) = pos {
                store.set_geometry(&id, pos.x, pos.y, width, size.height);
            }
            store.set_collapsed(&id, true);
            store.save();
            windows::NOTE_COLLAPSED_HEIGHT
        } else {
            let h = store.get(&id).and_then(|n| n.height).unwrap_or(240);
            store.set_collapsed(&id, false);
            store.save();
            h
        }
    };
    w.set_size(tauri::PhysicalSize::new(width, height))
        .map_err(|e| e.to_string())?;
    // 折叠态只剩标题栏，允许拖高会露出空白正文区
    let _ = w.set_resizable(!collapsed);
    Ok(())
}

#[tauri::command]
pub fn note_close(id: String, app: AppHandle, data: State<'_, Shared>) {
    {
        let mut store = data.notes.lock();
        if store.remove(&id) {
            store.save();
        }
    }
    windows::close_window(&app, &windows::note_label(&id));
}

#[tauri::command]
pub fn note_drag(id: String, app: AppHandle) -> Result<(), String> {
    let w = app
        .get_webview_window(&windows::note_label(&id))
        .ok_or("便签窗口不存在")?;
    w.start_dragging().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pin_copy(id: String) -> Result<(), String> {
    let img = image::open(pin_path(&id))
        .map_err(|e| format!("读取钉图失败: {e}"))?
        .to_rgba8();
    copy_image(&img)
}

// ---------- 搜索结果图标 ----------

/// 取"系统为这个文件分配的图标"，返回 `data:image/png;base64,...`；取不到返回 null。
#[tauri::command]
pub fn icon_for(path: String, data: State<'_, Shared>) -> Option<String> {
    data.icon_for(&path)
}

// ---------- 剪贴板历史 ----------

#[tauri::command]
pub fn clipboard_list(
    query: String,
    data: State<'_, Shared>,
) -> Vec<efto_core::clipboard::ClipItem> {
    data.clipboard.lock().search(&query)
}

/// 把一条历史写回系统剪贴板：文本、图片（解码为 RGBA）或文件列表。
fn write_clip_item(item: &efto_core::clipboard::ClipItem) -> Result<(), String> {
    use efto_core::clipboard::ClipKind;
    match item.kind {
        ClipKind::Text => crate::host::copy_text(&item.text)
            .map_err(|e| e.to_string())
            .map(|_| ()),
        ClipKind::Files => crate::winclip::write_files(&item.files),
        ClipKind::Image => {
            let path = item.image.as_deref().ok_or("图片条目缺少文件路径")?;
            let img = image::open(path)
                .map_err(|e| format!("读取图片失败: {e}"))?
                .to_rgba8();
            let (w, h) = img.dimensions();
            let data = arboard::ImageData {
                width: w as usize,
                height: h as usize,
                bytes: std::borrow::Cow::Owned(img.into_raw()),
            };
            arboard::Clipboard::new()
                .and_then(|mut c| c.set_image(data))
                .map_err(|e| format!("写入图片到剪贴板失败: {e}"))
        }
    }
}

fn clip_item(data: &Shared, id: &str) -> Option<efto_core::clipboard::ClipItem> {
    data.clipboard
        .lock()
        .items()
        .iter()
        .find(|i| i.id == id)
        .cloned()
}

#[tauri::command]
pub fn clipboard_copy(
    id: String,
    app: AppHandle,
    data: State<'_, Shared>,
) -> Result<String, String> {
    let item = clip_item(&data, &id).ok_or("剪贴板条目已不存在")?;
    write_clip_item(&item)?;
    windows::hide_clipboard(&app);
    Ok("已复制".into())
}

/// 复制并粘贴回唤起前的窗口；没有记录前台窗口时退化为"只复制"。
#[tauri::command]
pub async fn clipboard_paste(
    id: String,
    app: AppHandle,
    data: State<'_, Shared>,
) -> Result<String, String> {
    let item = clip_item(&data, &id).ok_or("剪贴板条目已不存在")?;
    write_clip_item(&item)?;
    windows::hide_clipboard(&app);
    let hwnd = crate::guide::last().map(|w| w.hwnd);
    tauri::async_runtime::spawn_blocking(move || match hwnd {
        Some(hwnd) => crate::winclip::paste_to(hwnd)
            .map(|_| "已粘贴到前台窗口".to_string())
            .map_err(|e| format!("{e}；内容已复制到剪贴板")),
        None => Ok("已复制（没有可粘贴的前台窗口）".to_string()),
    })
    .await
    .map_err(|e| format!("粘贴失败: {e}"))?
}

#[tauri::command]
pub fn clipboard_pin(id: String, data: State<'_, Shared>) -> Option<bool> {
    let mut store = data.clipboard.lock();
    let pinned = store.toggle_pin(&id);
    if pinned.is_some() {
        let _ = store.save();
    }
    pinned
}

/// 图片条目的缩略图（96px PNG data URL）；非图片或读取失败返回 null。
#[tauri::command]
pub fn clipboard_thumb(id: String, data: State<'_, Shared>) -> Option<String> {
    let image = clip_item(&data, &id)?.image?;
    data.clip_thumb(&image)
}

#[tauri::command]
pub fn clipboard_remove(id: String, data: State<'_, Shared>) -> bool {
    let mut store = data.clipboard.lock();
    let Some(removed) = store.remove(&id) else {
        return false;
    };
    crate::clipwatch::remove_image(&removed);
    let _ = store.save();
    true
}

#[tauri::command]
pub fn clipboard_clear(data: State<'_, Shared>) {
    let mut store = data.clipboard.lock();
    for item in store.clear() {
        crate::clipwatch::remove_image(&item);
    }
    let _ = store.save();
}

#[tauri::command]
pub fn hide_clipboard(app: AppHandle) {
    windows::hide_clipboard(&app);
}

// ---------- 片段（Snippets） ----------

#[tauri::command]
pub fn snippets_list(data: State<'_, Shared>) -> Vec<efto_core::snippets::Snippet> {
    data.snippets.lock().items().to_vec()
}

#[tauri::command]
pub fn snippets_save(
    items: Vec<efto_core::snippets::Snippet>,
    data: State<'_, Shared>,
) -> Result<usize, String> {
    let mut store = data.snippets.lock();
    store.replace_all(items)?;
    store.save().map_err(|e| e.to_string())?;
    Ok(store.len())
}

// ---------- 文件动作与文件缓冲 ----------

#[tauri::command]
pub fn file_action(
    path: String,
    action: String,
    app: AppHandle,
    data: State<'_, Shared>,
) -> Result<String, String> {
    let target = std::path::Path::new(&path);
    if action == "copy_path" {
        crate::host::copy_text(&path).map_err(|e| e.to_string())?;
        return Ok("已复制路径".into());
    }
    if action == "add_buffer" {
        let added = data.buffer_add(&path);
        let count = data.file_buffer.lock().len();
        return Ok(if added {
            format!("已加入文件缓冲（{count}）")
        } else {
            format!("文件缓冲里已有该文件（{count}）")
        });
    }
    if !target.exists() {
        return Err(format!("文件不存在: {path}"));
    }
    match action.as_str() {
        "open" => {
            efto_core::apps::launch::shell_open(&path, None).map_err(|e| e.to_string())?;
            windows::hide_main(&app);
            Ok(format!("已打开 {path}"))
        }
        "open_with" => {
            efto_core::apps::launch::open_with(&path).map_err(|e| e.to_string())?;
            windows::hide_main(&app);
            Ok("已打开「打开方式」".into())
        }
        "reveal" => {
            efto_core::apps::launch::reveal_in_folder(&path).map_err(|e| e.to_string())?;
            windows::hide_main(&app);
            Ok("已在资源管理器中定位".into())
        }
        "copy_file" => {
            crate::winclip::write_files(&[path.clone()])?;
            windows::hide_main(&app);
            Ok("已复制文件".into())
        }
        "delete" => {
            crate::winclip::recycle(&[path.clone()])?;
            windows::hide_main(&app);
            Ok("已删除到回收站".into())
        }
        "remove_buffer" => {
            let mut buf = data.file_buffer.lock();
            buf.retain(|p| !p.eq_ignore_ascii_case(&path));
            Ok(format!("已从文件缓冲移除（{}）", buf.len()))
        }
        other => Err(format!("未知文件动作: {other}")),
    }
}

#[tauri::command]
pub fn file_buffer_list(data: State<'_, Shared>) -> Vec<String> {
    data.file_buffer.lock().clone()
}

#[tauri::command]
pub fn file_buffer_remove(path: String, data: State<'_, Shared>) -> usize {
    let mut buf = data.file_buffer.lock();
    buf.retain(|p| !p.eq_ignore_ascii_case(&path));
    buf.len()
}

#[tauri::command]
pub fn file_buffer_clear(data: State<'_, Shared>) -> usize {
    data.file_buffer.lock().clear();
    0
}

/// 文件缓冲的批量动作：复制到剪贴板 / 删除到回收站。
#[tauri::command]
pub fn file_buffer_action(action: String, app: AppHandle, data: State<'_, Shared>) -> Result<String, String> {
    let items = data.file_buffer.lock().clone();
    if items.is_empty() {
        return Err("文件缓冲是空的".into());
    }
    match action.as_str() {
        "copy" => {
            crate::winclip::write_files(&items)?;
            windows::hide_files(&app);
            Ok(format!("已复制 {} 个文件", items.len()))
        }
        "delete" => {
            crate::winclip::recycle(&items)?;
            data.file_buffer.lock().clear();
            Ok(format!("已删除 {} 个文件到回收站", items.len()))
        }
        other => Err(format!("未知文件缓冲动作: {other}")),
    }
}

/// 选择目标文件夹后复制/移动；`paths` 为空时处理整个文件缓冲。
#[tauri::command]
pub async fn file_transfer(
    paths: Vec<String>,
    moveit: bool,
    window: tauri::WebviewWindow,
    data: State<'_, Shared>,
) -> Result<String, String> {
    let dest = tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_parent(&window)
            .set_title(if moveit { "移动到文件夹" } else { "复制到文件夹" })
            .pick_folder()
    })
    .await
    .map_err(|e| format!("文件夹选择失败: {e}"))?
    .ok_or("已取消")?;
    let mut items = paths;
    if items.is_empty() {
        items = data.file_buffer.lock().clone();
    }
    if items.is_empty() {
        return Err("没有要处理的文件".into());
    }
    let dest = dest.to_string_lossy().to_string();
    tauri::async_runtime::spawn_blocking(move || transfer_all(&items, &dest, moveit))
        .await
        .map_err(|e| format!("操作失败: {e}"))?
}

fn transfer_all(paths: &[String], dest: &str, moveit: bool) -> Result<String, String> {
    let dest = std::path::Path::new(dest);
    let mut done = 0;
    let mut errors = Vec::new();
    for path in paths {
        let src = std::path::Path::new(path);
        let Some(name) = src.file_name() else {
            errors.push(format!("{path}: 无法获取文件名"));
            continue;
        };
        let target = unique_target(dest, name);
        let result = if moveit {
            move_one(src, &target)
        } else {
            copy_one(src, &target)
        };
        match result {
            Ok(()) => done += 1,
            Err(e) => errors.push(format!("{path}: {e}")),
        }
    }
    let verb = if moveit { "移动" } else { "复制" };
    if errors.is_empty() {
        Ok(format!("已{verb} {done} 个文件到 {}", dest.display()))
    } else {
        Err(format!(
            "已{verb} {done} 个，失败 {} 个：{}",
            errors.len(),
            errors.join("；")
        ))
    }
}

fn unique_target(dest: &std::path::Path, name: &std::ffi::OsStr) -> std::path::PathBuf {
    let mut target = dest.join(name);
    if !target.exists() {
        return target;
    }
    let stem = name.to_string_lossy();
    for n in 2..1000 {
        target = dest.join(format!("{stem} ({n})"));
        if !target.exists() {
            return target;
        }
    }
    target
}

fn move_one(src: &std::path::Path, target: &std::path::Path) -> Result<(), String> {
    if let Err(e) = std::fs::rename(src, target) {
        // 跨卷时 rename 会失败：退化为复制后删除
        copy_one(src, target).map_err(|copy_err| format!("{e}; {copy_err}"))?;
        if src.is_dir() {
            std::fs::remove_dir_all(src).map_err(|e| e.to_string())?;
        } else {
            std::fs::remove_file(src).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn copy_one(src: &std::path::Path, target: &std::path::Path) -> Result<(), String> {
    if src.is_dir() {
        std::fs::create_dir_all(target).map_err(|e| e.to_string())?;
        for entry in std::fs::read_dir(src).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            copy_one(&entry.path(), &target.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(src, target).map(|_| ()).map_err(|e| e.to_string())
    }
}

// ---------- 通用动作 ----------

// ---------- 统一结果动作（spec 2026-12-26-unified-actions） ----------

/// 列出适用于某目标类型的动作（内置在前、同组按稳定 ID 序）。
///
/// `target` 取 `app` / `file` / `window` / `selection`。插件动作**只来自清单**，
/// 不运行插件做枚举。
#[tauri::command]
pub fn result_actions(
    target: String,
    data: State<'_, Shared>,
) -> Result<Vec<efto_core::actions::Action>, String> {
    let kind = efto_core::actions::TargetKind::parse(&target)
        .ok_or_else(|| format!("未知目标类型: {target}（可用: app / file / window / selection）"))?;
    Ok(crate::actions::actions_for(&data, kind))
}

/// 执行前复查（目标是否还在 / 插件是否启用 / 权限是否还有）。
///
/// 返回 `{ ok: false, reason }` 时前端给出明确提示，不静默失败。
#[tauri::command]
pub fn result_action_check(
    action: String,
    target: String,
    target_ok: bool,
    data: State<'_, Shared>,
) -> serde_json::Value {
    let _ = target;
    let check = crate::actions::recheck(&data, &action, target_ok);
    if check.is_ok() {
        serde_json::json!({ "ok": true })
    } else {
        serde_json::json!({ "ok": false, "reason": check.message() })
    }
}

/// 插件动作的执行入口：先复查，再转给插件的 `onPluginEnter`（`cmd` 固定为 `action:<id>`）。
///
/// 内置动作仍走原有通道（`file_action` / `actions_run` / `run`），保持既有默认操作不变。
#[tauri::command]
pub async fn result_action_run(
    action: String,
    target: String,
    payload: String,
    app: AppHandle,
    data: State<'_, Shared>,
) -> Result<String, String> {
    let target_kind = efto_core::actions::TargetKind::parse(&target)
        .ok_or_else(|| format!("未知目标类型: {target}"))?;
    // 目标有效性：文件看路径是否还在（被删就明确报失效，不静默失败）
    let target_ok = match target_kind {
        efto_core::actions::TargetKind::File => {
            !payload.is_empty() && std::path::Path::new(&payload).exists()
        }
        _ => true,
    };
    let found = crate::actions::find_action(&data, &action)
        .ok_or_else(|| format!("动作已不存在: {action}"))?;
    let Some(plugin) = found.source.plugin().map(|p| p.to_string()) else {
        // 结果行的内置动作：`window.focus` / `app.launch` 由前端走 `invoke_hit`，
        // 其余三项（定位 / 复制路径 / 最小化）在这里落地 —— 之前它们一律落到
        // 「该动作暂不可用」，菜单里挂出来却点不动。
        return run_builtin_row_action(&app, &action, target_kind, &payload);
    };
    let check = crate::actions::recheck(&data, &action, target_ok);
    if !check.is_ok() {
        return Err(check.message());
    }
    let out = open_plugin(
        &app,
        &data,
        &plugin,
        &format!("action:{action}"),
        &payload,
    )?;
    Ok(out.message)
}

/// 结果行内置动作的落地（前端 `Tab` 菜单里除「打开 / 切换」之外的三项）。
fn run_builtin_row_action(
    app: &AppHandle,
    action: &str,
    target_kind: efto_core::actions::TargetKind,
    payload: &str,
) -> Result<String, String> {
    match action {
        "app.copy_path" => {
            let p = app_target_path(payload)?;
            crate::host::copy_text(&p).map_err(|e| e.to_string())?;
            Ok("已复制路径".into())
        }
        "app.reveal" => {
            let p = app_target_path(payload)?;
            efto_core::apps::launch::reveal_in_folder(&p).map_err(|e| e.to_string())?;
            windows::hide_main(app);
            Ok("已打开所在位置".into())
        }
        "window.minimize" => {
            if target_kind != efto_core::actions::TargetKind::Window {
                return Err("window.minimize 只能作用于窗口行".into());
            }
            // 前端 `payloadOf` 传的是窗口行的 pid（插件动作共用同一载荷，不改它的格式）；
            // 也接受 `"<pid>:<hwnd>"`。拿不到句柄就按 pid 取该进程第一个可见窗口。
            let p = payload.trim();
            let (pid, hwnd) = match p.split_once(':') {
                Some((a, b)) => (
                    a.parse::<u32>().map_err(|_| "窗口动作缺少有效的 pid".to_string())?,
                    b.parse::<isize>().map_err(|_| "窗口动作缺少有效的窗口标识".to_string())?,
                ),
                None => {
                    let pid = p
                        .parse::<u32>()
                        .map_err(|_| "窗口动作缺少有效的 pid".to_string())?;
                    let w = crate::winproc::info_by_pid(pid)
                        .ok_or_else(|| "该窗口已关闭或已不可见".to_string())?;
                    (pid, w.hwnd)
                }
            };
            crate::winproc::minimize(hwnd, pid)?;
            Ok("已最小化".into())
        }
        other => Err(format!("该动作暂不可用：{other}")),
    }
}

/// 应用行的目标路径：前端传的是启动目标的 path（`hit.payload.target.path`）。
fn app_target_path(payload: &str) -> Result<String, String> {
    let p = payload.trim();
    if p.is_empty() {
        return Err("缺少目标路径".into());
    }
    Ok(p.to_string())
}

// ---------- 跨插件显式内容传递（spec 2026-12-26-plugin-pipeline / 2026-12-27-pipeline-next-menu） ----------

/// 当前待领取的内容与可选的接收方（「下一步」菜单用；不含正文、不含路径）。
#[tauri::command]
pub fn pipeline_state(app: AppHandle, data: State<'_, Shared>) -> serde_json::Value {
    crate::pipeline::set_emitter(&app);
    crate::pipeline::state(&data)
}

/// 「下一步」菜单查询：只返回**这个来源插件自己的**当前引用（不用全局最新值替代）。
///
/// 返回 `{ offer, reason }`；reason: ok / no_content / other_source / no_receivers。
#[tauri::command]
pub fn pipeline_next(plugin: String, data: State<'_, Shared>) -> serde_json::Value {
    crate::pipeline::next_for(&data, plugin.trim())
}

/// 用户选定接收方：宿主复核来源 / 接收方 / 权限后绑定，按既有插件生命周期只唤起目标一次
/// （`onPluginEnter({ code: "pipeline:take", payload: "<引用 id>" })`）。
#[tauri::command(rename_all = "snake_case")]
pub fn pipeline_bind(
    offer_id: u64,
    receiver: String,
    app: AppHandle,
    data: State<'_, Shared>,
) -> Result<serde_json::Value, String> {
    crate::pipeline::set_emitter(&app);
    let receiver = receiver.trim();
    match crate::pipeline::bind_for_launch(&data, offer_id, receiver)? {
        crate::pipeline::BindOutcome::Delivered(v) => Ok(v),
        crate::pipeline::BindOutcome::AlreadyLaunched(v) => Ok(v),
        crate::pipeline::BindOutcome::Launch {
            receiver: target,
            payload,
        } => match open_plugin(&app, &data, &target, crate::pipeline::TAKE_CMD, &payload) {
            Ok(_) => Ok(crate::pipeline::launch_done(&data, offer_id, &target)),
            Err(e) => Err(crate::pipeline::launch_failed(&data, offer_id, &target, &e)),
        },
    }
}

/// 用户取消：按 ID 生效（旧面板拿旧 ID 取消不会影响后来的新引用）；不传 id 时取消当前引用。
#[tauri::command(rename_all = "snake_case")]
pub fn pipeline_cancel(offer_id: Option<u64>, app: AppHandle, data: State<'_, Shared>) -> Option<u64> {
    crate::pipeline::set_emitter(&app);
    match offer_id {
        Some(id) => crate::pipeline::cancel_by_id(&data, id),
        None => crate::pipeline::cancel(&data),
    }
}

// ---------- 关键词绑定与结果管理（spec 2026-12-26-result-preferences） ----------

/// 结果偏好当前状态：别名 / 固定 / 隐藏（设置页列出与解除用）。
#[tauri::command]
pub fn result_prefs_state(data: State<'_, Shared>) -> efto_core::result_prefs::ResultPrefs {
    data.result_prefs.lock().clone()
}

/// 给某个结果设置精确别名（`word` 是用户点的那个查询词）。
///
/// 目标按稳定 ID 取当前结果里的那一行（前端传 hit 的 id；这里从查询结果里找到它，
/// 保证"按稳定 ID 存储"且不是同名猜测）。
#[tauri::command]
pub fn result_pref_add_alias(
    word: String,
    hit_id: String,
    data: State<'_, Shared>,
) -> Result<efto_core::result_prefs::ResultPrefs, String> {
    let hit = find_hit_for_pref(&data, &word, &hit_id)?;
    let mut p = data.result_prefs.lock();
    let mut next = p.clone();
    next.add_alias(&word, &hit).map_err(|e| e.message())?;
    save_result_prefs(&next)?;
    *p = next.clone();
    Ok(next)
}

/// 把当前查询的首选固定到某个结果（优先于习惯学习）。
#[tauri::command]
pub fn result_pref_add_pin(
    query: String,
    hit_id: String,
    data: State<'_, Shared>,
) -> Result<efto_core::result_prefs::ResultPrefs, String> {
    let hit = find_hit_for_pref(&data, &query, &hit_id)?;
    let mut p = data.result_prefs.lock();
    let mut next = p.clone();
    next.add_pin(&query, &hit).map_err(|e| e.message())?;
    save_result_prefs(&next)?;
    *p = next.clone();
    Ok(next)
}

/// 隐藏一个结果（按稳定 ID）。隐藏与绑定互斥（指向它的绑定会一并解除）。
#[tauri::command]
pub fn result_pref_hide(
    hit_id: String,
    data: State<'_, Shared>,
) -> Result<efto_core::result_prefs::ResultPrefs, String> {
    if hit_id.trim().is_empty() {
        return Err("目标不能为空".into());
    }
    let mut p = data.result_prefs.lock();
    let mut next = p.clone();
    next.hide(&hit_id);
    save_result_prefs(&next)?;
    *p = next.clone();
    Ok(next)
}

/// 取消隐藏（设置页恢复）。
#[tauri::command]
pub fn result_pref_unhide(
    hit_id: String,
    data: State<'_, Shared>,
) -> Result<efto_core::result_prefs::ResultPrefs, String> {
    let mut p = data.result_prefs.lock();
    let mut next = p.clone();
    next.unhide(&hit_id);
    save_result_prefs(&next)?;
    *p = next.clone();
    Ok(next)
}

/// 解除别名绑定。
#[tauri::command]
pub fn result_pref_remove_alias(
    word: String,
    data: State<'_, Shared>,
) -> Result<efto_core::result_prefs::ResultPrefs, String> {
    let mut p = data.result_prefs.lock();
    let mut next = p.clone();
    next.remove_alias(&word);
    save_result_prefs(&next)?;
    *p = next.clone();
    Ok(next)
}

/// 解除固定首选。
#[tauri::command]
pub fn result_pref_remove_pin(
    query: String,
    data: State<'_, Shared>,
) -> Result<efto_core::result_prefs::ResultPrefs, String> {
    let mut p = data.result_prefs.lock();
    let mut next = p.clone();
    next.remove_pin(&query);
    save_result_prefs(&next)?;
    *p = next.clone();
    Ok(next)
}

/// 按稳定 ID 还原结果行（用于把偏好按稳定 ID 存下来）。
///
/// 四类可绑定目标各走自己那一份真实来源，**不按同名猜**：
/// - 应用：`app:<hash>` → 索引；
/// - 插件：`plugin://<id>#<slug>`（见 `PluginRegistry::hit_by_id`）→ 注册表；
/// - 动作：`action:<name>` → 内置指令表；
/// - 片段：`snippet:<id>` → 片段库。
fn find_hit_for_pref(
    data: &Shared,
    _word: &str,
    hit_id: &str,
) -> Result<efto_core::search::SearchHit, String> {
    let id = hit_id.trim();
    if id.is_empty() {
        return Err("目标不能为空".into());
    }
    // 锁顺序 settings → registry → index：先 registry 再 index（AGENTS.md 硬性约定 8）
    if id.starts_with("plugin://") {
        if let Some(h) = data.registry.read().hit_by_id(id) {
            return Ok(h);
        }
    }
    if let Some(name) = id.strip_prefix("action:") {
        if let Some(action) = efto_core::search::BuiltinAction::from_name(name) {
            return Ok(action.hit(1.0, efto_core::search::MatchReason::Exact));
        }
    }
    if let Some(sid) = id.strip_prefix("snippet:") {
        let snippets = data.snippets.lock();
        if let Some(s) = snippets.items().iter().find(|s| s.id == sid) {
            return Ok(efto_core::search::SearchHit::new(
                efto_core::ItemKind::Snippet,
                id,
                s.display_title(),
                1.0,
                efto_core::search::HitPayload::Snippet {
                    id: s.id.clone(),
                    text: String::new(),
                },
            ));
        }
    }
    if let Some(app) = data.index.read().get(id) {
        return Ok(efto_core::search::SearchHit::new(
            efto_core::ItemKind::App,
            app.id.clone(),
            app.name.clone(),
            1.0,
            efto_core::search::HitPayload::Launch {
                target: app.target.clone(),
            },
        ));
    }
    Err(format!("目标不存在于当前索引 / 插件注册表: {id}"))
}

/// 把结果偏好落盘；失败要把原因回给前端（不能只记日志再让界面提示「已保存」）。
fn save_result_prefs(p: &efto_core::result_prefs::ResultPrefs) -> Result<(), String> {
    let path = efto_core::fsutil::data_root().join("result-prefs.json");
    p.save_to(&path)
        .map_err(|e| format!("结果偏好保存失败：{e}"))
}

// ---------- 轻量串行工作流（spec 2026-12-26-light-workflows） ----------

/// 工作流状态：可编排动作目录 + 已保存的工作流。
#[tauri::command]
pub fn workflow_state(data: State<'_, Shared>) -> serde_json::Value {
    crate::workflow::state(&data)
}

/// 保存一个新工作流（校验不过就不写）。
#[tauri::command]
pub fn workflow_save(
    workflow: serde_json::Value,
    data: State<'_, Shared>,
) -> Result<serde_json::Value, String> {
    let wf = crate::workflow::save_workflow(&data, &workflow)?;
    Ok(serde_json::to_value(wf).unwrap_or(serde_json::Value::Null))
}

/// 替换（按名称）已有工作流。
#[tauri::command]
pub fn workflow_replace(
    workflow: serde_json::Value,
    data: State<'_, Shared>,
) -> Result<serde_json::Value, String> {
    let wf = crate::workflow::replace_workflow(&data, &workflow)?;
    Ok(serde_json::to_value(wf).unwrap_or(serde_json::Value::Null))
}

/// 删除一个工作流。
#[tauri::command]
pub fn workflow_remove(name: String, data: State<'_, Shared>) -> bool {
    crate::workflow::remove_workflow(&data, &name)
}

/// 运行一个工作流：逐步复核权限、串行执行、失败或取消即停。
///
/// 必须是 `async` + `spawn_blocking`：同步命令占着主线程时，`workflow_cancel`
/// 根本没有机会被调用，「取消即停」会变成空话（spec 边界与失败态）。
#[tauri::command]
pub async fn workflow_run(
    run_id: String,
    name: String,
    data: State<'_, Shared>,
) -> Result<serde_json::Value, String> {
    let data = data.inner().clone();
    let lease = crate::workflow::begin_run(&data, format!("settings:{run_id}"))?;
    let out = tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::workflow::execute(&data, &name)
    })
        .await
        .map_err(|e| format!("工作流执行线程失败: {e}"))??;
    serde_json::to_value(out).map_err(|e| format!("工作流结果序列化失败: {e}"))
}

/// 取消当前运行（Esc / 关闭运行面板）。
#[tauri::command]
pub fn workflow_cancel(run_id: String, data: State<'_, Shared>) {
    crate::workflow::cancel_owned(&data, &format!("settings:{run_id}"));
}

// ---------- 配置迁移（spec 2026-12-26-settings-portability） ----------

/// 导出可携带配置（白名单字段；不含密钥、授权、历史、剪贴板、索引与本机路径）。
///
/// 给了 `path` 就写到该文件（走保存对话框），没给就只把 JSON 文本返回给界面。
#[tauri::command]
pub async fn portable_export(
    window: tauri::WebviewWindow,
    data: State<'_, Shared>,
) -> Result<serde_json::Value, String> {
    let settings = data.settings.lock().clone();
    let prefs = data.result_prefs.lock().clone();
    let plugins: Vec<(String, String)> = {
        let reg = data.registry.read();
        reg.plugins()
            .iter()
            .map(|p| (p.id(), p.manifest.version.clone()))
            .collect()
    };
    let text = efto_core::portable::export_json(&settings, &prefs, &plugins);
    // 让用户挑保存位置（取消 → 只把文本给界面，不写文件）
    let picked = tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_parent(&window)
            .set_title("导出配置")
            .set_file_name("efto-config.json")
            .add_filter("JSON", &["json"])
            .save_file()
    })
    .await
    .map_err(|e| format!("保存对话框失败：{e}"))?;
    let Some(path) = picked else {
        return Ok(serde_json::json!({ "ok": true, "written": false, "text": text }));
    };
    std::fs::write(&path, text.as_bytes()).map_err(|e| format!("写入失败：{e}"))?;
    Ok(serde_json::json!({
        "ok": true,
        "written": true,
        "path": path.to_string_lossy(),
        "text": text,
    }))
}

/// 读取一个配置文件供导入预览（走打开对话框；取消返回 None）。
#[tauri::command]
pub async fn portable_pick_file(window: tauri::WebviewWindow) -> Result<Option<String>, String> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_parent(&window)
            .set_title("导入配置")
            .add_filter("JSON", &["json"])
            .pick_file()
    })
    .await
    .map_err(|e| format!("打开对话框失败：{e}"))?;
    let Some(path) = picked else {
        return Ok(None);
    };
    std::fs::read_to_string(&path)
        .map(Some)
        .map_err(|e| format!("读取失败：{e}"))
}

/// 导入预览：解析并列出新增 / 覆盖 / 冲突 / 不支持项（**不写任何配置**）。
#[tauri::command]
pub fn portable_preview(
    text: String,
    data: State<'_, Shared>,
) -> Result<efto_core::portable::ImportPreview, String> {
    let incoming = efto_core::portable::parse_import(&text).map_err(|e| e.message())?;
    let settings = data.settings.lock().clone();
    let prefs = data.result_prefs.lock().clone();
    let installed: Vec<(String, String)> = {
        let reg = data.registry.read();
        reg.plugins()
            .iter()
            .map(|p| (p.id(), p.manifest.version.clone()))
            .collect()
    };
    let mut pv = efto_core::portable::preview(&incoming, &settings, &prefs, &installed);
    // 原文里出现的非白名单字段（本机路径 / 密钥 / 授权 / 历史…）一律列为「不支持」，
    // 应用时不会写进本机（平台路径需用户自己映射，敏感数据绝不带入）
    for field in efto_core::portable::non_portable_fields(&text) {
        pv.push(efto_core::portable::PreviewItem {
            kind: "unsupported".into(),
            name: field,
            action: efto_core::portable::PreviewAction::Unsupported,
            note: "不在白名单里（本机路径 / 敏感数据），不会导入".into(),
        });
    }
    Ok(pv)
}

/// 应用导入：先备份原配置，写入失败或热键应用失败都**恢复原配置**。
#[tauri::command]
pub fn portable_apply(
    text: String,
    app: AppHandle,
    data: State<'_, Shared>,
) -> Result<serde_json::Value, String> {
    let incoming = efto_core::portable::parse_import(&text).map_err(|e| e.message())?;
    let settings_before = data.settings.lock().clone();
    let prefs_before = data.result_prefs.lock().clone();
    // 预览基于当前状态（调用方看到的就是这个）
    let pv = {
        let installed: Vec<(String, String)> = {
            let reg = data.registry.read();
            reg.plugins().iter().map(|p| (p.id(), p.manifest.version.clone())).collect()
        };
        efto_core::portable::preview(&incoming, &settings_before, &prefs_before, &installed)
    };
    // 备份（写盘一份，便于人工恢复）
    let backup_path = efto_core::fsutil::data_root().join("settings.pre-import.json");
    let prefs_path = efto_core::fsutil::data_root().join("result-prefs.json");
    // 应用：备份 → 写设置 → 写结果偏好 → 重新应用热键；任一步失败都恢复原配置与注册状态
    let mut settings_now = settings_before;
    let mut prefs_now = prefs_before;
    let applied = crate::portable::apply_import(
        &incoming,
        &pv,
        &mut settings_now,
        &mut prefs_now,
        &backup_path,
        |s| s.save().map_err(|e| e.to_string()),
        |p| p.save_to(&prefs_path),
        || crate::hotkey::rebind(&app),
    )?;
    *data.settings.lock() = settings_now;
    *data.result_prefs.lock() = prefs_now;
    Ok(serde_json::json!({
        "ok": true,
        "applied": applied.applied,
        "skipped": applied.skipped,
        "backup": applied.backup,
    }))
}

// ---------- 插件来源与手动更新（spec 2026-12-26-plugin-distribution） ----------

/// 当前配置的插件源（默认无源）与已安装来源（离线也能看）。
#[tauri::command]
pub fn plugin_sources(data: State<'_, Shared>) -> serde_json::Value {
    crate::source::installed_sources(&data)
}

/// 保存源配置（每个 URL 必须 https；默认 enabled=false 不发请求）。
#[tauri::command]
pub fn plugin_sources_save(
    config: serde_json::Value,
    window: tauri::WebviewWindow,
) -> Result<serde_json::Value, String> {
    require_host_window(&window)?;
    let cfg: efto_core::plugins::SourceConfig = serde_json::from_value(config)
        .map_err(|e| format!("源配置格式错误: {e}"))?;
    crate::source::save_sources(&cfg)?;
    Ok(serde_json::to_value(cfg).unwrap_or(serde_json::Value::Null))
}

/// 检查更新（**只有用户点它**才发请求）：返回待确认项与错误。
#[tauri::command]
pub fn plugin_sources_check(
    window: tauri::WebviewWindow,
    data: State<'_, Shared>,
) -> Result<serde_json::Value, String> {
    require_host_window(&window)?;
    crate::source::check_updates(&data)
}

/// 执行已确认的更新（下载 → 摘要 → 暂存校验 → 备份 → 切换；失败保留旧版）。
#[tauri::command]
pub fn plugin_sources_apply(
    plugin: String,
    window: tauri::WebviewWindow,
    data: State<'_, Shared>,
) -> Result<serde_json::Value, String> {
    require_host_window(&window)?;
    crate::source::apply_update(&data, &plugin)
}

// ---------- 插件声明式视图（列表/表单） ----------

/// 共享视图窗口打开时拉取当前待结算请求（没有返回 null）。
#[tauri::command]
pub fn plugin_view_data(app: AppHandle) -> Value {
    crate::plugin_view::current_payload(&app)
}

/// 页面握手就绪：宿主补发排队的渲染指令。
#[tauri::command]
pub fn plugin_view_ready(app: AppHandle) {
    crate::plugin_view::flush_ready(&app);
}

/// 确认提交（列表给 id 字符串；表单给字段值对象）。按规格校验后结算给插件。
#[tauri::command]
pub fn plugin_view_submit(
    request_id: u64,
    value: Value,
    app: AppHandle,
) -> Result<(), String> {
    crate::plugin_view::submit(&app, request_id, value)
}

/// 取消：结算为 null（只结算一次）。
#[tauri::command]
pub fn plugin_view_cancel(request_id: u64, app: AppHandle) -> bool {
    crate::plugin_view::cancel(&app, request_id)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ActionsData {
    pub text: String,
    pub ids: Vec<&'static str>,
    /// 上下文类型（url / json / text / image / file）；空选区时为 `none`。
    pub context_kind: String,
    /// 上下文来源（selection / picked_file）；空选区时为 `none`。
    pub context_source: String,
    /// 不透明引用编号（执行时回传校验）；空选区时 0。
    pub context_id: u64,
}

#[tauri::command]
pub fn actions_data(data: State<'_, Shared>) -> ActionsData {
    let text = data.selection.lock().clone().unwrap_or_default();
    let (translate, ai) = selection_plugins(&data);
    // 上下文会话（spec 2026-12-26-context-routing）：类型由 core 分类，动作由类型给出，
    // 推荐阶段只给动作 id —— 不把正文交给插件。
    let refs = data.context_refs.lock();
    let (kind, source, id, actions): (String, String, u64, Vec<&'static str>) =
        match refs.current() {
            Some(r) => {
                let from_core =
                    efto_core::context::recommended_actions(r.kind, translate, ai);
                (r.kind.as_str().to_string(), r.source.as_str().to_string(), r.id, from_core)
            }
            None => (
                "none".into(),
                "none".into(),
                0,
                crate::universal::action_ids(&text, translate, ai),
            ),
        };
    drop(refs);
    ActionsData {
        ids: actions,
        text,
        context_kind: kind,
        context_source: source,
        context_id: id,
    }
}

/// 通用动作菜单是否给出"翻译 / AI"：模型已配置，且对应插件已安装、启用。
fn selection_plugins(data: &Shared) -> (bool, bool) {
    if data.settings.lock().models.is_empty() {
        return (false, false);
    }
    let registry = data.registry.read();
    (
        registry.get(crate::universal::TRANSLATE_PLUGIN).is_some(),
        registry.get(crate::universal::AI_PLUGIN).is_some(),
    )
}

/// 把选中文本交给插件：翻译走无 UI 后端（结果内联到主窗口），
/// AI 插件自行打开 UI 并预填文本。调用前复核模型与插件，避免菜单过期后静默失败。
fn run_selection_plugin(
    app: &AppHandle,
    data: &Shared,
    plugin_id: &str,
    cmd: &str,
    text: &str,
) -> Result<String, String> {
    if text.is_empty() {
        return Err("没有选中的文本".into());
    }
    if data.settings.lock().models.is_empty() {
        return Err("未配置模型：请在 设置 → 模型 中添加模型".into());
    }
    let out = open_plugin(app, data, plugin_id, cmd, text)?;
    windows::hide_actions(app);
    Ok(out.message)
}

/// 选中即处理（spec 2026-12-27-selection-json）：JSON 格式化 / 压缩的纯逻辑入口。
///
/// 动作只接受 `json.pretty`（两空格缩进）与 `json.compact`（只去字符串外空白）；
/// 内容由 core 的保真变换处理，无法无损处理时把明确原因作为错误返回。
fn json_action_output(action: &str, src: &str) -> Result<String, String> {
    use efto_core::json_tool::{compact_json, format_json, JsonOp};
    let op = JsonOp::parse_id(action).ok_or_else(|| format!("未知 JSON 动作: {action}"))?;
    match op {
        JsonOp::Format => format_json(src).map_err(|e| e.message()),
        JsonOp::Compact => compact_json(src).map_err(|e| e.message()),
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn actions_run(
    action: String,
    context_id: Option<u64>,
    copy: Option<bool>,
    app: AppHandle,
    data: State<'_, Shared>,
) -> Result<String, String> {
    // 执行前按引用校验授权（spec 边界与失败态）：会话已取消 / 引用过期 / 动作不适用当前类型
    // 都拒绝，避免窗口停留期间旧引用触发动作。
    // 参数按 snake_case 反序列化：前端传的就是 `context_id`（Tauri 默认会把参数名转成
    // camelCase `contextId`，导致 `context_id` 永远拿不到值、过期引用校验被绕过）。
    let session_body: Option<String> = {
        let refs = data.context_refs.lock();
        if refs.current().is_some() {
            // 全部类型统一按推荐集判定（`paste` 已在 `recommended_actions` 的文本类里，
            // 原先那条「文本类特判 paste」的兜底已经没有意义）
            let r = refs.authorize(context_id, &action)?;
            Some(r.body.clone())
        } else if matches!(action.as_str(), "json.pretty" | "json.compact") {
            // 选中即处理（spec 2026-12-27-selection-json）：没有活动会话就不处理，
            // 绝不回用上一次的选区文本。
            return Err("上下文会话已取消或已过期，请重新选中内容后再试".into());
        } else {
            None
        }
    };
    let text = data.selection.lock().clone().unwrap_or_default();
    let text = text.trim().to_string();
    match action.as_str() {
        // 选中即处理：JSON 保真格式化 / 压缩（spec 2026-12-27-selection-json）。
        // copy = false/缺省：返回变换结果纯文本（前端做预览）；
        // copy = true：宿主按会话正文**重新计算**后写剪贴板（不信任前端文本），失败保留预览可重试。
        "json.pretty" | "json.compact" => {
            let src = session_body.unwrap_or_default();
            let out = json_action_output(&action, &src)?;
            if copy == Some(true) {
                crate::host::copy_text(&out).map_err(|e| e.to_string())?;
                Ok("已复制到剪贴板".into())
            } else {
                Ok(out)
            }
        }
        "copy" => {
            if text.is_empty() {
                return Err("没有选中的文本".into());
            }
            crate::host::copy_text(&text).map_err(|e| e.to_string())?;
            Ok("已复制到剪贴板".into())
        }
        "paste" => {
            if text.is_empty() {
                return Err("没有选中的文本".into());
            }
            crate::host::copy_text(&text).map_err(|e| e.to_string())?;
            windows::hide_actions(&app);
            let hwnd = crate::guide::last().map(|w| w.hwnd);
            tauri::async_runtime::spawn_blocking(move || match hwnd {
                Some(hwnd) => crate::winclip::paste_to(hwnd)
                    .map(|_| "已粘贴到前台窗口".to_string())
                    .map_err(|e| format!("{e}；内容已复制到剪贴板")),
                None => Ok("已复制（没有可粘贴的前台窗口）".to_string()),
            })
            .await
            .map_err(|e| format!("粘贴失败: {e}"))?
        }
        "web" => {
            if text.is_empty() {
                return Err("没有选中的文本".into());
            }
            let encoded =
                percent_encoding::utf8_percent_encode(&text, percent_encoding::NON_ALPHANUMERIC);
            let url = format!("https://www.bing.com/search?q={encoded}");
            efto_core::apps::launch::shell_open(&url, None).map_err(|e| e.to_string())?;
            windows::hide_actions(&app);
            Ok("已用浏览器搜索".into())
        }
        "translate" => run_selection_plugin(
            &app,
            &data,
            crate::universal::TRANSLATE_PLUGIN,
            "翻译",
            &text,
        ),
        "ai" => run_selection_plugin(&app, &data, crate::universal::AI_PLUGIN, "ai", &text),
        "open" => {
            if text.is_empty() {
                return Err("没有可打开的内容".into());
            }
            let looks_url = text.starts_with("http://")
                || text.starts_with("https://")
                || text.starts_with("www.");
            if !looks_url && !std::path::Path::new(&text).exists() {
                return Err("内容既不是链接也不是已存在的路径".into());
            }
            efto_core::apps::launch::shell_open(&text, None).map_err(|e| e.to_string())?;
            windows::hide_actions(&app);
            Ok("已打开".into())
        }
        // 文件类上下文的动作（spec 2026-12-26-context-routing）
        "copy_path" => {
            if text.is_empty() {
                return Err("没有可复制的内容".into());
            }
            crate::host::copy_text(&text).map_err(|e| e.to_string())?;
            Ok("已复制路径".into())
        }
        "reveal" => {
            if text.is_empty() || !std::path::Path::new(&text).exists() {
                return Err("路径不存在".into());
            }
            efto_core::apps::launch::reveal_in_folder(&text).map_err(|e| e.to_string())?;
            windows::hide_actions(&app);
            Ok("已在资源管理器中定位".into())
        }
        "preview" => {
            if text.is_empty() || !std::path::Path::new(&text).exists() {
                return Err("路径不存在".into());
            }
            let payload = crate::preview::build(&SearchHit::new(
                efto_core::ItemKind::File,
                format!("file:{text}"),
                text.clone(),
                0.0,
                efto_core::search::HitPayload::Open { path: text.clone() },
            ))
            .ok_or_else(|| "该文件不支持预览".to_string())?;
            crate::windows::show_preview(&app, &format!("ctx:{text}"), payload);
            windows::hide_actions(&app);
            Ok("已打开预览".into())
        }
        other => Err(format!("未知通用动作: {other}")),
    }
}

#[tauri::command]
pub fn hide_actions(app: AppHandle) {
    // 取消/关闭会话：释放上下文引用（旧 id 立即失效，旧窗口不能用旧引用触发动作）
    if let Some(data) = app.try_state::<Shared>() {
        let released = data.context_refs.lock().cancel();
        if released.is_some() {
            *data.selection.lock() = None;
        }
    }
    windows::hide_actions(&app);
}

#[tauri::command]
pub fn show_file_buffer(app: AppHandle) {
    windows::show_files(&app);
}

/// 显式选取文件（系统文件选择框）建上下文会话：图片 / 文件两类。
///
/// 只有真实文件选择对话框的结果才建文件上下文（spec 行为约定 1）；
/// 文本里的路径不会走这里、也不会自动读盘。
#[tauri::command]
pub async fn pick_context_files(
    window: tauri::WebviewWindow,
    data: State<'_, Shared>,
) -> Result<ContextPick, String> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_parent(&window)
            .set_title("选择文件")
            .pick_file()
            .map(|p| p.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| format!("文件选择框失败：{e}"))?;
    let Some(path) = picked else {
        return Err("已取消".into());
    };
    let mut refs = data.context_refs.lock();
    let Some(session) =
        refs.open_file(&path, efto_core::context::ContextSource::PickedFile)
    else {
        return Err("无法识别所选文件".into());
    };
    let summary = session.summary();
    drop(refs);
    *data.selection.lock() = Some(path);
    Ok(ContextPick {
        kind: summary.kind,
        source: summary.source,
        actions: summary.actions,
        text: data.selection.lock().clone().unwrap_or_default(),
    })
}

/// `pick_context_files` 的返回：上下文类型/来源/动作与所选路径（不含文件内容）。
#[derive(Debug, Clone, serde::Serialize)]
pub struct ContextPick {
    pub kind: String,
    pub source: String,
    pub actions: Vec<String>,
    pub text: String,
}

#[tauri::command]
pub fn hide_files(app: AppHandle) {
    windows::hide_files(&app);
}

/// 非 Windows 平台的文件检索体检（macOS：Spotlight / mdfind）。
///
/// 设置页据此把「Everything 文件检索」换成「文件检索（Spotlight）」，
/// 避免 mac 用户看到 es.exe 下载按钮以为功能坏了。
#[derive(Debug, Clone, serde::Serialize)]
pub struct FileSearchStatus {
    /// 检索通道：spotlight | none
    pub channel: String,
    /// 是否可用（mdfind 存在且有可检索目录）
    pub ready: bool,
    /// 实际参与检索的目录（默认 + 用户追加，绝对路径）。
    pub dirs: Vec<String>,
    /// 默认常用目录中存在的那些（前端据此把"默认"与"用户添加"分开显示）。
    pub default_dirs: Vec<String>,
    pub message: String,
}

#[tauri::command]
pub fn file_search_status(data: State<'_, Shared>) -> FileSearchStatus {
    let settings = data.settings.lock().clone();
    let dirs: Vec<String> = settings
        .effective_file_search_dirs()
        .into_iter()
        .map(|p| p.display().to_string())
        .collect();
    let default_dirs: Vec<String> = efto_core::search::spotlight::default_search_dirs()
        .into_iter()
        .map(|p| p.display().to_string())
        .collect();
    if cfg!(target_os = "macos") {
        let has_mdfind = efto_core::exec::lookup("mdfind").is_some();
        let (ready, message) = match (has_mdfind, dirs.is_empty()) {
            (false, _) => (false, "未找到 /usr/bin/mdfind，文件检索不可用".to_string()),
            (true, true) => (
                false,
                "没有可检索的目录（默认目录不存在且未添加任何目录）".to_string(),
            ),
            (true, false) => (true, "Spotlight 索引就绪（系统自带）".to_string()),
        };
        return FileSearchStatus {
            channel: "spotlight".into(),
            ready,
            dirs,
            default_dirs,
            message,
        };
    }
    FileSearchStatus {
        channel: "none".into(),
        ready: false,
        dirs,
        default_dirs,
        message: "当前平台的文件检索通道由 Everything 提供，见下方 Everything 区块".into(),
    }
}

/// 追加一个 Spotlight 检索目录（设置页「添加目录」走系统目录选择框后再调这里）。
///
/// 只接受**绝对路径且存在**的目录：mdfind 的 `-onlyin` 必须是绝对路径（相对路径
/// 会按当前工作目录解释），而且不存在的目录加进去只会让设置页显示一条死配置。
#[tauri::command]
pub fn add_file_search_dir(
    path: String,
    data: State<'_, Shared>,
) -> Result<FileSearchStatus, String> {
    let p = PathBuf::from(path.trim());
    if !p.is_absolute() {
        return Err("只能添加绝对路径目录".into());
    }
    if !p.is_dir() {
        return Err(format!("不是有效目录：{}", p.display()));
    }
    {
        let mut s = data.settings.lock();
        if !s.file_search_dirs.contains(&p) {
            s.file_search_dirs.push(p);
            s.save().map_err(|e| format!("保存设置失败: {e}"))?;
        } else {
            return Err("该目录已在检索范围里".into());
        }
    }
    Ok(file_search_status(data))
}

/// 移除一个用户追加的检索目录（默认三个目录不受影响）。
#[tauri::command]
pub fn remove_file_search_dir(
    path: String,
    data: State<'_, Shared>,
) -> Result<FileSearchStatus, String> {
    let p = PathBuf::from(path.trim());
    {
        let mut s = data.settings.lock();
        let before = s.file_search_dirs.len();
        s.file_search_dirs.retain(|d| d != &p);
        if s.file_search_dirs.len() == before {
            return Err("该目录不在用户添加列表里（默认目录不能移除）".into());
        }
        s.save().map_err(|e| format!("保存设置失败: {e}"))?;
    }
    Ok(file_search_status(data))
}

/// Everything 环境体检：设置页据此显示"就绪 / 只缺 es.exe / 完全没装"。
#[derive(Debug, Clone, serde::Serialize)]
pub struct EverythingStatus {
    /// ready | missing_es | mismatch
    pub state: String,
    pub es_path: Option<String>,
    pub everything_installed: bool,
    pub message: String,
    pub download_es_url: String,
    pub download_everything_url: String,
}

const ES_DOWNLOAD_URL: &str = "https://www.voidtools.com/es.zip";
const EVERYTHING_DOWNLOAD_URL: &str = "https://www.voidtools.com/downloads/";

/// 把设置页生成的文案（如「让 Agent 帮我安装」的提示词）复制到剪贴板。
#[tauri::command]
pub fn copy_to_clipboard(text: String) -> Result<(), String> {
    crate::host::copy_text(&text).map(|_| ())
}

#[tauri::command]
pub fn everything_status(data: State<'_, Shared>) -> EverythingStatus {
    let hint = data.settings.lock().everything_es_path.clone();
    everything_state(hint.as_deref().map(std::path::Path::new))
}

/// Everything 体检的判定本体。设置页与 CLI 的 `capabilities` 共用，避免两套结论。
pub(crate) fn everything_state(hint: Option<&std::path::Path>) -> EverythingStatus {
    use efto_core::exec;
    let installed = exec::everything_installed();
    let (state, es_path, message) = match exec::lookup("es") {
        None => ("mismatch", None, "未配置 es 白名单，文件检索不可用".to_string()),
        Some(a) => match exec::resolve_verified(a, hint) {
            Ok(p) => (
                "ready",
                Some(p.display().to_string()),
                "Everything 命令行检索就绪".to_string(),
            ),
            Err(exec::ExecError::DigestMismatch { path, .. }) => (
                "mismatch",
                Some(path),
                "找到 es.exe，但版本校验失败（文件可能被替换），已拒绝执行".to_string(),
            ),
            Err(_) if installed => (
                "missing_es",
                None,
                "已安装 Everything，但缺少命令行工具 es.exe（下载后放到数据目录或 PATH 即可）"
                    .to_string(),
            ),
            Err(_) => (
                "missing_es",
                None,
                "未检测到 Everything，文件检索不可用；安装后可在设置里重新检测".to_string(),
            ),
        },
    };
    EverythingStatus {
        state: state.into(),
        es_path,
        everything_installed: installed,
        message,
        download_es_url: ES_DOWNLOAD_URL.into(),
        download_everything_url: EVERYTHING_DOWNLOAD_URL.into(),
    }
}

/// 下载官方 es.zip、校验 sha256 后安装到数据目录。
/// 走阻塞线程池：下载可能持续数秒，不能卡住主线程。
#[tauri::command]
pub async fn install_es() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let a = efto_core::exec::lookup("es").ok_or("未配置 es 白名单")?;
        let p = efto_core::exec::fetch_and_install(a).map_err(|e| e.to_string())?;
        Ok(p.display().to_string())
    })
    .await
    .map_err(|e| format!("安装任务失败: {e}"))?
}

/// 从用户手动下载的官方 zip / es.exe 安装（自动下载失败时的兜底）。
#[tauri::command]
pub async fn install_es_from_bytes(data: Vec<u8>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let a = efto_core::exec::lookup("es").ok_or("未配置 es 白名单")?;
        let p = efto_core::exec::install_from_local(a, &data).map_err(|e| e.to_string())?;
        Ok(p.display().to_string())
    })
    .await
    .map_err(|e| format!("安装任务失败: {e}"))?
}

#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    efto_core::apps::launch::shell_open(&url, None).map_err(|e| e.to_string())
}

/// 平台权限状态（macOS：辅助功能 / 屏幕录制）。设置页"权限"区块与缺权限报错都读它。
#[tauri::command]
pub fn permission_status() -> serde_json::Value {
    crate::permissions::status()
}

/// 请求屏幕录制权限（触发系统引导）；辅助功能只能去系统设置手动开。
#[tauri::command]
pub fn request_permission(kind: String) -> Result<String, String> {
    match kind.as_str() {
        "screen_recording" => {
            crate::permissions::request_screen_recording();
            Ok(format!(
                "已请求屏幕录制权限：当前状态 {}",
                if crate::permissions::screen_recording_allowed() {
                    "已授权"
                } else {
                    "未授权（请在系统设置中勾选 efto）"
                }
            ))
        }
        "accessibility" => Err(
            "辅助功能权限需在 系统设置 → 隐私与安全性 → 辅助功能 中手动勾选 efto".into(),
        ),
        other => Err(format!("未知权限类型: {other}")),
    }
}

/// 打开系统设置的权限页（macOS）。kind: accessibility / screen_recording。
#[tauri::command]
pub fn open_permission_settings(kind: String) -> Result<String, String> {
    let pane = match kind.as_str() {
        "accessibility" => "com.apple.preference.security?Privacy_Accessibility",
        "screen_recording" => "com.apple.preference.security?Privacy_ScreenCapture",
        other => return Err(format!("未知权限类型: {other}")),
    };
    let uri = efto_core::search::sys_settings::pane_uri(pane)
        .ok_or_else(|| format!("设置页未收录: {pane}"))?;
    efto_core::apps::launch::shell_open(&uri, None).map_err(|e| e.to_string())?;
    Ok("已打开系统设置".into())
}

/// 前端平台适配信息：shell 下拉、工具清单、功能开关都以宿主为单一事实源
/// （`config::KNOWN_TOOLS` / `CommandShell::available_on_platform` / `BuiltinAction`），
/// 前端只按这份清单展示或隐藏，不自己猜平台。
#[tauri::command]
pub fn platform_info() -> serde_json::Value {
    use efto_core::config::CommandShell;
    use efto_core::search::BuiltinAction;
    let shells: Vec<serde_json::Value> = [
        CommandShell::Powershell,
        CommandShell::Pwsh,
        CommandShell::Cmd,
        CommandShell::GitBash,
        CommandShell::Wsl,
        CommandShell::Zsh,
        CommandShell::Bash,
        CommandShell::Fish,
        CommandShell::Custom,
    ]
    .iter()
    .filter(|s| s.available_on_platform())
    .map(|s| serde_json::to_value(s).unwrap_or_default())
    .collect();
    serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "official_update": crate::official_update::availability(),
        "platform": if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        },
        "default_shell": serde_json::to_value(CommandShell::default()).unwrap_or_default(),
        "shells": shells,
        "tools": efto_core::config::KNOWN_TOOLS,
        "features": {
            "screenshot": BuiltinAction::Screenshot.supported_on_platform(),
            "tile_windows": BuiltinAction::TileWindows.supported_on_platform(),
            "shortcut_guide": BuiltinAction::ShortcutGuide.supported_on_platform(),
            "system_status": BuiltinAction::SystemStatus.supported_on_platform(),
            "universal_actions": BuiltinAction::UniversalActions.supported_on_platform(),
            "file_buffer": BuiltinAction::FileBuffer.supported_on_platform(),
            // 终端模式要接 Terminal.app / 新建控制台窗口，非 Windows 是 v1.5
            "terminal_mode": cfg!(windows),
            // 「打开方式」注册走 HKCU\Software\Classes，macOS 需要另做 Info.plist /
            // LSSetDefaultRoleHandlerForContentType，当前 assoc::register 在非 Windows 明确报错
            "file_assoc": cfg!(windows),
            // 开机启动写 HKCU\...\Run，macOS 要另做 LaunchAgent，见 docs/macos-parity-todo.md
            "autostart": efto_core::autostart::available(),
        }
    })
}

#[tauri::command]
pub fn get_settings(data: State<'_, Shared>) -> Settings {
    data.settings.lock().clone()
}

/// 当前主题模式。前端页面启动时用它对齐磁盘设置（本地缓存只负责避免首帧闪白）。
#[tauri::command]
pub fn theme_mode(data: State<'_, Shared>) -> efto_core::config::ThemeMode {
    data.settings.lock().theme
}

/// 当前外观参数。页面启动时用它对齐磁盘设置（本地缓存只负责避免首帧闪动）。
#[tauri::command]
pub fn appearance_settings(data: State<'_, Shared>) -> efto_core::config::Appearance {
    data.settings.lock().appearance.clone()
}

/// 前端性能探针上报：`wake_focus`（热键回调 → 输入框聚焦）与 `input_to_frame`
/// （输入 → 列表渲染后下一帧）。探针未开启时直接返回 `ok:false`，宿主不落任何样本。
/// 只接收会话编号、分段名和毫秒数 —— 没有查询词字段，前端也无法塞进来。
#[tauri::command]
pub fn perf_report(
    session: String,
    name: String,
    ms: f64,
    data: State<'_, Shared>,
) -> Value {
    if !matches!(
        name.as_str(),
        "wake_focus" | "input_to_frame" | "plugin_first" | "plugin_reuse"
    ) {
        return json!({ "ok": false, "reason": "unknown_segment" });
    }
    let probe = data.perf.lock();
    if !probe.is_enabled() {
        return json!({ "ok": false, "reason": "probe_disabled" });
    }
    probe.record(&session, &name, ms, true);
    json!({ "ok": true })
}

/// 解析后的界面语言；前端 i18n 用它决定加载哪个词典。
#[tauri::command]
pub fn ui_language(data: State<'_, Shared>) -> Value {
    let s = data.settings.lock();
    json!({
        "language": crate::i18n::resolve(&s),
        "setting": s.language,
    })
}

#[derive(Debug, Deserialize)]
pub struct SettingsPatch {
    #[serde(default)]
    pub official_update_check: Option<bool>,
    #[serde(default)]
    pub hotkey: Option<String>,
    #[serde(default)]
    pub max_results: Option<usize>,
    #[serde(default)]
    pub refresh_interval_secs: Option<u64>,
    #[serde(default)]
    pub enable_registry: Option<bool>,
    #[serde(default)]
    pub enable_dir_scan: Option<bool>,
    /// 是否把 Chrome / Edge 收藏夹纳入搜索。
    #[serde(default)]
    pub enable_bookmarks: Option<bool>,
    /// 界面主题：system / dark / light。
    #[serde(default)]
    pub theme: Option<efto_core::config::ThemeMode>,
    /// 外观自定义（整体替换；非法值由后端收敛）。
    #[serde(default)]
    pub appearance: Option<efto_core::config::Appearance>,
    #[serde(default)]
    pub hide_on_blur: Option<bool>,
    #[serde(default)]
    pub always_on_top: Option<bool>,
    #[serde(default)]
    pub extra_dirs: Option<Vec<std::path::PathBuf>>,
    #[serde(default)]
    pub plugin_dirs: Option<Vec<std::path::PathBuf>>,
    #[serde(default)]
    pub ignore_globs: Option<Vec<String>>,
    /// 默认面板第二行展示哪些常用工具（未知 id 会被丢弃）。
    #[serde(default)]
    pub tools: Option<Vec<String>>,
    /// Node.js 解释器路径；空字符串表示清除配置。
    #[serde(default)]
    pub node_path: Option<String>,
    /// Python 解释器路径；空字符串表示清除配置。
    #[serde(default)]
    pub python_path: Option<String>,
    /// 模型列表（OpenAI 兼容）。只在这个字段出现时整体替换。
    #[serde(default)]
    pub models: Option<Vec<efto_core::config::ModelConfig>>,
    /// 默认模型 id；空字符串表示交给后端选第一个。
    #[serde(default)]
    pub default_model: Option<String>,
    /// 是否允许在搜索框里用前缀执行命令。
    #[serde(default)]
    pub command_enabled: Option<bool>,
    /// 命令前缀；非法（含字母数字/空白）会直接报错。
    #[serde(default)]
    pub command_prefix: Option<String>,
    #[serde(default)]
    pub command_shell: Option<efto_core::config::CommandShell>,
    /// 自定义 Shell 路径；空字符串表示清除（走自动发现）。
    #[serde(default)]
    pub command_shell_path: Option<String>,
    #[serde(default)]
    pub command_wsl_distro: Option<String>,
    #[serde(default)]
    pub command_custom_args: Option<String>,
    #[serde(default)]
    pub command_timeout_secs: Option<u64>,
    #[serde(default)]
    pub command_run_mode: Option<efto_core::config::CommandRunMode>,
    #[serde(default)]
    pub language: Option<efto_core::config::Language>,
    /// 通用动作总开关。
    #[serde(default)]
    pub universal_actions_enabled: Option<bool>,
    /// 通用动作热键；与唤起热键相同时后端会自动换一个可用键位。
    #[serde(default)]
    pub universal_actions_hotkey: Option<String>,
    /// 划词翻译热键；空字符串表示不绑定。
    #[serde(default)]
    pub selection_translate_hotkey: Option<String>,
    /// 自定义网页搜索引擎（整体替换）。
    #[serde(default)]
    pub web_searches: Option<Vec<efto_core::websearch::WebSearch>>,
    /// 本地无结果时是否兜底到网页搜索。
    #[serde(default)]
    pub web_search_fallback: Option<bool>,
    /// 兜底使用的引擎关键词。
    #[serde(default)]
    pub web_search_engine: Option<String>,
    /// 内置工具的独立热键（整体替换）。
    #[serde(default)]
    pub tool_hotkeys: Option<std::collections::BTreeMap<String, String>>,
    /// 截图保存目录；空字符串表示恢复系统默认目录。
    #[serde(default)]
    pub shot_dir: Option<String>,
    /// 截图输出格式：png / jpeg。
    #[serde(default)]
    pub shot_format: Option<efto_core::config::ShotFormat>,
    /// JPEG 质量（越界由后端夹到 60–100）。用 i64 接收，避免越界 JSON 反序列化失败。
    #[serde(default)]
    pub shot_jpeg_quality: Option<i64>,
    /// 普通截图文件名模板。
    #[serde(default)]
    pub shot_name_template: Option<String>,
    /// 长截图文件名模板。
    #[serde(default)]
    pub shot_long_name_template: Option<String>,
    /// 复制或钉图时是否同时保存。
    #[serde(default)]
    pub shot_also_save_on_copy: Option<bool>,
    /// 截图时鼠标下窗口/控件自动识别模式：off / window / smart（非法值回落 window）。
    #[serde(default)]
    pub shot_detect_mode: Option<String>,
    /// 性能探针开关：只记录匿名会话编号、分段名与毫秒数，默认关闭。
    #[serde(default)]
    pub perf_probe_enabled: Option<bool>,
    /// 本地查询习惯学习开关，默认关闭。
    #[serde(default)]
    pub query_learning_enabled: Option<bool>,
    /// 主窗口定位模式：current / pointer / foreground / fixed（非法值回落 current）。
    #[serde(default)]
    pub monitor_placement: Option<String>,
    /// 固定显示器编号（从 0 起）。
    #[serde(default)]
    pub fixed_monitor: Option<usize>,
    /// 主动取消后恢复原窗口焦点（默认开）。
    #[serde(default)]
    pub restore_focus_on_cancel: Option<bool>,
}

#[tauri::command]
pub fn set_settings(patch: SettingsPatch, app: AppHandle, data: State<'_, Shared>) -> Result<String, String> {
    let (hotkey_changed, theme_changed, language_changed, appearance_changed) = {
        let mut s = data.settings.lock();
        if let Some(v) = patch.official_update_check {
            let svc = crate::official_update::Service::new(env!("CARGO_PKG_VERSION"));
            crate::official_update::set_schedule(&svc, v, env!("CARGO_PKG_VERSION"))?;
        }
        let before = s.hotkey.clone();
        let before_theme = s.theme;
        let before_appearance = s.appearance.clone();
        let before_language = s.language;
        let before_ua = (
            s.universal_actions_enabled,
            s.universal_actions_hotkey.clone(),
        );
        let before_tool_hk = s.tool_hotkeys.clone();
        let before_st = s.selection_translate_hotkey.clone();
        if let Some(v) = patch.hotkey {
            s.hotkey = v;
        }
        if let Some(v) = patch.max_results {
            s.max_results = v.clamp(1, 50);
        }
        if let Some(v) = patch.refresh_interval_secs {
            s.refresh_interval_secs = v;
        }
        if let Some(v) = patch.enable_registry {
            s.enable_registry = v;
        }
        if let Some(v) = patch.enable_dir_scan {
            s.enable_dir_scan = v;
        }
        if let Some(v) = patch.enable_bookmarks {
            s.enable_bookmarks = v;
        }
        if let Some(v) = patch.theme {
            s.theme = v;
        }
        if let Some(v) = patch.appearance {
            s.appearance = v;
        }
        if let Some(v) = patch.hide_on_blur {
            s.hide_on_blur = v;
        }
        if let Some(v) = patch.always_on_top {
            s.always_on_top = v;
        }
        if let Some(v) = patch.extra_dirs {
            s.extra_dirs = v;
        }
        if let Some(v) = patch.plugin_dirs {
            s.plugin_dirs = v;
        }
        if let Some(v) = patch.ignore_globs {
            s.ignore_globs = v;
        }
        if let Some(v) = patch.tools {
            s.tools = efto_core::config::normalize_tools(v);
        }
        if let Some(v) = patch.node_path {
            s.node_path = blank_to_none(v);
        }
        if let Some(v) = patch.python_path {
            s.python_path = blank_to_none(v);
        }
        if let Some(models) = patch.models {
            s.models = efto_core::config::Settings::validate_models(models)?;
        }
        if let Some(v) = patch.default_model {
            s.default_model = blank_to_none(v);
        }
        if let Some(v) = patch.command_enabled {
            s.command_enabled = v;
        }
        if let Some(v) = patch.command_prefix {
            s.command_prefix = efto_core::config::Settings::validate_command_prefix(&v)?;
        }
        if let Some(v) = patch.command_shell {
            s.command_shell = v;
        }
        if let Some(v) = patch.command_shell_path {
            s.command_shell_path = blank_to_none(v);
        }
        if let Some(v) = patch.command_wsl_distro {
            s.command_wsl_distro = blank_to_none(v);
        }
        if let Some(v) = patch.command_custom_args {
            s.command_custom_args = v;
        }
        if let Some(v) = patch.command_timeout_secs {
            s.command_timeout_secs = v;
        }
        if let Some(v) = patch.command_run_mode {
            s.command_run_mode = v;
        }
        if let Some(v) = patch.language {
            s.language = v;
        }
        if let Some(v) = patch.universal_actions_enabled {
            s.universal_actions_enabled = v;
        }
        if let Some(v) = patch.universal_actions_hotkey {
            s.universal_actions_hotkey = v;
        }
        if let Some(v) = patch.selection_translate_hotkey {
            s.selection_translate_hotkey = v;
        }
        if let Some(v) = patch.web_searches {
            s.web_searches = v;
        }
        if let Some(v) = patch.web_search_fallback {
            s.web_search_fallback = v;
        }
        if let Some(v) = patch.web_search_engine {
            s.web_search_engine = v;
        }
        if let Some(v) = patch.tool_hotkeys {
            s.tool_hotkeys = v;
            // 用户显式保存过（哪怕是空表），以后不再补默认值
            s.tool_hotkeys_seeded = true;
        }
        if let Some(v) = patch.shot_dir {
            s.shot_dir = blank_to_none(v).map(std::path::PathBuf::from);
        }
        if let Some(v) = patch.shot_format {
            s.shot_format = v;
        }
        if let Some(v) = patch.shot_jpeg_quality {
            s.shot_jpeg_quality = v.clamp(
                efto_core::config::MIN_SHOT_JPEG_QUALITY as i64,
                efto_core::config::MAX_SHOT_JPEG_QUALITY as i64,
            ) as u8;
        }
        if let Some(v) = patch.shot_name_template {
            s.shot_name_template = v;
        }
        if let Some(v) = patch.shot_long_name_template {
            s.shot_long_name_template = v;
        }
        if let Some(v) = patch.shot_also_save_on_copy {
            s.shot_also_save_on_copy = v;
        }
        if let Some(v) = patch.shot_detect_mode {
            s.shot_detect_mode = efto_core::config::ShotDetectMode::from_raw(&v);
        }
        if let Some(v) = patch.perf_probe_enabled {
            s.perf_probe_enabled = v;
        }
        if let Some(v) = patch.query_learning_enabled {
            s.query_learning_enabled = v;
        }
        if let Some(v) = patch.monitor_placement {
            s.monitor_placement = efto_core::placement::MonitorPlacement::from_raw(&v);
        }
        if let Some(v) = patch.fixed_monitor {
            s.fixed_monitor = v;
        }
        if let Some(v) = patch.restore_focus_on_cancel {
            s.restore_focus_on_cancel = v;
        }
        s.normalize_models();
        s.normalize_command();
        s.normalize_universal_actions();
        s.normalize_selection_translate();
        s.normalize_web_searches();
        s.normalize_tool_hotkeys();
        s.normalize_shot_settings();
        s.normalize_appearance();
        s.normalize_monitor_placement();
        s.save().map_err(|e| e.to_string())?;
        data.perf.lock().set_enabled(s.perf_probe_enabled);
        data.apply_query_learning_enabled(s.query_learning_enabled);
        let ua_changed = before_ua
            != (
                s.universal_actions_enabled,
                s.universal_actions_hotkey.clone(),
            );
        (
            s.hotkey != before
                || ua_changed
                || s.selection_translate_hotkey != before_st
                || s.tool_hotkeys != before_tool_hk,
            s.theme != before_theme,
            s.language != before_language,
            s.appearance != before_appearance,
        )
    };
    if hotkey_changed {
        crate::hotkey::rebind(&app).map_err(|e| e.to_string())?;
    }
    if theme_changed {
        let theme = data.settings.lock().theme;
        // 原生标题栏跟着变；各页面收到广播后用同一模式重画内容区
        crate::windows::apply_theme(&app, theme);
        let _ = app.emit("settings:theme", theme);
    }
    if appearance_changed {
        let appearance = data.settings.lock().appearance.clone();
        let _ = app.emit("settings:appearance", appearance);
    }
    if language_changed {
        // 托盘菜单文本无法原地修改，只能重建；窗口标题同步，页面收到广播后重载。
        let lang = crate::i18n::resolve(&data.settings.lock());
        crate::tray::apply_language(&app, lang);
        crate::windows::apply_language(&app, lang);
        let _ = app.emit("settings:language", lang);
    }
    Ok("设置已保存".into())
}

fn blank_to_none(v: String) -> Option<String> {
    let t = v.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

/// 运行时状态：探测设置里保存的 node / python 解释器是否真的能跑。
#[tauri::command]
pub fn runtime_status(data: State<'_, Shared>) -> Value {
    let mut s = data.settings.lock();
    // 用户在本次会话里把路径清空后重新打开本页，也补一次自动检测
    if crate::state::autofill_runtimes(&mut s) {
        if let Err(e) = s.save() {
            tracing::warn!("自动检测运行时后保存设置失败: {e}");
        }
    }
    json!({
        "node": probe_saved(efto_core::exec::ScriptRuntime::Node, s.node_path.as_deref()),
        "python": probe_saved(efto_core::exec::ScriptRuntime::Python, s.python_path.as_deref()),
    })
}

/// 设置页“检测”按钮：探测一个尚未保存的路径。
#[tauri::command]
pub fn runtime_check(runtime: String, path: String) -> Result<Value, String> {
    let rt = efto_core::exec::script_runtime(&runtime)
        .ok_or_else(|| format!("不支持的运行时 {runtime:?}：只支持 node / python"))?;
    Ok(probe_saved(rt, Some(path.as_str())))
}

/// 帮助文档正文：编译期嵌入，不依赖安装目录里的文件。
#[tauri::command]
pub fn help_document(data: State<'_, Shared>) -> Value {
    let zh = crate::i18n::resolve(&data.settings.lock()) == "zh-CN";
    if zh {
        json!({
            "language": "zh-CN",
            "title": "efto 使用帮助",
            "markdown": HELP_ZH_CN,
        })
    } else {
        json!({
            "language": "en-US",
            "title": "efto Help",
            "markdown": HELP_EN_US,
        })
    }
}

#[tauri::command]
pub fn hide_help(app: AppHandle) {
    windows::hide_help(&app);
}

/// 快捷键指南首屏：识别唤起前的应用，未收录时回退到 Windows 通用数据。
#[tauri::command]
pub fn shortcut_guide_data() -> Value {
    // 执行时复核：记录之后窗口可能已经关掉，不能拿失效的 exe 硬套
    let last = crate::guide::last().filter(|w| crate::winproc::info(w.hwnd).is_some());
    let title = last.as_ref().map(|w| w.title.clone()).unwrap_or_default();
    let exe = last
        .as_ref()
        .map(|w| w.process.clone())
        .filter(|s| !s.trim().is_empty());
    let resolved = efto_core::shortcuts::resolve(exe.as_deref());
    json!({
        "exe": resolved.exe,
        "window_title": title,
        "name": resolved.name,
        "id": resolved.id,
        "fallback": resolved.fallback,
        "set": resolved.set,
        "apps": efto_core::shortcuts::apps(),
    })
}

/// 下拉切换应用：按内置 id 取数据（仍会合并用户覆盖）。
#[tauri::command]
pub fn shortcut_guide_lookup(id: String) -> Result<Value, String> {
    let set = efto_core::shortcuts::by_id(&id)
        .ok_or_else(|| format!("未知的快捷键应用: {id}"))?;
    Ok(json!({
        "id": id,
        "name": set.app.name,
        "exe": set.app.exe.first().cloned().unwrap_or_default(),
        "fallback": false,
        "set": set,
    }))
}

#[tauri::command]
pub fn hide_shortcuts(app: AppHandle) {
    windows::hide_shortcuts(&app);
}

/// 系统状态快照：前端在窗口可见时按秒调用。
///
/// 采集本身很轻（都是系统计数器读取），但仍在命令线程跑，避免阻塞主线程。
/// 差分基线存在共享状态里，窗口放大缩小、反复开关都不会重置采样。
#[tauri::command]
pub fn sysstat_snapshot(data: State<'_, Shared>) -> Value {
    let now = crate::sysstat::sample();
    let mut base = data.sysstat.lock();
    serde_json::to_value(crate::sysstat::compose(&mut base, now)).unwrap_or(Value::Null)
}

#[tauri::command]
pub fn hide_sysstat(app: AppHandle) {
    windows::hide_sysstat(&app);
}

const HELP_ZH_CN: &str = include_str!("../../../docs/help.zh-CN.md");
const HELP_EN_US: &str = include_str!("../../../docs/help.en-US.md");

/// 设置页“检测”按钮（命令分组）：真跑一条 `echo`，确认 Shell 能启动。
#[tauri::command]
pub fn command_check(
    shell: efto_core::config::CommandShell,
    path: String,
    distro: String,
    custom_args: String,
) -> Result<Value, String> {
    let (program, sample) = efto_core::exec::probe_command_shell(
        shell,
        Some(path.as_str()),
        Some(distro.as_str()),
        &custom_args,
    )
    .map_err(|e| e.to_string())?;
    Ok(json!({ "ok": true, "path": program, "sample": sample }))
}

/// 设置页“测试”按钮：用尚未保存的表单值发一次最小请求。
/// 走阻塞线程池：网络请求可能持续数秒，不能卡住主线程。
#[tauri::command]
pub async fn model_check(model: efto_core::config::ModelConfig) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || crate::ai::probe(&model))
        .await
        .map_err(|e| format!("检测任务失败: {e}"))?
}

fn probe_saved(rt: efto_core::exec::ScriptRuntime, path: Option<&str>) -> Value {
    let path = path.map(str::trim).filter(|p| !p.is_empty());
    let Some(p) = path else {
        return json!({
            "runtime": rt.key(), "configured": false, "ok": false,
            "path": "", "version": "", "error": "未配置",
        });
    };
    match efto_core::exec::probe_interpreter(p) {
        Ok(version) => json!({
            "runtime": rt.key(), "configured": true, "ok": true,
            "path": p, "version": version, "error": "",
        }),
        Err(e) => json!({
            "runtime": rt.key(), "configured": true, "ok": false,
            "path": p, "version": "", "error": e.to_string(),
        }),
    }
}

#[tauri::command]
pub fn show_main(app: AppHandle) {
    windows::show_main(&app);
}

#[tauri::command]
pub fn hide_main(app: AppHandle) {
    windows::hide_main(&app);
}

/// 主动取消（Esc 隐藏 / 再按热键）：隐藏并在焦点仍属启动器时把焦点还给唤起前的窗口
/// （受设置 `restore_focus_on_cancel` 控制，默认开）。
#[tauri::command]
pub fn cancel_main(app: AppHandle, data: State<'_, Shared>) {
    if data.settings.lock().restore_focus_on_cancel {
        windows::hide_main_cancelled(&app);
    } else {
        windows::hide_main(&app);
    }
}

#[tauri::command]
pub fn quit(app: AppHandle, data: State<'_, Shared>) {
    data.flush_stores();
    data.runtime.lock().stop_all();
    app.exit(0);
}

// 插件 UI 页面调用的命令在 ui.rs（plugin_* 系列）。

/// 给测试与文档用的固定值校验：确保 LaunchTarget 的序列化形状稳定。
#[cfg(test)]
mod tests {
    use super::*;
    use efto_core::apps::model::LaunchTarget;

    #[test]
    fn settings_patch_partial_deserialize() {
        let p: SettingsPatch = serde_json::from_str(r#"{"hotkey":"Ctrl+Alt+K"}"#).unwrap();
        assert_eq!(p.hotkey.as_deref(), Some("Ctrl+Alt+K"));
        assert!(p.max_results.is_none());
    }

    /// platform_info 是前端展示的单一事实源：tools 必须等于平台 KNOWN_TOOLS，
    /// shells 必须只含当前平台可用的 shell，default_shell 必须在 shells 里。
    #[test]
    fn platform_info_is_consistent_with_this_platform() {
        let v = platform_info();
        let tools: Vec<String> = v["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().to_string())
            .collect();
        assert_eq!(tools, efto_core::config::KNOWN_TOOLS);
        let shells: Vec<String> = v["shells"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().to_string())
            .collect();
        let default_shell = v["default_shell"].as_str().unwrap();
        assert!(shells.iter().any(|s| s == default_shell), "{default_shell} 不在 {shells:?}");
        // 平台名字只能是三种之一
        assert!(["windows", "macos", "linux"].contains(&v["platform"].as_str().unwrap()));
        // 「打开方式」注册只有 Windows 的注册表实现，其它平台不得在前端放出入口
        assert_eq!(
            v["features"]["file_assoc"].as_bool().unwrap(),
            cfg!(windows)
        );
        // 开机启动：Windows 有 HKCU Run，macOS 有 LaunchAgent，其余平台不得放出入口
        assert_eq!(
            v["features"]["autostart"].as_bool().unwrap(),
            cfg!(any(windows, target_os = "macos"))
        );
    }

    #[test]
    fn search_hit_roundtrip_from_rust_side() {
        let hit = SearchHit::new(
            efto_core::ItemKind::App,
            "c:\\a.exe",
            "A",
            1.0,
            efto_core::search::HitPayload::Launch {
                target: LaunchTarget::exe("C:\\a.exe"),
            },
        );
        let json = serde_json::to_string(&hit).unwrap();
        let back: SearchHit = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, "c:\\a.exe");
        assert_eq!(back.title, "A");
    }

    #[test]
    fn ui_plugin_id_requires_prefix() {
        // 只测纯函数逻辑，不依赖真实窗口
        let strip = |label: &str| {
            label
                .strip_prefix("plugin-ui-")
                .map(|s| efto_core::fsutil::sanitize_key(s))
                .ok_or_else(|| "该窗口不是插件 UI 窗口".to_string())
        };
        assert_eq!(strip("plugin-ui-demo").unwrap(), "demo");
        assert_eq!(strip("main").unwrap_err(), "该窗口不是插件 UI 窗口");
        assert!(strip("plugin-ui-").is_err() || strip("plugin-ui-").unwrap().is_empty());
    }

    /// 授权类命令只接受宿主自己的窗口：插件 UI 页面（label 前缀 `plugin-ui-`）
    /// 与共享视图窗口都能 invoke 任意自定义命令，必须被挡在门外。
    #[test]
    fn grant_commands_are_refused_for_plugin_windows() {
        assert!(require_host_label("settings").is_ok());
        assert!(require_host_label("main").is_ok());
        assert!(require_host_label("plugin-ui-ai-chat").is_err());
        assert!(require_host_label("plugin-ui-markdown").is_err());
        assert!(require_host_label(crate::plugin_view::VIEW_LABEL).is_err());
        let e = require_host_label("plugin-ui-demo").unwrap_err();
        assert!(e.contains("不能调用宿主设置命令"), "{e}");
    }

    /// 权限页需要区分「随附身份」与「此刻真的默认开放」：已有旧摘要记录的随附 ai-chat
    /// 必须显示为待确认，提供确认入口，而不是仅显示“默认开放 + 撤销授权”。
    #[test]
    fn grants_view_trusted_upgrade_and_revocation() {
        use efto_core::plugins::grants::{GrantsFile, Permission};
        use efto_core::plugins::PluginRegistry;

        struct NullHost;
        impl efto_jsrt::Host for NullHost {
            fn call(&self, _: &str, _: &str, _: &str, _: &[serde_json::Value]) -> Result<serde_json::Value, String> {
                Ok(serde_json::Value::Null)
            }
            fn send_to_ui(&self, _: &str, _: &str, _: &serde_json::Value) {}
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("ai-chat");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("efto-plugin.json"),
            r#"{"name":"ai-chat","version":"0.0.1","main":"main.js","permissions":["network","file","clipboard"]}"#,
        )
        .unwrap();
        let data: Shared = std::sync::Arc::new(crate::state::AppData::new(std::sync::Arc::new(NullHost)));
        *data.registry.write() = PluginRegistry::discover(&[tmp.path().to_path_buf()]);
        data.set_bundled_ids_for_test(&["ai-chat"]);
        *data.plugin_grants.lock() = GrantsFile::default();
        let digest = data.grant_digest("ai-chat", &root);
        let declared = vec![Permission::Network, Permission::File, Permission::Clipboard];
        let view = || plugin_grants_view(&data).into_iter().find(|v| v.plugin == "ai-chat").unwrap();

        // 从未留下记录：实际默认开放，不需要确认。
        let v = view();
        assert!(v.default_granted && v.default_open && !v.pending_review);
        assert_eq!(v.granted.len(), 3);

        // 可信版本保留旧版全量决定，设置与实际调用一致。
        data.plugin_grants.lock().approve("ai-chat", "old-digest", &declared, 1).unwrap();
        let v = view();
        assert!(v.default_granted && v.default_open && !v.pending_review && !v.revoked);
        assert_eq!(v.granted.len(), 3);
        assert!(data.check_permission("ai-chat",Permission::Network).is_ok());

        // 可信版本的全量授权仍显示默认开放。
        data.plugin_grants.lock().approve("ai-chat", &digest, &declared, 2).unwrap();
        let v = view();
        assert!(v.default_granted && v.default_open && !v.pending_review);
        assert_eq!(v.granted.len(), 3);

        // 撤销后：保留待审原因与重新确认入口。
        data.plugin_grants.lock().revoke("ai-chat");
        let v = view();
        assert!(v.default_granted && !v.default_open && v.pending_review && v.revoked);
        assert!(v.reason.contains("已撤销"), "{}", v.reason);
        assert!(v.granted.is_empty());
    }

    /// 结果偏好按稳定 ID 还原目标：四类可绑定目标（应用 / 插件 / 动作 / 片段）都要认，
    /// 未知 ID 一律明确报错。之前只认应用与 `plugin:<id>:<cmd>`，动作与片段直接失败。
    #[test]
    fn find_hit_for_pref_resolves_all_four_bindable_kinds() {
        struct NullHost;
        impl efto_jsrt::Host for NullHost {
            fn call(
                &self,
                _: &str,
                _: &str,
                _: &str,
                _: &[serde_json::Value],
            ) -> Result<serde_json::Value, String> {
                Ok(serde_json::Value::Null)
            }
            fn send_to_ui(&self, _: &str, _: &str, _: &serde_json::Value) {}
        }
        let data: Shared = std::sync::Arc::new(crate::state::AppData::new(std::sync::Arc::new(NullHost)));

        // 动作：`action:<name>` 来自内置指令表
        let hit = find_hit_for_pref(&data, "x", "action:settings").expect("动作 ID 应能还原");
        assert_eq!(hit.kind, efto_core::ItemKind::Action);
        assert_eq!(hit.id, "action:settings");

        // 片段：`snippet:<id>` 来自片段库（先放一条，测完放回去）
        let before = data.snippets.lock().items().to_vec();
        {
            let mut s = data.snippets.lock();
            let mut next = before.clone();
            next.push(efto_core::snippets::Snippet {
                id: "pref-test".into(),
                keyword: "preftest".into(),
                title: "偏好测试".into(),
                body: "body".into(),
            });
            s.replace_all(next).unwrap();
        }
        let hit = find_hit_for_pref(&data, "x", "snippet:pref-test").expect("片段 ID 应能还原");
        assert_eq!(hit.kind, efto_core::ItemKind::Snippet);
        data.snippets.lock().replace_all(before).ok();

        // 应用：任意索引里真实存在的 ID（本机没有索引条目时跳过这一段）
        let app_id = data.index.read().entries().first().map(|e| e.id.clone());
        if let Some(id) = app_id {
            let hit = find_hit_for_pref(&data, "x", &id).expect("应用 ID 应能还原");
            assert_eq!(hit.id, id);
        }

        // 未知 ID：明确报错而不是静默接受
        let e = find_hit_for_pref(&data, "x", "action:nope").unwrap_err();
        assert!(e.contains("目标不存在"), "{e}");
        let e = find_hit_for_pref(&data, "x", "   ").unwrap_err();
        assert!(e.contains("不能为空"), "{e}");
    }

    fn fixed_shot_time() -> chrono::DateTime<chrono::Local> {
        use chrono::TimeZone;
        chrono::Local
            .with_ymd_and_hms(2026, 12, 16, 14, 5, 9)
            .single()
            .unwrap()
    }

    #[test]
    fn build_shot_path_expands_placeholders() {
        let tmp = tempfile::tempdir().unwrap();
        let now = fixed_shot_time();
        let (p, note) = build_shot_path(tmp.path(), "DCS_{date}_{datetime}", &now, "png");
        assert_eq!(p, tmp.path().join("DCS_20261216_20261216_140509.png"));
        assert!(note.is_none());

        // 未知占位符原样保留，不吞字符
        let (p, _) = build_shot_path(tmp.path(), "X_{date}_{foo}_{time}", &now, "jpg");
        assert_eq!(
            p.file_name().unwrap().to_str().unwrap(),
            "X_20261216_{foo}_140509.jpg"
        );

        // {seq} 从 1 起，跳过已存在
        let (p1, _) = build_shot_path(tmp.path(), "DCS_{date}_{seq}", &now, "png");
        assert_eq!(p1.file_name().unwrap().to_str().unwrap(), "DCS_20261216_1.png");
        std::fs::write(&p1, b"x").unwrap();
        std::fs::write(tmp.path().join("DCS_20261216_2.png"), b"x").unwrap();
        let (p3, _) = build_shot_path(tmp.path(), "DCS_{date}_{seq}", &now, "png");
        assert_eq!(p3.file_name().unwrap().to_str().unwrap(), "DCS_20261216_3.png");

        // 不含 {seq} 时重名追加 _2
        let (a, _) = build_shot_path(tmp.path(), "Same_{date}", &now, "png");
        std::fs::write(&a, b"x").unwrap();
        let (b, _) = build_shot_path(tmp.path(), "Same_{date}", &now, "png");
        assert_eq!(b.file_name().unwrap().to_str().unwrap(), "Same_20261216_2.png");
    }

    #[test]
    fn build_shot_path_sanitizes_illegal_chars() {
        let tmp = tempfile::tempdir().unwrap();
        let now = fixed_shot_time();
        let (p, _) = build_shot_path(tmp.path(), "A:B*C?D\"E<F>G|H/I\\J", &now, "png");
        assert_eq!(
            p.file_name().unwrap().to_str().unwrap(),
            "A_B_C_D_E_F_G_H_I_J.png"
        );
        // 首尾空白与结尾点被去掉
        let (p, _) = build_shot_path(tmp.path(), "  Name.  ", &now, "png");
        assert_eq!(p.file_name().unwrap().to_str().unwrap(), "Name.png");
    }

    #[test]
    fn next_available_path_skips_existing() {
        let tmp = tempfile::tempdir().unwrap();
        let first = tmp.path().join("Shot.png");
        assert_eq!(next_available_path(&first), first);
        std::fs::write(&first, b"x").unwrap();
        let second = next_available_path(&first);
        assert_eq!(second, tmp.path().join("Shot_2.png"));
        std::fs::write(&second, b"x").unwrap();
        assert_eq!(next_available_path(&first), tmp.path().join("Shot_3.png"));
    }

    #[test]
    fn pin_window_size_clamps_and_aligns() {
        assert_eq!(pin_window_size(800, 600, 0.3), (240, 180));
        assert_eq!(pin_window_size(800, 600, 1.0), (800, 600));
        assert_eq!(pin_window_size(800, 600, 4.0), (3200, 2400));
        // 越界值夹紧
        assert_eq!(pin_window_size(800, 600, 10.0), (3200, 2400));
        assert_eq!(pin_window_size(800, 600, 0.01), (240, 180));
        // 0.1 对齐（1.26 -> 1.3）
        assert_eq!(pin_window_size(800, 600, 1.26), (1040, 780));
        // 极小图不低于 16×16
        assert_eq!(pin_window_size(10, 10, 0.3), (16, 16));
        // 非法缩放被拒绝
        assert_eq!(validate_pin_scale(f64::NAN).unwrap_err(), "缩放值非法");
        assert_eq!(validate_pin_scale(0.0).unwrap_err(), "缩放值非法");
        assert_eq!(validate_pin_scale(-1.0).unwrap_err(), "缩放值非法");
        assert!(validate_pin_scale(1.5).is_ok());
    }

    #[test]
    fn resolve_shots_dir_falls_back_in_order() {
        let tmp = tempfile::tempdir().unwrap();
        // 第一个候选的父路径是普通文件，create_dir_all 必然失败
        let blocker = tmp.path().join("blocker");
        std::fs::write(&blocker, b"x").unwrap();
        let bad = blocker.join("shots");
        let good = tmp.path().join("good");
        let good2 = tmp.path().join("good2");

        let got = resolve_shots_dir(&[bad.clone(), good.clone(), good2.clone()]).unwrap();
        assert_eq!(got, good);
        assert!(good.is_dir());
        assert!(!good2.exists());

        // 全部失败时按顺序带回路径与原因
        let errs = resolve_shots_dir(&[bad.clone(), bad.clone()]).unwrap_err();
        assert_eq!(errs.len(), 2);
        assert_eq!(errs[0].0, bad);
        assert!(!errs[0].1.is_empty());
    }

    /// 选中即处理（spec 2026-12-27-selection-json）：
    /// - 格式化两空格缩进、压缩只去字符串外空白，均保真（大整数 / 重复键 / 键序 / 转义）；
    /// - 残缺 JSON 与标量（普通文本）拒绝并说明原因，不静默改写；未知动作拒绝。
    #[test]
    fn json_actions_format_and_compact_faithfully() {
        let src = r#"{"n":9007199254740993,"a":1,"n":9007199254740994,"s":"a \"q\" \/ b"}"#;
        let pretty = json_action_output("json.pretty", src).unwrap();
        assert!(pretty.starts_with("{\n  \"n\": 9007199254740993,"), "{pretty}");
        assert_eq!(pretty.matches("\"n\"").count(), 2, "重复键不得丢失: {pretty}");
        assert!(pretty.contains(r#""s": "a \"q\" \/ b""#), "{pretty}");
        let compact = json_action_output("json.compact", &pretty).unwrap();
        assert_eq!(compact, src, "压缩应回到无多余空白的原文");
        // 数组同样可处理
        assert_eq!(
            json_action_output("json.pretty", "[1,2]").unwrap(),
            "[\n  1,\n  2\n]"
        );
        // 反例：残缺 JSON / 网址 / 标量 / 空串全部拒绝，且原因可读
        for bad in ["{\"a\":1", "https://example.com", "123", "\"hi\"", "   "] {
            let err = json_action_output("json.pretty", bad).unwrap_err();
            assert!(!err.is_empty(), "{bad} 应给出原因");
        }
        assert!(json_action_output("json.pretty", "{\"a\":1").unwrap_err().contains("JSON"));
        assert!(json_action_output("json.unknown", "{\"a\":1}").unwrap_err().contains("未知 JSON 动作"));
    }

    /// 选区的推荐动作（actions_data 的数据源）：JSON 会话给出格式化 / 压缩两项，
    /// 普通文本 / 网址 / 残缺 JSON 不给；没有任何活动会话（过期 / 取消后）也不给。
    #[test]
    fn json_actions_are_recommended_only_for_live_json_selection() {
        struct NullHost;
        impl efto_jsrt::Host for NullHost {
            fn call(
                &self,
                _: &str,
                _: &str,
                _: &str,
                _: &[serde_json::Value],
            ) -> Result<serde_json::Value, String> {
                Ok(serde_json::Value::Null)
            }
            fn send_to_ui(&self, _: &str, _: &str, _: &serde_json::Value) {}
        }
        let data = Arc::new(crate::state::AppData::new(Arc::new(NullHost)));
        // 没有会话：action_ids 兜底不含 JSON 动作
        let fallback = crate::universal::action_ids("{\"a\":1}", false, false);
        assert!(!fallback.contains(&"json.pretty"));
        // JSON 会话
        {
            let mut refs = data.context_refs.lock();
            let s = refs
                .open_text("{\"a\":1}", efto_core::context::ContextSource::Selection, false, false)
                .unwrap();
            assert!(s.actions.contains(&"json.pretty") && s.actions.contains(&"json.compact"));
            assert!(refs.authorize(Some(s.ref_.id), "json.pretty").is_ok());
        }
        // 过期（取消）后：旧会话不再可用，JSON 动作被拒
        {
            let mut refs = data.context_refs.lock();
            let old = refs.cancel().unwrap();
            assert!(refs.authorize(Some(old), "json.pretty").is_err());
            assert!(refs.authorize(None, "json.pretty").is_err());
        }
        // 普通文本 / 网址 / 残缺 JSON：不给 JSON 动作
        for text in ["hello", "https://example.com", "{\"a\":1", "[1,"] {
            let mut refs = data.context_refs.lock();
            let s = refs
                .open_text(text, efto_core::context::ContextSource::Selection, false, false)
                .unwrap();
            assert!(!s.actions.contains(&"json.pretty"), "{text}: {:?}", s.actions);
            assert!(!s.actions.contains(&"json.compact"), "{text}: {:?}", s.actions);
        }
    }
}
