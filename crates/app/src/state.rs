//! 应用共享状态。所有字段都用锁包住，命令与宿主能力都在别的线程访问它们。

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};
use efto_core::apps::indexer::{AppIndex, Indexer, ScanReport};
use efto_core::clipboard::ClipboardStore;
use efto_core::config::Settings;
use efto_core::plugins::registry::{DynamicItem, PluginRegistry};
use efto_core::recent::RecentStore;
use efto_core::search::{DefaultPanel, SearchHit};
use efto_core::store::StoreManager;
use efto_core::usage::UsageStore;
use efto_jsrt::{Host, PluginRuntime};

use crate::screenshot::Shot;

/// 单个路径的图标缓存：失败时累计尝试次数，到上限才彻底放弃。
struct IconSlot {
    url: Option<String>,
    attempts: u8,
}

/// 取图标失败最多试几次：每次失败都要打一次 Shell，不能无限重试。
const ICON_MAX_ATTEMPTS: u8 = 3;

/// 进程级共享状态。Tauri 里以 `Arc<AppData>` 的形式 manage，宿主能力通过 AppHandle 取回。
pub struct AppData {
    pub settings: Mutex<Settings>,
    pub index: RwLock<AppIndex>,
    pub registry: RwLock<PluginRegistry>,
    pub usage: Mutex<UsageStore>,
    pub stores: Mutex<StoreManager>,
    pub runtime: Mutex<PluginRuntime>,
    pub report: Mutex<ScanReport>,
    /// 默认面板第一行的快照（最近执行 / 打开 / 使用）。
    pub recent: Mutex<RecentStore>,
    /// 剪贴板文本历史。
    pub clipboard: Mutex<ClipboardStore>,
    /// 浏览器收藏夹快照（仅 `enable_bookmarks` 打开时参与搜索）。
    pub bookmarks: Mutex<efto_core::bookmarks::BookmarkStore>,
    /// 最近一次全屏捕获，等选区窗口来裁剪。
    pub shot: Mutex<Option<Shot>>,
    /// 截图选区窗口/控件识别的会话级降级状态（smart 超时/失败后退回 window）。
    pub shot_detect: Mutex<crate::detect::DetectSession>,
    /// 进行中的长截图（后台滚动拼接线程），同一时刻只允许一个。
    pub long_capture: Mutex<Option<crate::screenshot::LongCapture>>,
    /// 文件图标缓存：key 是 exe / .lnk / logo 的路径。
    icon_cache: Mutex<std::collections::HashMap<String, IconSlot>>,
    /// 搜索框命令的取消令牌（Esc）。同一时刻只允许一条命令。
    pub command_cancel: Mutex<Option<Arc<AtomicBool>>>,
    /// 用户片段（Snippets）。
    pub snippets: Mutex<efto_core::snippets::SnippetStore>,
    /// 文件缓冲：待批量处理的文件路径。
    pub file_buffer: Mutex<Vec<String>>,
    /// 便签纸（`~/.efto/notes.json`）。
    pub notes: Mutex<crate::notes::NoteStore>,
    /// 插件 UI 的文件读写授权（只放行用户选择 / 拖入的路径）。
    pub file_grants: crate::fileapi::FileGrants,
    /// 通用动作抓取到的选中文本（最近一次）。
    pub selection: Mutex<Option<String>>,
    /// 上下文会话引用（通用动作 / 显式选取文件）：类型、来源与不透明引用，取消即释放。
    pub context_refs: Mutex<efto_core::context::ContextRefs>,
    /// 插件声明式视图（列表/表单）的待结算请求（同一时刻最多一个）。
    pub plugin_view: Mutex<crate::plugin_view::ViewState>,
    /// 剪贴板图片缩略图缓存：图片路径 → data URL。
    clip_thumbs: Mutex<std::collections::HashMap<String, String>>,
    /// 系统状态采集的上一轮基线（CPU / 进程差分用）。
    pub sysstat: Mutex<crate::sysstat::Baseline>,
    /// 启动器性能探针：默认关闭，关闭时不写任何样本文件。
    pub perf: Mutex<crate::perf::PerfProbe>,
    /// 本地查询习惯学习（默认关闭；关闭时既不读也不写）。
    pub query_learning: Mutex<efto_core::query_learning::QueryLearning>,
    /// 索引快照代次：只接受代次更大的提交，晚到的旧扫描不覆盖内存与磁盘缓存。
    pub index_generation: Mutex<efto_core::apps::watch::GenerationBoard>,
    /// 索引监听是否可用（监听失败回退定时策略时置 false，界面提示用）。
    pub index_watch: Mutex<IndexWatchState>,
    /// 插件权限授权表（按插件 id + 内容摘要保存，见 `core::plugins::grants`）。
    pub plugin_grants: Mutex<efto_core::plugins::GrantsFile>,
    /// 内容摘要缓存：插件 id → (根目录, 摘要)。根目录变了要重算。
    grant_digests: Mutex<std::collections::HashMap<String, (String, String)>>,
    /// 随 efto 附带的插件 id 集合（默认开放其声明范围，见 spec 2026-12-26-bundled-plugin-default-grants）。
    /// 进程内缓存：内置目录随安装包走，不随运行变化（`None` 表示还没扫过）。
    bundled_ids: Mutex<Option<Vec<String>>>,
    #[cfg(test)]
    pub test_bundled_dir: Mutex<Option<std::path::PathBuf>>,
    /// 跨插件显式传递的待领取引用（一次性，60 秒有效）。
    pub pipeline: Mutex<efto_core::plugins::pipeline::OfferBoard>,
    /// 挂起的 `efto.pipeline.take`（等用户选定接收方）。
    pub pipeline_take: Mutex<Option<crate::pipeline::PendingTake>>,
    /// 结果偏好（精确别名 / 固定首选 / 隐藏）：按稳定 ID 存，不改源清单。
    pub result_prefs: Mutex<efto_core::result_prefs::ResultPrefs>,
    /// 轻量串行工作流（名称 + 触发词 + 1–10 步）。
    pub workflows: Mutex<crate::workflow::WorkflowStore>,
    /// 工作流独占运行令牌，取消时持锁比对归属。
    pub workflow_owner: Mutex<Option<String>>,
    pub workflow_cancel: std::sync::atomic::AtomicBool,
}

/// 索引监听的运行状态，供设置页显示"已回退定时策略"之类提示。
#[derive(Debug, Clone, Default)]
pub struct IndexWatchState {
    /// 监听是否在跑（false = 已回退到只靠定时/手动重建）
    pub watching: bool,
    /// 最近一次监听/扫描失败的原因（界面提示与日志用）
    pub last_error: Option<String>,
    /// 最近一次增量提交的代次
    pub last_generation: u64,
    /// 最近一次增量提交的条目数
    pub last_count: usize,
}

pub type Shared = Arc<AppData>;

/// 未配置运行时（空 / 空白）时，从系统 PATH 探测一次 node / python。
///
/// 找到就写进内存设置并返回 `true`（调用方负责落盘）；已显式配置的路径永远不覆盖，
/// 用户之后仍可在 设置 → 运行时 改成别的解释器。
pub(crate) fn autofill_runtimes(settings: &mut Settings) -> bool {
    autofill_with(settings, efto_core::exec::detect_on_path)
}

/// 探测函数可注入，单测不依赖本机是否装了 node / python。
fn autofill_with(
    settings: &mut Settings,
    detect: impl Fn(efto_core::exec::ScriptRuntime) -> Option<String>,
) -> bool {
    use efto_core::exec::ScriptRuntime;

    fn blank(v: Option<&String>) -> bool {
        v.map(|s| s.trim().is_empty()).unwrap_or(true)
    }

    let mut changed = false;
    if blank(settings.node_path.as_ref()) {
        if let Some(path) = detect(ScriptRuntime::Node) {
            tracing::info!("未配置 Node 运行时，已从 PATH 自动检测: {path}");
            settings.node_path = Some(path);
            changed = true;
        }
    }
    if blank(settings.python_path.as_ref()) {
        if let Some(path) = detect(ScriptRuntime::Python) {
            tracing::info!("未配置 Python 运行时，已从 PATH 自动检测: {path}");
            settings.python_path = Some(path);
            changed = true;
        }
    }
    changed
}

impl AppData {
    pub fn new(host: Arc<dyn Host>) -> Self {
        let settings = Settings::load();
        Self::with_settings(host, settings)
    }

    /// 用调用方已经读好的设置构造（启动路径用它：`setup` 里为了自动检测运行时
    /// 已经 `Settings::load()` 过一次，再读一次等于把 settings.json 解析两遍）。
    pub fn with_settings(host: Arc<dyn Host>, settings: Settings) -> Self {
        let usage = UsageStore::load();
        let (index, report) = match Indexer::load_cache() {
            Some((index, report)) => {
                tracing::info!(
                    "载入索引缓存 {} 条（{}ms 前构建）",
                    index.len(),
                    report.elapsed_ms
                );
                (index, report)
            }
            None => {
                let (index, report) = Indexer::build(&settings, &usage);
                let _ = Indexer::save_cache(&index, &report);
                (index, report)
            }
        };
        let registry = discover_registry(&settings);
        let perf = crate::perf::PerfProbe::new(settings.perf_probe_enabled);
        let learning = if settings.query_learning_enabled {
            efto_core::query_learning::QueryLearning::load()
        } else {
            efto_core::query_learning::QueryLearning::default()
        };
        let grants = efto_core::plugins::GrantsFile::load(&Self::grants_path());
        Self {
            settings: Mutex::new(settings),
            index: RwLock::new(index),
            registry: RwLock::new(registry),
            usage: Mutex::new(usage),
            stores: Mutex::new(StoreManager::default()),
            runtime: Mutex::new(PluginRuntime::new(host)),
            report: Mutex::new(report),
            recent: Mutex::new(RecentStore::load()),
            clipboard: Mutex::new(ClipboardStore::load()),
            bookmarks: Mutex::new(efto_core::bookmarks::BookmarkStore::default()),
            shot: Mutex::new(None),
            shot_detect: Mutex::new(crate::detect::DetectSession::default()),
            long_capture: Mutex::new(None),
            icon_cache: Mutex::new(std::collections::HashMap::new()),
            command_cancel: Mutex::new(None),
            snippets: Mutex::new(efto_core::snippets::SnippetStore::load()),
            file_buffer: Mutex::new(Vec::new()),
            notes: Mutex::new(crate::notes::NoteStore::load()),
            file_grants: crate::fileapi::FileGrants::new(),
            selection: Mutex::new(None),
            context_refs: Mutex::new(efto_core::context::ContextRefs::new()),
            plugin_view: Mutex::new(crate::plugin_view::ViewState::new()),
            clip_thumbs: Mutex::new(std::collections::HashMap::new()),
            sysstat: Mutex::new(crate::sysstat::Baseline::default()),
            perf: Mutex::new(perf),
            query_learning: Mutex::new(learning),
            index_generation: Mutex::new(efto_core::apps::watch::GenerationBoard::new()),
            index_watch: Mutex::new(IndexWatchState::default()),
            plugin_grants: Mutex::new(grants),
            grant_digests: Mutex::new(std::collections::HashMap::new()),
            bundled_ids: Mutex::new(None),
            #[cfg(test)]
            test_bundled_dir: Mutex::new(None),
            pipeline: Mutex::new(efto_core::plugins::pipeline::OfferBoard::new()),
            pipeline_take: Mutex::new(None),
            result_prefs: Mutex::new(efto_core::result_prefs::ResultPrefs::load(
                &efto_core::fsutil::data_root().join("result-prefs.json"),
            )),
            workflows: Mutex::new(crate::workflow::WorkflowStore::load()),
            workflow_owner: Mutex::new(None),
            workflow_cancel: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// 重新扫描索引并刷新插件目录。
    pub fn rebuild(&self) -> ScanReport {
        let settings = self.settings.lock().clone();
        let usage = self.usage.lock().clone();
        let generation = {
            let mut board = self.index_generation.lock();
            board.begin()
        };
        let (index, report) = Indexer::build(&settings, &usage);
        // 按代次提交：构建期间如果有更晚的代次已落地（增量监听抢先），这次旧扫描作废，
        // 内存与磁盘缓存都不倒退。
        if !self.commit_index_snapshot(generation, index, report.clone()) {
            tracing::debug!("旧的索引重建（代次 {generation}）晚到，已丢弃");
            let current = self.report.lock().clone();
            return current;
        }
        self.reload_plugins();
        report
    }

    /// 按代次提交索引快照：只有代次严格大于当前值才更新内存与磁盘缓存。
    ///
    /// 写盘失败的诊断只记日志：内存索引仍按新快照生效，用户在本次会话不受影响。
    pub fn commit_index_snapshot(
        &self,
        generation: u64,
        index: efto_core::apps::indexer::AppIndex,
        report: ScanReport,
    ) -> bool {
        self.commit_index_snapshot_inner(generation, index, report, true)
    }

    /// 提交实现；`persist=false` 只用于单测（避免把测试夹具写进用户真实缓存）。
    fn commit_index_snapshot_inner(
        &self,
        generation: u64,
        index: efto_core::apps::indexer::AppIndex,
        report: ScanReport,
        persist: bool,
    ) -> bool {
        {
            let mut board = self.index_generation.lock();
            if !board.commit(generation) {
                return false;
            }
        }
        let count = index.len();
        if persist {
            if let Err(e) = Indexer::save_cache(&index, &report) {
                tracing::warn!("索引缓存写入失败（本次以内存快照为准）: {e}");
            }
        }
        *self.index.write() = index;
        *self.report.lock() = report;
        let mut w = self.index_watch.lock();
        w.last_generation = generation;
        w.last_count = count;
        true
    }

    /// 只重新发现插件，不动应用索引。插件启停 / 导入后调用。
    ///
    /// 停用与"目录里消失"对运行时的效果相同：已经跑着的 isolate 立即释放；
    /// 启用后不预启动，等用户下次唤起时按需加载。
    pub fn reload_plugins(&self) {
        let settings = self.settings.lock().clone();
        let registry = discover_registry(&settings);

        let old_active: Vec<String> = self
            .registry
            .read()
            .plugins()
            .iter()
            .filter(|p| p.enabled)
            .map(|p| p.id())
            .collect();
        let new_active: Vec<String> = registry
            .plugins()
            .iter()
            .filter(|p| p.enabled)
            .map(|p| p.id())
            .collect();
        for id in old_active.iter().filter(|id| !new_active.contains(id)) {
            self.runtime.lock().stop(id);
        }
        *self.registry.write() = registry;
        // 插件目录内容可能刚被替换（导入 / 更新 / 启停）：摘要缓存必须作废，
        // 否则同 id 换内容后的权限判定会拿旧摘要放行或误报「内容已变化」。
        self.invalidate_grant_digest(None);
    }

    /// 插件运行时登记自己的动态搜索项（`efto.setSearchItems`），并落盘。
    /// 空列表等价于注销；插件未装载时明确报错，不静默丢弃。
    pub fn set_plugin_search_items(
        &self,
        plugin_id: &str,
        items: Vec<DynamicItem>,
    ) -> Result<(), String> {
        // 一次写锁拿够：校验存在、登记、取回快照（之前 read/write/read 取了三次）
        let snapshot = {
            let mut reg = self.registry.write();
            if reg.get(plugin_id).is_none() {
                return Err(format!("插件未安装或清单无效: {plugin_id}"));
            }
            reg.set_dynamic_items(plugin_id, items);
            reg.dynamic_items(plugin_id).map(|s| s.to_vec()).unwrap_or_default()
        };
        save_plugin_search_items_file(plugin_id, &snapshot)
    }

    pub fn record_usage(&self, hit_id: &str) {
        let now = efto_core::apps::indexer::unix_now();
        // 落盘在锁外：save() 是同步磁盘写（杀软/机械盘时可达几十毫秒），持锁写会卡住
        // 其它线程的搜索与启动记录（审查发现的「持锁做 I/O」）。
        let (count, snapshot) = {
            let mut u = self.usage.lock();
            let count = u.record(hit_id, now).count;
            (count, u.clone())
        };
        if let Err(e) = snapshot.save() {
            tracing::warn!("使用记录保存失败: {e}");
        }
        self.index.write().apply_usage(hit_id, count, now);
    }

    pub fn plugin_root(&self, plugin_id: &str) -> Option<PathBuf> {
        self
            .registry
            .read()
            .get(plugin_id)
            .map(|p| p.root.clone())
    }

    /// 插件的可见名字（宿主日志与错误提示用）。
    pub fn plugin_name(&self, plugin_id: &str) -> String {
        self
            .registry
            .read()
            .get(plugin_id)
            .map(|p| p.manifest.name.clone())
            .unwrap_or_else(|| plugin_id.to_string())
    }

    /// 记录一次"执行 / 打开 / 使用"，供默认面板第一行展示。
    pub fn record_recent(&self, hit: &SearchHit) {
        let snapshot = {
            let mut recent = self.recent.lock();
            recent.record(hit);
            recent.clone()
        };
        if let Err(e) = snapshot.save() {
            tracing::warn!("最近使用保存失败: {e}");
        }
    }

    /// 记一次「用词 `query` 成功启动了目标 `target_id`」到本地查询习惯。
    ///
    /// 只在开关打开时做；只接受 1–16 位字母数字词（`normalize_word`），命令/路径/插件参数
    /// 与失败记录一律不进这个文件。存储异常只记诊断，不影响搜索。
    pub fn record_query_success(&self, query: &str, target_id: &str) {
        let enabled = self.settings.lock().query_learning_enabled;
        if !enabled {
            return;
        }
        let now = efto_core::apps::indexer::unix_now();
        let snapshot = {
            let mut l = self.query_learning.lock();
            if !l.record_success(query, target_id, now) {
                return;
            }
            l.clone()
        };
        if let Err(e) = snapshot.save() {
            tracing::warn!("查询习惯保存失败（本次仅内存生效）: {e}");
        }
    }

    /// 清空本地查询习惯（设置页「清空」）。只清内存与文件，不影响其它使用记录。
    pub fn clear_query_learning(&self) {
        let snapshot = {
            let mut l = self.query_learning.lock();
            l.clear();
            l.clone()
        };
        if let Err(e) = snapshot.save() {
            tracing::warn!("查询习惯清空失败: {e}");
        }
    }

    /// 开关切换后重载/清空内存里的学习记录。
    // ------------------------------------------------------------------
    // 插件权限授权（spec 2026-12-26-plugin-grants）
    // ------------------------------------------------------------------

    /// 授权表落盘路径：`~/.efto/plugin-grants.json`。
    pub fn grants_path() -> std::path::PathBuf {
        efto_core::fsutil::data_root().join("plugin-grants.json")
    }

    /// 某插件当前的内容摘要（按根目录缓存；根目录变了要重算）。
    pub fn grant_digest(&self, plugin: &str, root: &std::path::Path) -> String {
        let key = root.to_string_lossy().to_string();
        {
            let cache = self.grant_digests.lock();
            if let Some((r, d)) = cache.get(plugin) {
                if *r == key {
                    return d.clone();
                }
            }
        }
        let digest = efto_core::plugins::grants::content_digest(root);
        self.grant_digests
            .lock()
            .insert(plugin.to_string(), (key, digest.clone()));
        digest
    }

    /// 随 efto 附带的插件 id 集合（进程内缓存；内置目录不存在时为空）。
    fn bundled_ids(&self) -> Vec<String> {
        let mut guard = self.bundled_ids.lock();
        guard
            .get_or_insert_with(efto_core::plugins::PluginRegistry::bundled_plugin_ids)
            .clone()
    }

    /// 该插件是否随 efto 附带（按 id 命中随附插件集合，默认开放其声明范围）。
    pub fn is_bundled_plugin(&self, plugin: &str) -> bool {
        let id = plugin.to_ascii_lowercase();
        self.bundled_ids().iter().any(|b| *b == id)
    }

    /// 判定某个插件的**一个**能力是否可用：声明 + 授权 + 内容摘要 + 随附默认开放。
    ///
    /// 这是宿主侧唯一实现：`host`（JS / UI 通道）、`actions`（动作复查）、
    /// `workflow`（每步复核）都调它，不再各自拼一遍 declared + digest + verdict。
    /// 插件未知 / 已停用 / 平台不匹配时**一律拒绝**（fail-closed）——
    /// 之前 `host.rs` 查不到根目录就 `Ok(())`，等于「不认识就放行」。
    pub fn check_permission(
        &self,
        plugin: &str,
        perm: efto_core::plugins::Permission,
    ) -> Result<(), String> {
        let (declared, root) = {
            let reg = self.registry.read();
            match reg.get(plugin) {
                Some(d) => (d.manifest.permissions.clone(), d.root.clone()),
                None => {
                    return Err(format!(
                        "插件 {plugin} 未安装或已停用，权限 {} 请求已拒绝",
                        perm.as_str()
                    ))
                }
            }
        };
        let digest = self.grant_digest(plugin, &root);
        let bundled = efto_core::config::Settings::bundled_plugin_dir();
        #[cfg(test)]
        let bundled = self.test_bundled_dir.lock().clone().or(bundled);
        let default_open = self.is_bundled_plugin(plugin)
            && bundled.is_some_and(|dir| {
                let installed = dir.join(plugin);
                !crate::update_apply::is_link(&dir) && !crate::update_apply::is_link(&installed)
                    && installed.canonicalize().is_ok_and(|p| p == root)
            });
        // One receipt snapshot for both gates. Do not hold the grants lock during disk I/O.
        let state = crate::official_update::read_state(&crate::official_update::root())?;
        let receipt = state.receipts.iter().find(|r| r.id.eq_ignore_ascii_case(plugin)
            && !crate::update_apply::is_link(std::path::Path::new(&r.installed_path))
            && std::path::Path::new(&r.installed_path).canonicalize().is_ok_and(|p| p == root));
        let pending = receipt.and_then(|r| r.pending_grant.as_ref().filter(|g| g.digest != r.digest));
        let confirmed = receipt.and_then(|r| r.approved.as_ref().filter(|g| g.digest == r.digest));
        let enum_strings = |xs: &[String]| xs.iter().filter_map(|p| efto_core::plugins::Permission::parse(p).ok()).collect::<Vec<_>>();
        let pending_raw = pending.as_ref().map(|g| (g.digest.clone(), enum_strings(&g.declared)));
        let confirmed_raw = confirmed.as_ref().map(|g| (g.digest.clone(), enum_strings(&g.declared), enum_strings(&g.granted)));
        let pending_view = pending_raw.as_ref().map(|(d,p)| (d.as_str(), p.as_slice()));
        let confirmed_view = confirmed_raw.as_ref().map(|(d,p,g)| (d.as_str(), p.as_slice(), g.as_slice()));
        let grants = self.plugin_grants.lock();
        let v = if receipt.is_some() {
            grants.verdict_for_official(plugin, &digest, &declared, perm, pending_view, confirmed_view, default_open)
        } else { grants.verdict_with_default(plugin, &digest, &declared, perm, default_open) };
        if v.is_allowed() {
            Ok(())
        } else {
            Err(v.message(perm))
        }
    }

    /// 测试用：直接指定随附插件集合（单测进程没有 exe 同级的 `plugins/`，
    /// 也避免依赖用户的授权表内容）。
    #[cfg(test)]
    pub fn set_bundled_ids_for_test(&self, ids: &[&str]) {
        *self.bundled_ids.lock() = Some(ids.iter().map(|s| s.to_ascii_lowercase()).collect());
    }

    /// 根目录内容变化后清掉摘要缓存（插件重载 / 目录变更时调用）。
    pub fn invalidate_grant_digest(&self, plugin: Option<&str>) {
        let mut cache = self.grant_digests.lock();
        match plugin {
            Some(id) => {
                cache.remove(id);
            }
            None => cache.clear(),
        }
    }

    /// 批准某插件的权限（用当前内容摘要保存）。
    pub fn approve_plugin_grants(
        &self,
        plugin: &str,
        root: &std::path::Path,
        granted: &[efto_core::plugins::Permission],
    ) -> Result<(), String> {
        // 复用摘要缓存（`grant_digest` 自己会按根目录命中 / 重算），不再重复哈希一遍
        let digest = self.grant_digest(plugin, root);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        // 落盘在锁外做：写盘慢（磁盘抖动 / 杀软）时不能卡住别的线程查权限
        let snapshot = {
            let mut grants = self.plugin_grants.lock();
            grants.approve(plugin, &digest, granted, now)?;
            grants.clone()
        };
        snapshot.save(&Self::grants_path())
    }

    /// 撤销某插件的授权（整条删除并落盘）。
    pub fn revoke_plugin_grants(&self, plugin: &str) -> bool {
        let changed = {
            let mut grants = self.plugin_grants.lock();
            let changed = grants.revoke(plugin);
            if !changed {
                return false;
            }
            grants.clone()
        };
        if let Err(e) = changed.save(&Self::grants_path()) {
            tracing::warn!("权限授权表落盘失败: {e}");
        }
        true
    }

    /// 开关切换后重载/清空内存里的学习记录。
    pub fn apply_query_learning_enabled(&self, on: bool) {
        let mut l = self.query_learning.lock();
        if on {
            *l = efto_core::query_learning::QueryLearning::load();
        } else {
            l.clear();
        }
    }

    /// 清空"最近使用"（默认面板上的清除按钮）。
    pub fn clear_recent(&self) {
        let snapshot = {
            let mut recent = self.recent.lock();
            recent.clear();
            recent.clone()
        };
        if let Err(e) = snapshot.save() {
            tracing::warn!("最近使用清空失败: {e}");
        }
    }

    /// 取文件/快捷方式/插件 logo 的系统图标（data URL）。结果按路径缓存。
    pub fn icon_for(&self, path: &str) -> Option<String> {
        let path = path.trim();
        if path.is_empty() {
            return None;
        }
        {
            let cache = self.icon_cache.lock();
            if let Some(slot) = cache.get(path) {
                if slot.url.is_some() || slot.attempts >= ICON_MAX_ATTEMPTS {
                    return slot.url.clone();
                }
            }
        }
        let icon = crate::icons::data_url(path).ok();
        let mut cache = self.icon_cache.lock();
        // 图标很小，但条目上限还是要有，避免长跑后无限增长
        if cache.len() >= 512 {
            cache.clear();
        }
        let attempts = cache.get(path).map_or(1, |s| s.attempts.saturating_add(1));
        cache.insert(
            path.to_string(),
            IconSlot {
                url: icon.clone(),
                attempts,
            },
        );
        icon
    }

    /// 最近使用快照。插件已卸载的条目不展示（否则点了只会报"插件未安装"）。
    fn recent_hits(&self, n: usize) -> Vec<SearchHit> {
        let recent = self.recent.lock();
        let mut hits = recent.recent(n, |hit| match &hit.payload {
            efto_core::search::HitPayload::Plugin { plugin_id, .. } => {
                self.registry.read().get(plugin_id).is_some()
            }
            _ => true,
        });
        // 旧版快照可能没存 icon，用启动目标路径补一次；否则历史条目永远停在首字头像
        for hit in &mut hits {
            if hit.icon.is_none() {
                if let efto_core::search::HitPayload::Launch { target } = &hit.payload {
                    hit.icon = Some(target.path.clone());
                }
            }
        }
        hits
    }

    pub fn search(&self, query: &str, limit: Option<usize>) -> Vec<efto_core::search::SearchHit> {
        let (limit, tools, bookmarks_enabled, settings) = {
            let s = self.settings.lock();
            (
                limit.unwrap_or(s.max_results),
                s.tools.clone(),
                s.enable_bookmarks,
                s.clone(),
            )
        };
        // 空查询：默认面板 = 最近使用 + 用户配置的常用工具
        let panel = if query.trim().is_empty() {
            Some(DefaultPanel {
                recent: self.recent_hits(5),
                tools,
            })
        } else {
            None
        };
        // 锁顺序固定为 settings → registry → index（AGENTS.md 硬性约定 8）：
        // 之前先取 index 再取 registry，与其它路径（rebuild / index_status）相反，会互相死锁。
        let registry = self.registry.read();
        let index = self.index.read();
        let snippets = self.snippets.lock().clone();
        let snippet_ref = if snippets.is_empty() {
            None
        } else {
            Some(&snippets)
        };
        let hits = if bookmarks_enabled && !query.trim().is_empty() {
            // refresh 只按 mtime 比较，没变化时不读盘（快路径）
            let mut store = self.bookmarks.lock();
            store.refresh();
            efto_core::search::SearchService::query_with_sources(
                query,
                &index,
                &registry,
                limit,
                panel.as_ref(),
                Some(&store),
                Some(&settings),
                snippet_ref,
            )
        } else {
            efto_core::search::SearchService::query_with_sources(
                query,
                &index,
                &registry,
                limit,
                panel.as_ref(),
                None,
                Some(&settings),
                snippet_ref,
            )
        };
        // 用户偏好与习惯学习：隐藏 → 别名 → 学习 → 别名（压过学习）→ 固定。
        // 整条链在 `result_prefs::apply_user_preferences` 里，CLI 也调同一份，避免两通道分叉。
        // 特殊入口判定已在 `query_with_sources` 内部先跑（命令 / 网页搜索 / 系统设置前缀），
        // 所以这里只影响普通查询的结果顺序与存在性。
        let prefs = self.result_prefs.lock().clone();
        let learning_guard = (settings.query_learning_enabled && !query.trim().is_empty())
            .then(|| self.query_learning.lock());
        efto_core::result_prefs::apply_user_preferences(
            hits,
            query,
            &prefs,
            learning_guard.as_deref(),
            efto_core::apps::indexer::unix_now(),
        )
    }

    /// 剪贴板图片缩略图（96px PNG data URL）。按路径缓存，失败不缓存。
    pub fn clip_thumb(&self, image: &str) -> Option<String> {
        {
            let cache = self.clip_thumbs.lock();
            if let Some(url) = cache.get(image) {
                return Some(url.clone());
            }
        }
        let url = crate::icons::thumbnail_data_url(image, 96).ok()?;
        let mut cache = self.clip_thumbs.lock();
        if cache.len() >= 128 {
            cache.clear();
        }
        cache.insert(image.to_string(), url.clone());
        Some(url)
    }

    /// 加入文件缓冲（去重、上限 100）。返回是否新增。
    pub fn buffer_add(&self, path: &str) -> bool {
        let path = path.trim();
        if path.is_empty() {
            return false;
        }
        let mut buf = self.file_buffer.lock();
        if buf.iter().any(|p| p.eq_ignore_ascii_case(path)) {
            return false;
        }
        if buf.len() >= 100 {
            return false;
        }
        buf.push(path.to_string());
        true
    }

    /// 把脏的插件数据落盘（pump 与退出时都会调用）。
    pub fn flush_stores(&self) {
        if let Err(e) = self.flush_stores_checked() {
            tracing::error!("插件数据落盘失败: {e}");
        }
    }

    pub fn flush_stores_checked(&self) -> Result<(), String> {
        self.stores.lock().flush_all().map_err(|e| e.to_string())
    }

    /// Reload authorization after a confirmed update committed its file. Until this happens
    /// the old in-memory snapshot stays fail-closed against new capabilities.
    pub(crate) fn reload_grants_from_disk(&self) -> Result<(), String> {
        let disk = efto_core::plugins::grants::GrantsFile::load_checked(&Self::grants_path())?;
        *self.plugin_grants.lock() = disk;
        self.invalidate_grant_digest(None);
        Ok(())
    }
}

/// 设置页展示的一条插件命令：原触发词 + 用户自定义触发词。
#[derive(Debug, Clone, serde::Serialize)]
pub struct PluginCmdView {
    pub cmd: String,
    pub label: String,
    /// 空字符串 = 没有自定义，用清单里的原词
    pub alias: String,
}

/// 插件动态搜索项的落盘目录（`~/.efto/plugin-search`）。
fn dynamic_items_dir() -> PathBuf {
    efto_core::fsutil::data_root().join("plugin-search")
}

/// 把动态搜索项写入 `~/.efto/plugin-search/<id>.json`；空列表等价于删除文件。
/// GUI 与 CLI 宿主共用这一份落盘逻辑。
pub fn save_plugin_search_items_file(
    plugin_id: &str,
    items: &[DynamicItem],
) -> Result<(), String> {
    let dir = dynamic_items_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建 {} 失败: {e}", dir.display()))?;
    let path = dir.join(format!("{}.json", file_stem(plugin_id)));
    if items.is_empty() {
        let _ = std::fs::remove_file(&path);
        return Ok(());
    }
    let payload = serde_json::json!({ "plugin": plugin_id, "items": items });
    let bytes = serde_json::to_vec_pretty(&payload).map_err(|e| e.to_string())?;
    std::fs::write(&path, bytes).map_err(|e| format!("写入 {} 失败: {e}", path.display()))
}

fn file_stem(plugin_id: &str) -> String {
    let s: String = plugin_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "plugin".into()
    } else {
        s
    }
}

/// 启动 / 重建索引时把上一次落盘的动态搜索项灌回注册表。
/// 插件已被卸载的文件直接跳过（不删，装回来自动恢复）。
pub(crate) fn load_dynamic_items(registry: &mut PluginRegistry) {
    let Ok(rd) = std::fs::read_dir(dynamic_items_dir()) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            tracing::warn!("动态搜索项文件无法解析: {}", path.display());
            continue;
        };
        let Some(plugin) = value.get("plugin").and_then(|v| v.as_str()) else {
            continue;
        };
        if registry.get(plugin).is_none() {
            continue;
        }
        let items = value
            .get("items")
            .and_then(|v| serde_json::from_value::<Vec<DynamicItem>>(v.clone()).ok())
            .unwrap_or_default();
        registry.set_dynamic_items(plugin, items);
    }
}

/// 按当前设置发现插件并灌入别名 / 停用名单 / 动态搜索项。
///
/// 启动（`AppData::with_settings`）与 `reload_plugins` 共用这一份，避免两处各写一遍。
pub(crate) fn discover_registry(settings: &Settings) -> PluginRegistry {
    let mut registry = PluginRegistry::discover(&settings.effective_plugin_dirs());
    registry.set_cmd_aliases(settings.cmd_aliases.clone());
    registry.set_disabled(&settings.disabled_plugins);
    load_dynamic_items(&mut registry);
    registry
}

/// 前端 `list_plugins` 的精简视图。
#[derive(Debug, Clone, serde::Serialize)]
pub struct PluginView {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub running: bool,
    pub enabled: bool,
    pub has_ui: bool,
    pub has_backend: bool,
    pub cmds: Vec<PluginCmdView>,
    pub problems: Vec<String>,
    /// 清单 `engines.efto` 与当前宿主是否兼容（false 时不进搜索、不能被唤起）。
    pub host_compatible: bool,
    pub root: String,
    /// 清单声明的可打开扩展名（fileTypes），空 = 不参与「打开方式」。
    pub file_types: Vec<String>,
    /// 当前 exe 是否已为该插件注册扩展名（设置页显示状态用）。
    pub assoc: bool,
}

pub fn plugin_views(data: &AppData) -> Vec<PluginView> {
    // 锁顺序 settings → registry（见 AGENTS.md）
    let aliases = data.settings.lock().cmd_aliases.clone();
    let registry = data.registry.read();
    let runtime = data.runtime.lock();
    let exe = std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().to_string());
    registry
        .plugins()
        .iter()
        .map(|p| {
            let id = p.id();
            let own = aliases.get(&id);
            PluginView {
                id,
                name: p.manifest.name.clone(),
                version: p.manifest.version.clone(),
                description: p.manifest.description.clone(),
                running: runtime.is_running(&p.id()),
                enabled: p.enabled,
                has_ui: p.has_ui(),
                has_backend: p.has_backend(),
                cmds: p
                    .manifest
                    .cmds
                    .iter()
                    .map(|c| PluginCmdView {
                        cmd: c.cmd.clone(),
                        label: c.label.clone(),
                        alias: own.and_then(|m| m.get(&c.cmd)).cloned().unwrap_or_default(),
                    })
                    .collect(),
                problems: p.problems.clone(),
                host_compatible: p.host_compatible(),
                root: p.root.to_string_lossy().to_string(),
                file_types: p.manifest.file_types.clone(),
                assoc: exe.as_deref().is_some_and(|e| {
                    efto_core::apps::assoc::is_registered(&p.id(), e, &p.manifest.file_types)
                }),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NullHost;
    impl Host for NullHost {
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

    fn data() -> AppData {
        AppData::new(Arc::new(NullHost))
    }

    #[test]
    fn bootstraps_without_cache_or_plugins() {
        let d = data();
        // 不校验具体条数（取决于本机），只要求状态可用且不 panic
        let hits = d.search("a", Some(5));
        assert!(hits.len() <= 5);
        let views = plugin_views(&d);
        assert!(views.len() <= 1000);
    }

    #[test]
    fn usage_roundtrip_updates_index() {
        let d = data();
        // 空查询返回的是"最近使用 + 内置动作"，动作项不在应用索引里，这里必须走真实应用命中
        let hits = d.search("a", Some(80));
        let app_hit = hits
            .iter()
            .find(|h| h.kind == efto_core::ItemKind::App)
            .cloned();
        let Some(hit) = app_hit else {
            println!("本机没有能匹配 'a' 的应用，跳过");
            return;
        };
        d.record_usage(&hit.id);
        let idx = d.index.read();
        let e = idx.get(&hit.id).expect("命中项应存在于索引");
        assert!(e.use_count >= 1, "use_count 应随启动增长：{:?}", e.use_count);
        assert!(e.last_used_ts > 0);
        drop(idx);
        // 动作项 id 不在应用索引里，但记录使用不能 panic（前端会无差别调用）
        d.record_usage("action:settings");
        assert!(d.index.read().get("action:settings").is_none());
    }

    #[test]
    fn rebuild_is_idempotent_and_updates_report() {
        let d = data();
        let r1 = d.rebuild();
        let r2 = d.rebuild();
        assert!(r2.merged > 0, "本机应至少索引到一些应用：{r2:?}");
        assert_eq!(r1.merged, r2.merged, "两次重建结果应一致");
    }

    #[test]
    fn autofill_runtimes_only_fills_blank_fields() {
        use efto_core::exec::ScriptRuntime;

        let mut s = Settings::default();
        s.node_path = Some("   ".into());
        s.python_path = Some("D:/custom/python.exe".into());
        let changed = autofill_with(&mut s, |rt| match rt {
            ScriptRuntime::Node => Some("C:/Program Files/nodejs/node.exe".into()),
            ScriptRuntime::Python => Some("should-not-be-used".into()),
        });
        assert!(changed);
        assert_eq!(
            s.node_path.as_deref(),
            Some("C:/Program Files/nodejs/node.exe")
        );
        // 已配置的路径永不覆盖
        assert_eq!(s.python_path.as_deref(), Some("D:/custom/python.exe"));

        // 第二次调用无事可做
        assert!(!autofill_with(&mut s, |_| Some("C:/other.exe".into())));
        assert_eq!(
            s.node_path.as_deref(),
            Some("C:/Program Files/nodejs/node.exe")
        );
    }

    #[test]
    fn autofill_runtimes_keeps_fields_empty_when_nothing_detected() {
        let mut s = Settings::default();
        assert!(!autofill_with(&mut s, |_| None));
        assert!(s.node_path.is_none());
        assert!(s.python_path.is_none());
    }

    /// 按代次提交：晚到的旧扫描被丢弃，内存索引不倒退。
    #[test]
    fn stale_index_generation_does_not_overwrite_newer_snapshot() {
        let d = data();
        let g1 = d.index_generation.lock().begin();
        let g2 = d.index_generation.lock().begin();
        assert!(g2 > g1, "发号器必须递增：{g1} then {g2}");

        let mut newer = efto_core::apps::indexer::AppIndex::empty();
        // 用一条构造的应用条目代表"新快照"
        let mut e = efto_core::apps::model::AppEntry::new(
            "Newer",
            efto_core::apps::model::LaunchTarget::exe("C:\\newer.exe"),
            efto_core::apps::model::AppSource::StartMenu,
        );
        e.finalize();
        newer = efto_core::apps::indexer::AppIndex::from_entries(vec![e]);
        let report = ScanReport::default();

        assert!(d.commit_index_snapshot_inner(g2, newer.clone(), report.clone(), false));
        assert_eq!(d.index.read().len(), newer.len());
        assert!(d.commit_index_snapshot_inner(g2, newer.clone(), report.clone(), false) == false,
            "同代次重复提交必须被拒绝");

        // 旧代次晚到：不得覆盖
        let older = efto_core::apps::indexer::AppIndex::from_entries(vec![]);
        assert!(
            !d.commit_index_snapshot_inner(g1, older, report.clone(), false),
            "旧代次必须被拒绝"
        );
        assert_eq!(d.index.read().len(), newer.len(), "内存索引不得倒退");
        assert_eq!(d.index_watch.lock().last_generation, g2);
    }

    /// 监听状态默认未运行，可通过锁读到最近一次错误/代次。
    #[test]
    fn index_watch_state_starts_idle() {
        let d = data();
        let w = d.index_watch.lock();
        assert!(!w.watching);
        assert!(w.last_error.is_none());
        assert_eq!(w.last_generation, 0);
    }

    /// 宿主级增量链路：目录里新增快捷方式后，一轮 poll + 代次提交让搜索立刻查到，
    /// 且旧代次提交不得把快照退回去（磁盘缓存不写，避免污染用户 ~/.efto）。
    #[test]
    fn incremental_poll_makes_new_shortcut_searchable_through_host_snapshot() {
        use efto_core::apps::watch::{scan_dir, IncrementalIndex};
        let d = data();
        let dir = tempfile::tempdir().unwrap();
        let ignore = efto_core::apps::startmenu::IgnoreMatcher::new(&[]);
        let mut inc = IncrementalIndex::new();
        let dirs = vec![(dir.path().to_path_buf(), usize::MAX)];
        let scanner = |p: &std::path::Path, depth: usize| scan_dir(p, &ignore, depth);
        let g1 = d.index_generation.lock().begin();
        inc.poll(&dirs, scanner);
        let idx = efto_core::apps::indexer::AppIndex::from_entries(inc.raw_entries());
        assert!(d.commit_index_snapshot_inner(g1, idx, ScanReport::default(), false));
        assert!(
            d.search("zzz widget", Some(5))
                .iter()
                .all(|h| h.title != "Zzz Widget"),
            "未新增前不该搜到该条目"
        );

        // 新增一个 .url 快捷方式
        let p = dir.path().join("Zzz Widget.url");
        std::fs::write(
            &p,
            "[InternetShortcut]\r\nURL=https://example.com/zzz\r\nFriendlyName=Zzz Widget\r\n",
        )
        .unwrap();
        let out = inc.poll(&dirs, scanner);
        assert!(out.changed);
        let g2 = d.index_generation.lock().begin();
        let idx2 = efto_core::apps::indexer::AppIndex::from_entries(inc.raw_entries());
        assert!(d.commit_index_snapshot_inner(g2, idx2, ScanReport::default(), false));
        let hits = d.search("zzz widget", Some(5));
        assert!(
            hits.iter().any(|h| h.title == "Zzz Widget"),
            "新增快捷方式应可搜到：{hits:?}"
        );
        // 旧代次晚到不得覆盖
        let empty = efto_core::apps::indexer::AppIndex::default();
        assert!(!d.commit_index_snapshot_inner(g1, empty, ScanReport::default(), false));
        let hits = d.search("zzz widget", Some(5));
        assert!(hits.iter().any(|h| h.title == "Zzz Widget"), "快照不得倒退");
    }

    /// 查询习惯学习默认关闭：关闭时启动不读、记录不写。
    #[test]
    fn query_learning_disabled_by_default_and_records_nothing() {
        let d = data();
        assert!(!d.settings.lock().query_learning_enabled);
        d.record_query_success("v", "app-b");
        assert!(d.query_learning.lock().is_empty());
    }

    /// 开关打开也只收 1–16 位字母数字词：命令、路径、插件参数一律不落盘。
    #[test]
    fn query_learning_rejects_commands_paths_and_params_even_when_enabled() {
        let d = data();
        d.settings.lock().query_learning_enabled = true;
        for bad in ["> ipconfig", "C:\\Users\\a", "git:status", "v s", ""] {
            d.record_query_success(bad, "app-b");
        }
        assert!(
            d.query_learning.lock().is_empty(),
            "不合格的查询不得写入：{:?}",
            d.query_learning.lock().len()
        );
    }

    /// 验收 3：取消后旧引用失效（宿主 state 侧同一份 ContextRefs 语义）。
    #[test]
    fn context_session_cancel_invalidates_old_reference() {
        let d = data();
        let (id1, actions) = {
            let mut refs = d.context_refs.lock();
            let s = refs
                .open_text(
                    "https://example.com",
                    efto_core::context::ContextSource::Selection,
                    false,
                    false,
                )
                .expect("URL 应建会话");
            (s.ref_.id, s.summary().actions)
        };
        assert!(actions.iter().any(|a| a == "open"), "{actions:?}");
        // 取消：释放引用，旧 id 立即失效
        assert_eq!(d.context_refs.lock().cancel(), Some(id1));
        let err = d
            .context_refs
            .lock()
            .authorize(Some(id1), "open")
            .unwrap_err();
        assert!(err.contains("取消") || err.contains("过期"), "{err}");
        // 新会话是新 id，旧 id 仍不可用
        let id2 = {
            let mut refs = d.context_refs.lock();
            refs.open_text("hello", efto_core::context::ContextSource::Selection, false, false)
                .unwrap()
                .ref_
                .id
        };
        assert!(id2 > id1);
        assert!(d.context_refs.lock().authorize(Some(id1), "copy").is_err());
        assert!(d.context_refs.lock().authorize(Some(id2), "copy").is_ok());
    }

    /// 文件上下文只接受显式选取的文件：文本里的路径不建文件会话。
    #[test]
    fn text_path_is_never_classified_as_file_context() {
        let d = data();
        let mut refs = d.context_refs.lock();
        let s = refs
            .open_text("C:\\Windows\\System32\\notepad.exe", efto_core::context::ContextSource::Selection, false, false)
            .expect("文本路径应作为文本建会话");
        assert_eq!(s.ref_.kind, efto_core::context::ContextKind::Text);
        assert_ne!(s.ref_.kind, efto_core::context::ContextKind::File);
        assert!(s.summary().actions.iter().any(|a| a == "copy"));
        assert!(!s.summary().actions.iter().any(|a| a == "reveal"));
    }

    /// 验收 1（state 侧）：固定首选优先于习惯学习 —— 即使学习把另一个目标计了高次，
    /// 固定那个仍在组首。
    #[test]
    fn pin_outranks_query_learning_in_search() {
        let d = data();
        // 找两条 App 结果做夹具（依赖本机索引；没有就跳过）。
        // 固定只在**同匹配等级**组内抬升（`raise_to_group_head`），所以两条夹具必须
        // 来自同一个 reason 组；不同平台/机器上同名应用可能落在不同等级
        // （macOS 上 `aDrive` 是 prefix、`Photo Booth` 是 word_start）。
        let hits = d.search("a", Some(50));
        let apps: Vec<_> = hits
            .iter()
            .filter(|h| h.kind == efto_core::ItemKind::App)
            .cloned()
            .collect();
        let group: Vec<_> = apps
            .iter()
            .find_map(|h| {
                let same: Vec<_> = apps
                    .iter()
                    .filter(|o| o.reason == h.reason && o.id != h.id)
                    .cloned()
                    .collect();
                (!same.is_empty()).then(|| {
                    let mut v = vec![h.clone()];
                    v.extend(same);
                    v
                })
            })
            .unwrap_or_default();
        if group.len() < 2 {
            println!("本机没有同匹配等级的两条 'a' 应用，跳过");
            return;
        }
        let target = group.last().unwrap().clone();
        // 让另一个目标被"学习"很多次
        d.settings.lock().query_learning_enabled = true;
        for _ in 0..5 {
            d.record_query_success("a", &group[0].id);
        }
        // 固定 target 为 "a" 的首选
        {
            let mut p = d.result_prefs.lock();
            p.add_pin("a", &target).unwrap();
        }
        let hits2 = d.search("a", Some(50));
        // 只比该 reason 组内的最前一行（其它等级的 App 行在固定范围之外）
        let first_in_result = hits2
            .iter()
            .find(|h| h.kind == efto_core::ItemKind::App && h.reason == target.reason)
            .cloned()
            .expect("应有同等级 App 结果");
        assert_eq!(
            first_in_result.id, target.id,
            "显式固定必须优先于习惯学习（学习把 {} 计了 5 次）",
            group[0].id
        );
    }

    /// 验收 2（state 侧）：隐藏后搜索不出，恢复后又能搜到（原序不变仍按分数）。
    #[test]
    fn hidden_target_disappears_and_returns_after_unhide() {
        let d = data();
        let hits = d.search("a", Some(50));
        let Some(target) = hits
            .iter()
            .find(|h| h.kind == efto_core::ItemKind::App)
            .cloned()
        else {
            println!("本机没有可匹配 'a' 的应用，跳过");
            return;
        };
        {
            let mut p = d.result_prefs.lock();
            p.hide(&target.id);
        }
        let hidden = d.search("a", Some(50));
        assert!(
            !hidden.iter().any(|h| h.id == target.id),
            "隐藏的目标不应出现在结果里"
        );
        // 恢复
        d.result_prefs.lock().unhide(&target.id);
        let back = d.search("a", Some(50));
        assert!(back.iter().any(|h| h.id == target.id), "取消隐藏后应重新出现");
    }
}
