//! efto 主程序装配。
//!
//! 线程模型（第一阶段）：
//! - 主线程：Tauri/WebView2 消息循环，所有窗口创建与显示
//! - 命令线程池：tauri 的 sync command（搜索、启动应用）
//! - 插件线程：每个运行中的插件一个（内含 V8 isolate）
//! - `efto-pump`：消费插件事件
//! - `efto-refresher`：按间隔重建索引
//! - 能力线程池（jsrt::pool）：HTTP/AI 等异步能力
//!
//! 锁顺序约定：允许 `settings → registry → index`，禁止反向；
//! 任何宿主能力都不得同步等待插件线程，插件线程也不得等待主线程（UI 类能力一律异步投递）。

mod plugin_tree;
mod plugin_trust;
pub mod cli;
mod actions;
mod ai;
mod clipwatch;
mod commands;
mod detect;
mod fileapi;
pub mod hosts;
mod hotkey;
mod guide;
mod agent;
mod host;
mod http;
mod i18n;
mod icons;
mod mainplacement;
mod notes;
mod perf;
mod pipeline;
mod plugin_view;
mod portable;
mod protocol;
mod pump;
mod permissions;
mod preview;
mod screenshot;
mod scroll;
mod source;
pub mod update_apply;
pub mod official_update;
mod state;
mod system;
mod sysstat;
mod tile;
mod tray;
mod ui;
mod universal;
mod windows;
mod workflow;
mod winclip;
mod winproc;
mod winsource;

use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tauri_plugin_global_shortcut::Builder as ShortcutBuilder;

use crate::host::TauriHost;
use crate::state::{AppData, Shared};

/// 让前端与插件页面在控制台看到可读日志（RUST_LOG 可覆盖级别）。
///
/// stderr 不能省（CLI 的 `--json` 走 stdout，日志混进去会让调用方解析失败），
/// 但 GUI 方式启动时 stderr 无人接收——没有文件日志就等于没有日志
/// （file-share 排障时踩过：用户报"日志里没信号"，实际是日志根本没被收集）。
/// 因此同时追加到 `~/.efto/efto.log`，两个 sink 各写一份。
fn init_tracing() {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_env("RUST_LOG")
        .unwrap_or_else(|_| EnvFilter::new("info,hyper=warn,ureq=warn,wry=warn"));
    let stderr_layer = tracing_subscriber::fmt::layer()
        .with_target(false)
        .with_writer(std::io::stderr);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(efto_core::fsutil::data_root().join("efto.log"))
        .ok()
        .map(std::sync::Arc::new);
    let registry = tracing_subscriber::registry().with(stderr_layer);
    match file {
        Some(f) => {
            registry
                .with(tracing_subscriber::fmt::layer().with_target(false).with_writer(f))
                .with(filter)
                .init();
        }
        // 文件打不开（权限/磁盘满）不能挡启动：退回只写 stderr
        None => registry.with(filter).init(),
    }
}

/// macOS：不进 Dock / 菜单栏（等价 Windows 的 skipTaskbar）。
///
/// 打包后 Info.plist 的 `LSUIElement` 已经生效；这里是裸 `cargo run` 开发态的兜底——
/// 没有 bundle 就没有 Info.plist，Dock 图标会冒出来。启动时在主线程切一次即可。
#[cfg(target_os = "macos")]
fn adopt_accessory_mode() {
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return;
    };
    NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Accessory);
}

#[cfg(not(target_os = "macos"))]
fn adopt_accessory_mode() {}

/// 系统「打开方式」传给 efto 的参数名：`efto.exe --open-file "<路径>"`。
pub const OPEN_FILE_ARG: &str = "--open-file";

/// 从命令行里取 `--open-file <路径> [--plugin <插件id>]`。
///
/// `--plugin` 由注册表里的关联命令带上：同一个扩展名可能被多个插件声明，
/// 用户在「打开方式」里选的是哪一个要原样告诉宿主。
pub fn parse_open_file(argv: &[String]) -> Option<(String, Option<String>)> {
    let mut path = None;
    let mut plugin = None;
    let mut it = argv.iter().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            OPEN_FILE_ARG => path = it.next().cloned(),
            "--plugin" => plugin = it.next().cloned(),
            _ => {}
        }
    }
    path.map(|p| (p, plugin))
}

fn open_file_from_args(app: &AppHandle, path: &str, plugin: Option<&str>) {
    let data = app.state::<Shared>().inner().clone();
    let app = app.clone();
    let path = path.to_string();
    let plugin = plugin.map(|p| p.to_string());
    std::thread::spawn(move || {
        if let Err(e) = commands::open_file_with_plugin(&app, &data, &path, plugin.as_deref()) {
            tracing::warn!("打开文件失败: {e}");
        }
    });
}

pub fn run() {
    run_app(None);
}

/// 首次启动就带着文件参数（资源管理器里双击/右键"打开方式"）。
pub fn run_with_file(path: String, plugin: Option<String>) {
    run_app(Some((path, plugin)));
}

fn run_app(initial_file: Option<(String, Option<String>)>) {
    crate::perf::mark_process_start();
    init_tracing();
    adopt_accessory_mode();
    tracing::info!("efto {} 启动", env!("CARGO_PKG_VERSION"));

    tauri::Builder::default()
        // 单实例：二次启动只唤起已有窗口；带 `--open-file` 时直接把文件交给插件
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            match parse_open_file(&argv) {
                Some((path, plugin)) => open_file_from_args(app, &path, plugin.as_deref()),
                None => windows::show_main(app),
            }
        }))
        // 空 Builder，运行期按设置注册热键（便于改绑定）
        .plugin(ShortcutBuilder::new().build())
        .plugin(tauri_plugin_notification::init())
        .register_asynchronous_uri_scheme_protocol(protocol::EFTO_SCHEME, move |ctx, req, responder| {
            let data = ctx.app_handle().state::<Shared>().inner().clone();
            protocol::handle(data, req, responder);
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            // 运行时未配置时先从系统 PATH 补一次并落盘，随后 AppData::new 读到的就是补好的设置。
            // 放在 setup 而不是 AppData::new 里：单测构造 AppData 不应写用户的 settings.json。
            let mut settings = efto_core::config::Settings::load();
            if state::autofill_runtimes(&mut settings) {
                if let Err(e) = settings.save() {
                    tracing::warn!("自动检测运行时后保存设置失败: {e}");
                }
            }
            let host = Arc::new(TauriHost::new(handle.clone()));
            let root = crate::official_update::root();
            let app_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf()));
            let app_managed = efto_core::fsutil::data_root().join("plugins").is_dir() || root.exists() || efto_core::config::Settings::bundled_plugin_dir().is_some();
            if app_managed && crate::update_apply::recover_on_startup(&root, true, &app_dir.clone().unwrap_or_default().join("efto.exe"), efto_core::config::Settings::bundled_plugin_dir().as_deref()) {
                handle.exit(0);
                return Ok(());
            }
            let boot_started = crate::perf::process_start();
            // 把已经补好运行时路径的设置直接交给 AppData，避免再读一遍 settings.json
            let data: Shared = Arc::new(AppData::with_settings(host, settings));
            // 进程入口 → 缓存/索引可搜索（仅探针开启时落样本）
            {
                let boot_ms = boot_started.elapsed().as_secs_f64() * 1000.0;
                let probe = data.perf.lock();
                let session = probe.new_session();
                probe.record(&session, "cache_to_searchable", boot_ms, true);
            }
            app.manage(data.clone());
            // Local-only startup reconciliation. Confirmation is written only after windows/runtime/pump exist.
            let sync = crate::official_update::Service::new(env!("CARGO_PKG_VERSION"));
            let visible = {
                let enabled = data.settings.lock().disabled_plugins.clone();
                let reg = data.registry.read();
                reg.plugins().iter().filter(|p| p.enabled || enabled.iter().any(|id| id.eq_ignore_ascii_case(&p.id()))).map(|p| (p.id(), p.manifest.version.clone(), p.root.clone(), p.manifest.permissions.iter().map(|p| p.as_str().to_string()).collect())).collect::<Vec<_>>()
            };
            if let Err(e) = crate::official_update::refresh_receipts(&sync, &visible) {
                tracing::warn!("官方插件来源核对失败: {e}");
            }
            if !data.registry.read().plugins().iter().any(|p| p.enabled && efto_core::fsutil::data_root().join("plugins").starts_with(&p.root)) {
                // No managed plugins: record an empty available official set, not an inherited trust claim.
            }

            // 开机启动已开启时把 Run 值校准到当前 exe：换目录/重建 debug 版之后
            // 开机还是指向旧路径，这里修掉。未开启时不做任何事（不替用户打开）。
            if let Ok(exe) = std::env::current_exe() {
                match efto_core::autostart::sync(&exe) {
                    Ok(true) => tracing::info!("开机启动已校准为当前路径: {}", exe.display()),
                    Ok(false) => {}
                    Err(e) => tracing::warn!("开机启动校准失败: {e}"),
                }
            }

            // 必须在 manage 之后建窗口：tauri 的内建 setup 会在用户 setup **之前**
            // 创建 tauri.conf.json 里的窗口（tauri/src/app.rs 的 `fn setup`），
            // 而 `AppData::new` 要载入/重建索引（几百毫秒）。页面脚本一加载就发
            // `search`，此时 `Shared` 还没 manage，命令返回 "state not managed" ——
            // 表现就是刚启动立刻按 Alt+Space，搜索框带着「搜索失败」的 toast 弹出来。
            create_config_windows(app)?;
            // 恢复上次退出时留在屏幕上的便签（不抢焦点）
            for note in data.notes.lock().list().to_vec() {
                if let Err(e) = windows::open_note(&handle, &note, false) {
                    tracing::warn!("恢复便签失败: {e}");
                }
            }
            // 配置里的窗口默认跟随系统；用户在设置里固定过明暗时在这里纠回来
            windows::apply_theme(&handle, data.settings.lock().theme);
            // 原生标题栏按当前语言设置一次（内容区由前端 i18n 自己替换）
            windows::apply_language(&handle, i18n::resolve(&data.settings.lock()));

            hotkey::rebind(&handle).map_err(|e| {
                tracing::error!("热键绑定失败: {e}");
                e
            })?;
            tray::build(app)?;
            pump::start(&handle);
            let confirmed = crate::official_update::acknowledge_started(&root, env!("CARGO_PKG_VERSION"));
            if confirmed {
                if let Err(e) = data.reload_grants_from_disk() {
                    tracing::error!("更新已确认，但权限表重载失败；保留旧的内存授权直到重启: {e}");
                }
            }
            clipwatch::start(handle.clone());
            spawn_refresher(handle.clone(), data.clone());
            spawn_index_watch(data.clone());
            spawn_pipeline_gc(data.clone());
            // Optional one-shot startup notice. Check after the UI is usable, never on the render path.
            let schedule = crate::official_update::read_state(&crate::official_update::root()).map(|s| s.check_enabled).unwrap_or(false);
            if schedule && cfg!(all(windows, target_arch = "x86_64")) {
                const NOTICE_DELAY_SECS: u64 = if cfg!(test) { 0 } else { 20 };
                let notice_app = handle.clone();
                let _ = std::thread::Builder::new().name("official-update-notice".into()).spawn(move || {
                    std::thread::sleep(Duration::from_secs(NOTICE_DELAY_SECS));
                    let service = crate::official_update::Service::new(env!("CARGO_PKG_VERSION"));
                    let checked = crate::official_update::check(&service, env!("CARGO_PKG_VERSION"), true);
                    if let Ok(snapshot) = checked {
                        let Some(v) = snapshot["available"]["version"].as_str() else { return; };
                        use tauri_plugin_notification::NotificationExt;
                        let _ = notice_app.notification().builder().title("efto").body("发现应用或官方插件更新，请在设置 → 关于中查看").show();
                        if notice_app.get_webview_window("settings").is_some() {
                            let _ = notice_app.emit_to(tauri::EventTarget::webview_window("settings"), "official-update:changed", serde_json::json!({"available": v, "checked": true}));
                        }
                    }
                });
            }
            // Windows 上预热预览窗口很便宜（WebView2 初始化快）；macOS 上建一个
            // WKWebView 要占用主线程 1~3 秒，正好会和"唤起启动器后立刻点截图"撞上
            // ——hide_main 的投递排队、启动器被拍进底图、甚至截图界面起不来。
            // 所以 mac 上不预热，Shift 首次预览慢一点可以接受。
            #[cfg(not(target_os = "macos"))]
            {
                let h = handle.clone();
                let _ = std::thread::Builder::new()
                    .name("preview-warmup".into())
                    .spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(2000));
                        windows::warm_up_preview(&h);
                    });
            }

            // 首次启动不抢焦点，但告知用户热键在哪
            if let Some(w) = handle.get_webview_window(windows::MAIN_LABEL) {
                let _ = w.hide();
            }
            // 带文件启动（双击/右键「打开方式」）：窗口与插件都就绪后再拉起插件
            if let Some((path, plugin)) = initial_file {
                open_file_from_args(&handle, &path, plugin.as_deref());
            }
            tracing::info!(
                "就绪：应用 {} 个，插件 {} 个，热键 {}，通用动作 {}，划词翻译 {}",
                data.index.read().len(),
                data.registry.read().len(),
                hotkey::current().unwrap_or_default(),
                hotkey::current_ua().unwrap_or_else(|| "未启用".into()),
                hotkey::current_st().unwrap_or_else(|| "未启用".into())
            );
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            agent::agent_review,
            commands::search,
            commands::platform_info,
            commands::perf_report,
            commands::permission_status,
            commands::request_permission,
            commands::open_permission_settings,
            commands::search_files,
            commands::clear_recent,
            commands::clear_query_learning,
            commands::query_learning_status,
            commands::invoke_hit,
            commands::cancel_command,
            commands::preview_show,
            commands::preview_toggle,
            commands::preview_ready,
            commands::preview_hide,
            commands::preview_release,
            commands::preview_open,
            commands::refresh_index,
            commands::index_status,
            commands::list_plugins,
            commands::set_plugin_cmd_alias,
            commands::set_plugin_enabled,
            commands::register_file_assoc,
            commands::unregister_file_assoc,
            commands::open_settings,
            commands::open_update_center,
            commands::official_update_state,
            commands::official_update_check,
            commands::official_update_download,
            commands::official_update_discard,
            commands::official_update_apply,
            commands::official_update_rollback,
            commands::import_plugin,
            commands::pick_plugin_source,
            commands::pick_index_dir,
            commands::pick_shot_dir,
            commands::open_plugin_dir,
            commands::open_data_dir,
            commands::screenshot_begin,
            commands::screenshot_offset,
            commands::shot_detect,
            commands::screenshot_finish,
            commands::screenshot_cancel,
            commands::screenshot_long_start,
            commands::screenshot_long_status,
            commands::screenshot_long_pause,
            commands::screenshot_long_manual,
            commands::color_picker_finish,
            commands::color_picker_cancel,
            commands::note_load,
            commands::note_save,
            commands::note_close,
            commands::note_drag,
            commands::note_toggle,
            commands::pin_load,
            commands::pin_drag,
            commands::pin_close,
            commands::pin_copy,
            commands::pin_zoom,
            commands::clipboard_list,
            commands::clipboard_copy,
            commands::clipboard_paste,
            commands::clipboard_pin,
            commands::clipboard_thumb,
            commands::clipboard_remove,
            commands::clipboard_clear,
            commands::hide_clipboard,
            commands::snippets_list,
            commands::snippets_save,
            commands::file_action,
            commands::file_transfer,
            commands::file_buffer_list,
            commands::file_buffer_remove,
            commands::file_buffer_clear,
            commands::file_buffer_action,
            commands::show_file_buffer,
            commands::plugin_view_data,
            commands::plugin_view_ready,
            commands::plugin_view_submit,
            commands::plugin_view_cancel,
            commands::list_plugin_grants,
            commands::approve_plugin_grants,
            commands::revoke_plugin_grants,
            commands::result_actions,
            commands::result_action_check,
            commands::result_action_run,
            commands::pipeline_state,
            commands::pipeline_next,
            commands::pipeline_bind,
            commands::pipeline_cancel,
            commands::result_prefs_state,
            commands::result_pref_add_alias,
            commands::result_pref_add_pin,
            commands::result_pref_hide,
            commands::result_pref_unhide,
            commands::result_pref_remove_alias,
            commands::result_pref_remove_pin,
            commands::workflow_state,
            commands::workflow_save,
            commands::workflow_replace,
            commands::workflow_remove,
            commands::workflow_run,
            commands::workflow_cancel,
            commands::plugin_sources,
            commands::plugin_sources_save,
            commands::plugin_sources_check,
            commands::plugin_sources_apply,
            commands::portable_export,
            commands::portable_pick_file,
            commands::portable_preview,
            commands::portable_apply,
            commands::pick_context_files,
            commands::hide_files,
            commands::actions_data,
            commands::actions_run,
            commands::hide_actions,
            commands::icon_for,
            commands::everything_status,
            commands::file_search_status,
            commands::add_file_search_dir,
            commands::remove_file_search_dir,
            commands::install_es,
            commands::install_es_from_bytes,
            commands::copy_to_clipboard,
            commands::open_url,
            commands::get_settings,
            commands::set_settings,
            commands::autostart_status,
            commands::set_autostart,
            commands::theme_mode,
            commands::appearance_settings,
            commands::ui_language,
            commands::runtime_status,
            commands::runtime_check,
            commands::command_check,
            commands::help_document,
            commands::hide_help,
            commands::shortcut_guide_data,
            commands::shortcut_guide_lookup,
            commands::hide_shortcuts,
            commands::sysstat_snapshot,
            commands::hide_sysstat,
            commands::model_check,
            commands::show_main,
            commands::hide_main,
            commands::cancel_main,
            commands::quit,
            ui::plugin_db_get,
            ui::plugin_db_set,
            ui::plugin_db_remove,
            ui::plugin_db_all,
            ui::plugin_db_keys,
            ui::plugin_db_size,
            ui::plugin_copy_text,
            ui::plugin_paste_text,
            ui::plugin_notify,
            ui::plugin_shell_open,
            ui::plugin_shell_show_in_folder,
            ui::plugin_open_external,
            ui::plugin_pick_files,
            fileapi::plugin_file_read,
            fileapi::plugin_file_write,
            fileapi::plugin_file_save_as,
            ui::plugin_to_main,
            ui::plugin_broadcast,
            ui::plugin_ui_log,
            ui::plugin_ui_ready,
            ui::plugin_set_subtitle,
            ui::plugin_redirect,
            ui::plugin_hide_self,
            ui::plugin_show_main,
            ui::plugin_quit
        ])
        .on_menu_event(|app, event| tray::handle(app, &event))
        .on_window_event(|window, event| {
            if window.label() == "plugin-ui-ai-chat" && matches!(event, WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed) {
                agent::stop(None);
            }
            if window.label() == windows::SETTINGS_LABEL {
                // 设置窗口常驻：关闭只隐藏，下次从设置入口复用
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
                return;
            }
            if window.label() == windows::CLIPBOARD_LABEL {
                // 剪贴板窗口同样常驻隐藏
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
                return;
            }
            if window.label() == windows::HELP_LABEL {
                // 帮助窗口常驻：关闭只隐藏，避免每次重开都要重新加载 WebView2
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
                return;
            }
            if window.label() == windows::SHORTCUTS_LABEL {
                // 快捷键指南同样常驻，关闭只隐藏
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
                return;
            }
            if window.label() == windows::ACTIONS_LABEL
                || window.label() == windows::FILES_LABEL
                || window.label() == windows::SYSSTAT_LABEL
            {
                // 通用动作、文件缓冲与系统状态常驻，关闭只隐藏
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
                return;
            }
            if window.label() == crate::plugin_view::VIEW_LABEL {
                // 共享视图窗口：请求被新请求/取消结算后就没用了；关窗等同取消（结算为 null）。
                // 必须走 `cancel_current`：不结算的话插件的 Promise 会永远挂着。
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let handle = window.app_handle().clone();
                    crate::plugin_view::cancel_current(&handle, None);
                }
                return;
            }
            if let Some(id) = window.label().strip_prefix(windows::PIN_PREFIX) {
                // 钉图是临时窗口：关掉就把落盘的 png 删掉
                if let WindowEvent::Destroyed = event {
                    let path = efto_core::fsutil::data_root()
                        .join("pins")
                        .join(format!("{id}.png"));
                    let _ = std::fs::remove_file(path);
                }
                return;
            }
            if let Some(id) = window.label().strip_prefix(windows::NOTE_PREFIX) {
                // 便签窗口关掉即删除该条；宿主退出时保留，下次启动恢复
                if let WindowEvent::Destroyed = event {
                    if !windows::app_quitting() {
                        let data = window.app_handle().state::<Shared>();
                        let mut store = data.notes.lock();
                        if store.remove(id) {
                            store.save();
                        }
                    }
                }
                return;
            }
            if let WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                // 插件 UI 的「拖入文件」授权：只有真正拖进该插件窗口的路径才放行
                if let Some(plugin) =
                    crate::ui::plugin_id_by_label(window.app_handle(), window.label())
                {
                    let data = window.app_handle().state::<Shared>();
                    data.file_grants.grant(&plugin, paths.iter().cloned());
                }
            }
            if window.label() != windows::MAIN_LABEL {
                return;
            }
            match event {
                WindowEvent::Focused(false) => {
                    // Shift 预览会短暂抢走焦点，此时不能按"失焦即隐藏"处理
                    if windows::preview_active() {
                        return;
                    }
                    let data = window.app_handle().state::<Shared>();
                    if data.settings.lock().hide_on_blur {
                        windows::hide_main(window.app_handle());
                    }
                }
                WindowEvent::CloseRequested { api, .. } => {
                    // 搜索框没有"关闭"，只有隐藏
                    api.prevent_close();
                    windows::hide_main(window.app_handle());
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .unwrap_or_else(|e| panic!("构建 efto 失败: {e}"))
        .run(|app, event| match event {
            tauri::RunEvent::ExitRequested { .. } => {
                agent::stop(None);
                windows::mark_quitting();
                let data = app.state::<Shared>();
                data.flush_stores();
                data.runtime.lock().stop_all();
                hotkey::unbind(app);
            }
            _ => {}
        });
}

/// 创建 `tauri.conf.json` 里声明的窗口。
///
/// 配置里三个窗口都写了 `"create": false`，交给这里在 `app.manage(Shared)` 之后创建，
/// 保证页面脚本开始执行时宿主状态一定已经就绪（原因见 setup 里的注释）。
fn create_config_windows(app: &tauri::App) -> tauri::Result<()> {
    for cfg in app.config().app.windows.iter() {
        tauri::WebviewWindowBuilder::from_config(app.handle(), cfg)?.build()?;
    }
    Ok(())
}

/// 按设置间隔重建索引；间隔为 0 时只依赖手动触发。
fn spawn_refresher(_app: tauri::AppHandle, data: Shared) {
    let _ = std::thread::Builder::new()
        .name("efto-refresher".into())
        .spawn(move || {
            let mut consecutive_failures = 0u32;
            loop {
                let interval = data.settings.lock().refresh_interval_secs;
                if interval == 0 {
                    std::thread::sleep(Duration::from_secs(30));
                    continue;
                }
                std::thread::sleep(Duration::from_secs(interval));
                let before = data.index.read().len();
                let report = data.rebuild();
                if report.merged == 0 && before > 0 {
                    consecutive_failures += 1;
                    tracing::warn!(
                        "索引重建得到 0 条（上次 {before} 条），连续失败 {consecutive_failures} 次"
                    );
                    if consecutive_failures >= 3 {
                        tracing::error!("连续 3 次重建为空，停止自动重建，请手动触发");
                        return;
                    }
                } else {
                    consecutive_failures = 0;
                }
            }
        });
}

/// 索引增量监听：轮询开始菜单/桌面/自定义目录与注册表来源的指纹，
/// 500ms 合并突发事件，只重扫变了的目录，按代次原子替换快照。
///
/// 轮询间隔 1 秒（远小于验收的 5 秒可查）；`refresh_interval_secs == 0` 时连同监听一起关掉，
/// 只保留手动刷新（spec 开放问题的默认方案）。任何监听/扫描失败都回退到原有的定时策略，
/// 并把原因写进 `AppData.index_watch` 供界面提示 —— 不静默失效。
/// 跨插件传递的过期清理：1 秒一轮，过期引用与挂起的领取都拿到明确错误。
///
/// 引用有效期 60 秒（`pipeline::REF_TTL_SECS`）；这里只管清理，不做其它事 —— 开销极小。
fn spawn_pipeline_gc(data: Shared) {
    let _ = std::thread::Builder::new()
        .name("efto-pipeline-gc".into())
        .spawn(move || loop {
            std::thread::sleep(Duration::from_millis(1000));
            crate::pipeline::expire_due(&data);
        });
}

fn spawn_index_watch(data: Shared) {
    let _ = std::thread::Builder::new()
        .name("efto-index-watch".into())
        .spawn(move || {
            use efto_core::apps::watch::{self, IncrementalIndex, COALESCE_MS};
            let mut inc = IncrementalIndex::new();
            let mut registry_fp: Option<String> = None;
            loop {
                let settings = data.settings.lock().clone();
                if settings.refresh_interval_secs == 0 {
                    // 监听与定时一起关闭，只留手动重建
                    let mut w = data.index_watch.lock();
                    if w.watching {
                        w.watching = false;
                        w.last_error = Some("自动刷新间隔为 0：索引监听已关闭".into());
                    }
                    drop(w);
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                }
                let ignore = efto_core::apps::startmenu::IgnoreMatcher::new(&settings.ignore_globs);
                // 需要监听的目录：开始菜单 + 桌面 + 自定义目录（各自深度与全量扫描一致）
                let mut dirs: Vec<(std::path::PathBuf, usize)> = Vec::new();
                for d in efto_core::apps::startmenu::start_menu_dirs() {
                    dirs.push((d, usize::MAX));
                }
                for d in efto_core::apps::startmenu::desktop_dirs() {
                    dirs.push((d, 4));
                }
                if settings.enable_dir_scan {
                    for d in &settings.extra_dirs {
                        dirs.push((std::path::PathBuf::from(d), efto_core::apps::scanner::MAX_DEPTH));
                    }
                }
                let scan_ignore = ignore;
                let outcome = inc.poll(&dirs, |dir, depth| {
                    watch::scan_dir(dir, &scan_ignore, depth)
                });
                // 注册表来源：按 Uninstall 键名集合的指纹决定是否重扫
                let mut registry_changed = false;
                if settings.enable_registry {
                    match watch::registry_fingerprint() {
                        Ok(fp) => {
                            if registry_fp.as_deref() != Some(fp.as_str()) {
                                registry_fp = Some(fp);
                                registry_changed = true;
                            }
                        }
                        Err(e) => {
                            tracing::debug!("注册表指纹读取失败: {e}");
                        }
                    }
                }
                if !outcome.errors.is_empty() {
                    // 目录读不到（含权限/占用）：保留旧快照，记录原因，继续按定时重试
                    let mut w = data.index_watch.lock();
                    w.last_error = Some(format!(
                        "{} 个目录读取失败，已保留旧快照：{}",
                        outcome.errors.len(),
                        outcome
                            .errors
                            .iter()
                            .map(|(d, e)| format!("{}（{e}）", d.display()))
                            .collect::<Vec<_>>()
                            .join("；")
                    ));
                    w.watching = false;
                } else {
                    let mut w = data.index_watch.lock();
                    w.watching = true;
                    w.last_error = None;
                }
                if outcome.changed || registry_changed {
                    // 500ms 合并窗口：突发事件（解压安装器一次写几十个快捷方式）只重建一次
                    std::thread::sleep(Duration::from_millis(COALESCE_MS));
                    // 在合并窗口里继续吸收新变化：再 poll 一次拿到最终状态
                    let mut inc2 = std::mem::take(&mut inc);
                    let outcome2 = inc2.poll(&dirs, |dir, depth| {
                        watch::scan_dir(dir, &scan_ignore, depth)
                    });
                    inc = inc2;
                    if !outcome2.errors.is_empty() {
                        continue;
                    }
                    let generation = {
                        let mut board = data.index_generation.lock();
                        board.begin()
                    };
                    let registry_rescan = if registry_changed {
                        Some(watch::rescan_registry())
                    } else {
                        None
                    };
                    let raw = {
                        let cur = data.index.read();
                        watch::merge_with_untouched_sources(
                            inc.raw_entries(),
                            cur.entries(),
                            registry_rescan,
                        )
                    };
                    let usage = data.usage.lock().clone();
                    let mut index = efto_core::apps::indexer::AppIndex::from_entries(raw);
                    for e in index.entries_mut() {
                        if let Some(rec) = usage.get(&e.id) {
                            e.use_count = rec.count;
                            e.last_used_ts = rec.last_ts;
                        }
                    }
                    let mut report = data.report.lock().clone();
                    report.merged = index.len();
                    report.dropped_duplicates = index.dropped_duplicates();
                    report.built_at = efto_core::apps::indexer::unix_now();
                    let _ = data.commit_index_snapshot(generation, index, report);
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
}

/// 给集成测试用的纯逻辑入口：不启动 GUI 也能验证协议与路径规则。
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_name_is_valid_for_urls() {
        assert_eq!(protocol::EFTO_SCHEME, "efto");
        let u = url::Url::parse(&format!(
            "{}://localhost/demo/index.html",
            protocol::EFTO_SCHEME
        ))
        .unwrap();
        assert_eq!(u.host_str(), Some("localhost"));
        assert_eq!(u.path(), "/demo/index.html");
    }

    #[test]
    fn main_label_is_stable() {
        assert_eq!(windows::MAIN_LABEL, "main");
        assert_eq!(windows::ui_label("demo"), "plugin-ui-demo");
    }

    /// 回归守卫：配置里的窗口必须留给 [`create_config_windows`] 在 `app.manage(Shared)` 之后建，
    /// 所以 tauri.conf.json 里每个窗口都得写 `"create": false`。
    /// 漏写会让页面脚本赶在状态就绪前发 `search`，开屏报 "state not managed"。
    #[test]
    fn config_windows_are_deferred_until_state_ready() {
        let cfg: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json"))
            .expect("tauri.conf.json 不是合法 JSON");
        let windows = cfg["app"]["windows"].as_array().expect("缺少 app.windows");
        assert!(!windows.is_empty());
        for w in windows {
            assert_eq!(
                w["create"].as_bool(),
                Some(false),
                "窗口 {} 必须写 create:false",
                w["label"]
            );
        }
    }
}
