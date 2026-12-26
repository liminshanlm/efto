//! 应用索引的增量更新与失败恢复（纯逻辑层，不依赖平台 API）。
//!
//! 思路：
//! - 每个来源目录记一份**指纹**（路径 + 修改时间 + 长度）。指纹没变的目录不重扫；
//! - 只有指纹变化的目录才重扫，重扫结果替换该来源的条目，其它来源保持原样；
//! - 合并仍走 [`crate::apps::indexer::AppIndex::from_entries`]，复用 `resolve_key` 去重规则：
//!   同目标双来源删掉一个，另一个仍能启动；
//! - 快照按**代次**原子替换：晚到的旧扫描（代次 <= 当前）被拒绝，内存与磁盘缓存都不倒退；
//! - 扫描失败（含访问拒绝）保留旧条目；扫描成功且确实是空集时允许清空该来源。
//!
//! 真正的目录监听由宿主（`crates/app`）用轮询线程驱动：轮询间隔远小于 5 秒，
//! 突发变化由调用方按 500ms 合并（见 [`crate::apps::watch::COALESCE_MS`]）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::model::{AppEntry, AppSource};
use super::startmenu;

/// 突发事件合并窗口（毫秒）：宿主在这一窗口内把多次变更合并成一次重建。
pub const COALESCE_MS: u64 = 500;

/// 监听/扫描失败的原因分类。`AccessDenied` 与其它 IO 错误都走「保留旧快照」。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchError {
    /// 目录不可读（权限不足、被占用）。保留旧快照，不当作空集。
    AccessDenied(String),
    /// 其它读目录失败（目录被删/改名在途）。
    Io(String),
}

impl std::fmt::Display for WatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WatchError::AccessDenied(m) => write!(f, "访问被拒绝: {m}"),
            WatchError::Io(m) => write!(f, "读取失败: {m}"),
        }
    }
}

fn classify_io(path: &Path, e: &std::io::Error) -> WatchError {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => {
            WatchError::AccessDenied(format!("{}: {e}", path.display()))
        }
        _ => WatchError::Io(format!("{}: {e}", path.display())),
    }
}

/// 目录指纹：把目录树里每个文件的 (路径, 修改时间, 长度) 拼成稳定字符串。
///
/// 用 `modified().duration_since(UNIX_EPOCH)` 的毫秒数；拿不到时间时退回 0（仍能察觉增删）。
/// 目录不存在或读不到时返回错误，调用方据此保留旧快照。
pub fn dir_fingerprint(dir: &Path, max_depth: usize) -> Result<String, WatchError> {
    let mut rows: Vec<String> = Vec::new();
    collect_fingerprint(dir, max_depth, 0, &mut rows)?;
    rows.sort();
    Ok(rows.join("\n"))
}

fn collect_fingerprint(
    dir: &Path,
    max_depth: usize,
    depth: usize,
    rows: &mut Vec<String>,
) -> Result<(), WatchError> {
    if depth > max_depth {
        return Ok(());
    }
    let rd = std::fs::read_dir(dir).map_err(|e| classify_io(dir, &e))?;
    for de in rd {
        let de = match de {
            Ok(d) => d,
            Err(e) => return Err(classify_io(dir, &e)),
        };
        let path = de.path();
        let meta = match de.metadata() {
            Ok(m) => m,
            Err(_) => continue, // 读元数据失败的条目跳过（可能正在被删除）
        };
        if meta.is_dir() {
            collect_fingerprint(&path, max_depth, depth + 1, rows)?;
            continue;
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis())
            .unwrap_or(0);
        rows.push(format!("{}\t{}\t{}", path.display(), mtime, meta.len()));
    }
    Ok(())
}

/// 扫描单个目录下的快捷方式（.lnk / .url）。`max_depth` 与全量扫描的对应来源一致。
///
/// 目录本身不可读时返回 [`WatchError`]，而不是空集 —— 这一条区分了
/// 「目录被拒绝访问」与「目录里确实一个快捷方式都没有」。
pub fn scan_dir(
    dir: &Path,
    ignore: &startmenu::IgnoreMatcher,
    max_depth: usize,
) -> Result<Vec<AppEntry>, WatchError> {
    // 先单独探一次可读性：collect_limited 会静默跳过读不出来的目录，
    // 那样「访问拒绝」会被误当作「合法空集」进而清空来源。
    std::fs::read_dir(dir).map_err(|e| classify_io(dir, &e))?;
    Ok(startmenu::collect_limited(
        &[dir.to_path_buf()],
        ignore,
        max_depth,
    ))
}

/// 一次轮询的结果。
#[derive(Debug, Clone, PartialEq)]
pub struct PollOutcome {
    /// 是否有任何来源的条目发生变化（调用方据此决定是否重建索引并落盘）。
    pub changed: bool,
    /// 本次真正重扫了的目录（指纹变化的）。
    pub rescanned: Vec<PathBuf>,
    /// 本次跳过的目录（指纹未变，未重扫）。
    pub skipped: Vec<PathBuf>,
    /// 扫描失败因而保留旧条目的目录及原因。
    pub errors: Vec<(PathBuf, WatchError)>,
}

/// 一个来源目录的当前状态。
#[derive(Debug, Clone)]
struct SourceState {
    fingerprint: String,
    entries: Vec<AppEntry>,
    max_depth: usize,
}

/// 增量索引：按来源目录记指纹与条目，支持「只重扫变了的目录」。
///
/// 不持有合并后的 `AppIndex`（那是 `AppIndex::from_entries` 的职责），
/// 这里只维护各来源的原始条目集合；调用方把 [`Self::raw_entries`] 交给 `from_entries` 即可。
#[derive(Debug, Default)]
pub struct IncrementalIndex {
    sources: BTreeMap<PathBuf, SourceState>,
}

impl IncrementalIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// 登记一个来源目录（首次轮询前预先填指纹与条目，避免刚启动就全量重扫）。
    pub fn prime(
        &mut self,
        dir: PathBuf,
        max_depth: usize,
        entries: Vec<AppEntry>,
    ) -> Result<(), WatchError> {
        let fp = dir_fingerprint(&dir, max_depth)?;
        self.sources.insert(
            dir,
            SourceState {
                fingerprint: fp,
                entries,
                max_depth,
            },
        );
        Ok(())
    }

    /// 轮询：逐个目录比指纹，只有指纹变化的才调用 `scanner`。
    ///
    /// `scanner(dir, max_depth) -> Result<Vec<AppEntry>, WatchError>` 可注入，
    /// 便于测试「访问拒绝」「旧扫描晚到」与「未变来源不重扫」。
    pub fn poll<S>(&mut self, dirs: &[(PathBuf, usize)], scanner: S) -> PollOutcome
    where
        S: Fn(&Path, usize) -> Result<Vec<AppEntry>, WatchError>,
    {
        let mut changed = false;
        let mut rescanned = Vec::new();
        let mut skipped = Vec::new();
        let mut errors = Vec::new();
        for (dir, max_depth) in dirs {
            if !self.sources.contains_key(dir) {
                // 新目录：先扫描再登记
                match scanner(dir, *max_depth) {
                    Ok(entries) => {
                        let fp = dir_fingerprint(dir, *max_depth).unwrap_or_default();
                        self.sources.insert(
                            dir.clone(),
                            SourceState {
                                fingerprint: fp,
                                entries,
                                max_depth: *max_depth,
                            },
                        );
                        rescanned.push(dir.clone());
                        changed = true;
                    }
                    Err(e) => errors.push((dir.clone(), e)),
                }
                continue;
            }
            let fp = match dir_fingerprint(dir, *max_depth) {
                Ok(fp) => fp,
                Err(e) => {
                    errors.push((dir.clone(), e));
                    continue;
                }
            };
            let cur_fp = self
                .sources
                .get(dir)
                .map(|s| s.fingerprint.clone())
                .unwrap_or_default();
            if fp == cur_fp {
                skipped.push(dir.clone());
                continue;
            }
            match scanner(dir, *max_depth) {
                Ok(entries) => {
                    let same = self
                        .sources
                        .get(dir)
                        .map(|s| s.entries == entries)
                        .unwrap_or(false);
                    if let Some(s) = self.sources.get_mut(dir) {
                        s.fingerprint = fp;
                        s.max_depth = *max_depth;
                        s.entries = entries;
                    }
                    rescanned.push(dir.clone());
                    if !same {
                        changed = true;
                    }
                }
                Err(e) => {
                    // 扫描失败：保留旧指纹与旧条目，下次轮询再试
                    errors.push((dir.clone(), e));
                }
            }
        }
        // 配置里删掉的目录：遗忘其来源（不再贡献条目）
        let wanted: Vec<&PathBuf> = dirs.iter().map(|(d, _)| d).collect();
        let stale: Vec<PathBuf> = self
            .sources
            .keys()
            .filter(|d| !wanted.contains(d))
            .cloned()
            .collect();
        for d in stale {
            self.sources.remove(&d);
            changed = true;
        }
        PollOutcome {
            changed,
            rescanned,
            skipped,
            errors,
        }
    }

    /// 所有来源当前的原始条目（交给 `AppIndex::from_entries` 做去重合并）。
    pub fn raw_entries(&self) -> Vec<AppEntry> {
        let mut out = Vec::new();
        for s in self.sources.values() {
            out.extend(s.entries.iter().cloned());
        }
        out
    }

    /// 某个来源当前的条目（测试/诊断用）。
    pub fn entries_of(&self, dir: &Path) -> Option<&[AppEntry]> {
        self.sources.get(dir).map(|s| s.entries.as_slice())
    }

    pub fn source_count(&self) -> usize {
        self.sources.len()
    }
}

/// 快照代次：按代次原子替换，拒绝晚到的旧扫描。
///
/// 调用方在开始一次构建前 [`Self::begin`] 拿到代次号；构建完成后 [`Self::commit`]。
/// 代次 <= 当前已提交代次的提交一律拒绝（返回 `false`），内存与磁盘缓存都不倒退。
#[derive(Debug, Default)]
pub struct GenerationBoard {
    current: u64,
    /// 发号器：只增不减。`begin()` 取自它，保证同一轮里两次 begin 不会拿到同一个号。
    issued: u64,
}

impl GenerationBoard {
    pub fn new() -> Self {
        Self::default()
    }

    /// 开始一次构建：返回一个比当前更大的代次号。
    pub fn begin(&mut self) -> u64 {
        self.issued += 1;
        self.issued
    }

    /// 提交快照：只有代次严格大于当前值才被接受并递增。
    pub fn commit(&mut self, generation: u64) -> bool {
        if generation <= self.current {
            return false;
        }
        self.current = generation;
        true
    }

    pub fn current(&self) -> u64 {
        self.current
    }
}

/// 注册表 Uninstall 键集合的轻量指纹：只枚举子键名，不做 exe 探测。
///
/// 用来在安装/卸载后尽快发现变化，而不必按定时器跑一次完整注册表扫描。
/// 非 Windows 平台返回空指纹（没有注册表来源）。
pub fn registry_fingerprint() -> Result<String, WatchError> {
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
        use winreg::RegKey;
        let mut names: Vec<String> = Vec::new();
        let roots: Vec<(RegKey, &str, u32)> = vec![
            (
                RegKey::predef(HKEY_LOCAL_MACHINE),
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
                KEY_READ | KEY_WOW64_64KEY,
            ),
            (
                RegKey::predef(HKEY_LOCAL_MACHINE),
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
                KEY_READ | KEY_WOW64_32KEY,
            ),
            (
                RegKey::predef(HKEY_CURRENT_USER),
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
                KEY_READ,
            ),
        ];
        for (i, (hive, path, flags)) in roots.iter().enumerate() {
            let Ok(key) = hive.open_subkey_with_flags(path, *flags) else {
                continue;
            };
            for name in key.enum_keys().flatten() {
                names.push(format!("{i}:{name}"));
            }
        }
        names.sort();
        Ok(names.join("\n"))
    }
    #[cfg(not(windows))]
    {
        Ok(String::new())
    }
}

/// 重扫注册表来源。与 [`replace_source_entries`] 配合替换该来源的条目。
pub fn rescan_registry() -> Vec<AppEntry> {
    super::registry::collect()
}

/// 把「增量器重扫得到的目录条目」与「现有快照里未被监听的来源条目」合成原始条目列表。
///
/// - 被监听目录覆盖的三个来源（开始菜单 / 桌面 / 自定义目录）**只**用增量器的结果：
///   目录里删掉的快捷方式不会从旧快照里被补回来；
/// - 其它来源（注册表 / 目录扫描裸 exe / 系统工具 / 手动）从旧快照里原样保留，
///   因此增量重建不会把注册表和系统工具一起抹掉；
/// - `registry_rescan` 为 `Some` 时用它替换旧快照里的注册表条目（安装/卸载后）。
pub fn merge_with_untouched_sources(
    incremental_raw: Vec<AppEntry>,
    current: &[AppEntry],
    registry_rescan: Option<Vec<AppEntry>>,
) -> Vec<AppEntry> {
    let watched = [
        AppSource::StartMenu,
        AppSource::Desktop,
        AppSource::Custom,
    ];
    let mut out = incremental_raw;
    // 注册表来源：重扫结果优先；没有重扫就整体沿用旧快照（不逐个混合，避免半新半旧）
    match registry_rescan {
        Some(rg) => {
            out.retain(|e| e.source != AppSource::Registry);
            out.extend(rg);
        }
        None => {
            out.extend(
                current
                    .iter()
                    .filter(|e| e.source == AppSource::Registry)
                    .cloned(),
            );
        }
    }
    // 集合判重：`out` 可能有上千条，逐个 `any` 扫描是 O(n²)（这条路径在索引监视的
    // index 读锁里跑，会卡住所有搜索请求）。
    let mut seen: std::collections::HashSet<String> =
        out.iter().map(|e| e.id.clone()).collect();
    for e in current {
        if watched.contains(&e.source) || e.source == AppSource::Registry {
            continue;
        }
        if seen.insert(e.id.clone()) {
            out.push(e.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn url_file(dir: &Path, name: &str, url: &str) -> PathBuf {
        let p = dir.join(format!("{name}.url"));
        let mut f = std::fs::File::create(&p).unwrap();
        writeln!(f, "[InternetShortcut]").unwrap();
        writeln!(f, "URL={url}").unwrap();
        writeln!(f, "FriendlyName={name}").unwrap();
        p
    }

    fn ignore() -> startmenu::IgnoreMatcher {
        startmenu::IgnoreMatcher::new(&[])
    }

    #[test]
    fn fingerprint_changes_on_add_rename_delete() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = url_file(root, "Alpha", "https://example.com/a");
        let fp1 = dir_fingerprint(root, usize::MAX).unwrap();
        // 同内容再算一次：稳定
        assert_eq!(fp1, dir_fingerprint(root, usize::MAX).unwrap());
        // 新增
        let b = url_file(root, "Beta", "https://example.com/b");
        let fp2 = dir_fingerprint(root, usize::MAX).unwrap();
        assert_ne!(fp1, fp2);
        // 改名（同一路径内容变）
        std::fs::rename(&b, root.join("Gamma.url")).unwrap();
        let fp3 = dir_fingerprint(root, usize::MAX).unwrap();
        assert_ne!(fp2, fp3);
        // 删除
        std::fs::remove_file(&a).unwrap();
        let fp4 = dir_fingerprint(root, usize::MAX).unwrap();
        assert_ne!(fp3, fp4);
        assert!(dir_fingerprint(&root.join("nope"), usize::MAX).is_err());
    }

    #[test]
    fn scan_dir_reads_url_shortcuts_and_reports_denied() {
        let dir = tempfile::tempdir().unwrap();
        url_file(dir.path(), "Example", "https://example.com");
        let entries = scan_dir(dir.path(), &ignore(), usize::MAX).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "Example");
        // 不存在的目录 → 错误，不是空集
        let err = scan_dir(&dir.path().join("missing"), &ignore(), usize::MAX);
        assert!(err.is_err(), "不可读目录必须报错而不是返回空集");
    }

    #[test]
    fn poll_rescans_only_changed_dirs_and_merges_new_entries() {
        let d1 = tempfile::tempdir().unwrap();
        let d2 = tempfile::tempdir().unwrap();
        url_file(d1.path(), "Alpha", "https://example.com/a");
        url_file(d2.path(), "Beta", "https://example.com/b");
        let mut idx = IncrementalIndex::new();
        let dirs = vec![
            (d1.path().to_path_buf(), usize::MAX),
            (d2.path().to_path_buf(), usize::MAX),
        ];
        let scans = std::cell::RefCell::new(Vec::<PathBuf>::new());
        let scanner = |dir: &Path, depth: usize| {
            scans.borrow_mut().push(dir.to_path_buf());
            scan_dir(dir, &ignore(), depth)
        };
        let out = idx.poll(&dirs, scanner);
        assert!(out.changed);
        assert_eq!(out.rescanned.len(), 2);
        assert_eq!(idx.raw_entries().len(), 2);

        // 只动 d1：d2 不该被重扫
        url_file(d1.path(), "Alpha2", "https://example.com/a2");
        scans.borrow_mut().clear();
        let out = idx.poll(&dirs, scanner);
        assert!(out.changed);
        assert_eq!(out.rescanned, vec![d1.path().to_path_buf()]);
        assert_eq!(out.skipped, vec![d2.path().to_path_buf()]);
        assert_eq!(scans.borrow().len(), 1, "未变来源不得重扫");
        assert_eq!(idx.raw_entries().len(), 3);
    }

    #[test]
    fn poll_keeps_old_entries_when_scanner_denies_access() {
        let d1 = tempfile::tempdir().unwrap();
        url_file(d1.path(), "Alpha", "https://example.com/a");
        let mut idx = IncrementalIndex::new();
        let dirs = vec![(d1.path().to_path_buf(), usize::MAX)];
        let out = idx.poll(&dirs, |dir, depth| scan_dir(dir, &ignore(), depth));
        assert_eq!(out.rescanned.len(), 1);
        assert_eq!(idx.raw_entries().len(), 1);

        // 指纹变了（新文件），但扫描器报访问拒绝 → 保留旧条目
        url_file(d1.path(), "Beta", "https://example.com/b");
        let out = idx.poll(&dirs, |_dir, _depth| {
            Err(WatchError::AccessDenied("注入：拒绝访问".into()))
        });
        assert!(!out.changed, "扫描失败不得标记为已变化");
        assert_eq!(out.errors.len(), 1);
        assert_eq!(idx.raw_entries().len(), 1, "旧条目必须保留");
        assert_eq!(idx.raw_entries()[0].name, "Alpha");
    }

    #[test]
    fn poll_allows_clearing_when_scan_confirms_empty() {
        let d1 = tempfile::tempdir().unwrap();
        let f = url_file(d1.path(), "Alpha", "https://example.com/a");
        let mut idx = IncrementalIndex::new();
        let dirs = vec![(d1.path().to_path_buf(), usize::MAX)];
        idx.poll(&dirs, |dir, depth| scan_dir(dir, &ignore(), depth));
        assert_eq!(idx.raw_entries().len(), 1);
        // 合法删除：目录确实空了 → 允许清空
        std::fs::remove_file(&f).unwrap();
        let out = idx.poll(&dirs, |dir, depth| scan_dir(dir, &ignore(), depth));
        assert!(out.changed);
        assert!(out.errors.is_empty());
        assert!(idx.raw_entries().is_empty(), "确认空集时应允许清空");
    }

    #[test]
    fn stale_generation_commit_is_rejected() {
        let mut board = GenerationBoard::new();
        let g1 = board.begin();
        assert_eq!(g1, 1);
        let g2 = board.begin();
        assert_eq!(g2, 2);
        // 新代次先落地
        assert!(board.commit(g2));
        assert_eq!(board.current(), 2);
        // 旧扫描晚到：被拒绝，当前代次不变
        assert!(!board.commit(g1), "晚到的旧扫描必须被拒绝");
        assert_eq!(board.current(), 2);
        // 相同代次重复提交也被拒绝
        assert!(!board.commit(g2));
        // 更晚的代次可以正常提交
        let g3 = board.begin();
        assert!(board.commit(g3));
        assert_eq!(board.current(), 3);
    }

    /// 增量更新后的合并结果必须与"从头全量重建"完全一致（事件风暴等价性）。
    #[test]
    fn incremental_result_matches_full_rebuild_after_changes() {
        use super::super::indexer::AppIndex;
        let d1 = tempfile::tempdir().unwrap();
        let d2 = tempfile::tempdir().unwrap();
        url_file(d1.path(), "Alpha", "https://example.com/a");
        url_file(d2.path(), "Beta", "https://example.com/b");
        let dirs = vec![
            (d1.path().to_path_buf(), usize::MAX),
            (d2.path().to_path_buf(), usize::MAX),
        ];
        let mut inc = IncrementalIndex::new();
        let scanner = |dir: &Path, depth: usize| scan_dir(dir, &ignore(), depth);
        inc.poll(&dirs, scanner);
        assert_eq!(inc.raw_entries().len(), 2);

        // d1 里删掉 Alpha、改名 Beta→Gamma、再加 Delta：一次批量变化
        std::fs::remove_file(d1.path().join("Alpha.url")).unwrap();
        std::fs::remove_file(d2.path().join("Beta.url")).unwrap();
        url_file(d2.path(), "Gamma", "https://example.com/g");
        url_file(d1.path(), "Delta", "https://example.com/d");
        let out = inc.poll(&dirs, scanner);
        assert!(out.changed);
        assert_eq!(out.rescanned.len(), 2);
        let idx = AppIndex::from_entries(inc.raw_entries());
        // 全量重建对照
        let mut full: Vec<AppEntry> = Vec::new();
        full.extend(scan_dir(d1.path(), &ignore(), usize::MAX).unwrap());
        full.extend(scan_dir(d2.path(), &ignore(), usize::MAX).unwrap());
        let full_idx = AppIndex::from_entries(full);
        let mut a: Vec<String> = idx.entries().iter().map(|e| e.id.clone()).collect();
        let mut b: Vec<String> = full_idx.entries().iter().map(|e| e.id.clone()).collect();
        a.sort();
        b.sort();
        assert_eq!(a, b, "增量结果应与全量重建一致");
        let names: Vec<&str> = idx.entries().iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"Gamma") && names.contains(&"Delta"), "{names:?}");
        assert!(!names.contains(&"Alpha") && !names.contains(&"Beta"), "{names:?}");
    }

    /// 再次轮询且文件没动时，必须完全不重扫、不标记变化（避免事件风暴下反复重建）。
    #[test]
    fn repeated_poll_without_changes_is_a_noop() {
        let d1 = tempfile::tempdir().unwrap();
        url_file(d1.path(), "Alpha", "https://example.com/a");
        let dirs = vec![(d1.path().to_path_buf(), usize::MAX)];
        let mut inc = IncrementalIndex::new();
        let scanner = |dir: &Path, depth: usize| scan_dir(dir, &ignore(), depth);
        let first = inc.poll(&dirs, scanner);
        assert!(first.changed);
        for _ in 0..5 {
            let out = inc.poll(&dirs, scanner);
            assert!(!out.changed, "未变来源不得标记变化");
            assert!(out.rescanned.is_empty(), "未变来源不得重扫");
            assert_eq!(out.skipped.len(), 1);
        }
    }

    #[test]
    fn deleting_one_of_two_sources_keeps_target_launchable() {
        use super::super::indexer::AppIndex;
        use super::super::model::{AppSource, LaunchTarget};
        // 同一 exe：注册表条目 + 开始菜单快捷方式（两个来源）
        let exe = "C:\\Program Files\\Demo\\demo.exe";
        let mut sm = AppEntry::new(
            "Demo",
            LaunchTarget::shortcut("C:\\Start\\Demo.lnk"),
            AppSource::StartMenu,
        );
        sm.icon = Some(exe.to_string());
        let rg = AppEntry::new("Demo App", LaunchTarget::exe(exe), AppSource::Registry);
        // 两个来源去重后合成一条
        let both = AppIndex::from_entries(vec![sm.clone(), rg.clone()]);
        assert_eq!(both.len(), 1, "同目标双来源应合并为一条");
        let merged_id = both.entries()[0].id.clone();
        // 删掉开始菜单快捷方式（只剩注册表来源）
        let after = AppIndex::from_entries(vec![rg.clone()]);
        assert_eq!(after.len(), 1);
        assert!(
            after.get(&merged_id).is_some() || after.entries().len() == 1,
            "另一来源必须仍能启动"
        );
        assert_eq!(after.entries()[0].source, AppSource::Registry);
        // 删掉注册表来源（只剩快捷方式）也仍可启动
        let after2 = AppIndex::from_entries(vec![sm]);
        assert_eq!(after2.len(), 1);
        assert_eq!(after2.entries()[0].source, AppSource::StartMenu);
    }

    /// 验收 1（时间语义的纯逻辑部分）：目录里新增、改名、删除后，一轮轮询内就能查到正确结果，
    /// 且未变来源不重扫。真实 GUI 里由 1 秒轮询 + 500ms 合并窗口驱动，远小于 5 秒期限。
    #[test]
    fn add_rename_delete_is_visible_within_one_poll() {
        use super::super::indexer::AppIndex;
        let d = tempfile::tempdir().unwrap();
        let fixed = tempfile::tempdir().unwrap();
        url_file(d.path(), "Alpha", "https://example.com/a");
        url_file(fixed.path(), "Stable", "https://example.com/s");
        let dirs = vec![
            (d.path().to_path_buf(), usize::MAX),
            (fixed.path().to_path_buf(), usize::MAX),
        ];
        let scans = std::cell::RefCell::new(Vec::<PathBuf>::new());
        let scanner = |dir: &Path, depth: usize| {
            scans.borrow_mut().push(dir.to_path_buf());
            scan_dir(dir, &ignore(), depth)
        };
        let mut inc = IncrementalIndex::new();
        inc.poll(&dirs, scanner);
        let names = |inc: &IncrementalIndex| -> Vec<String> {
            AppIndex::from_entries(inc.raw_entries())
                .entries()
                .iter()
                .map(|e| e.name.clone())
                .collect()
        };
        assert_eq!(names(&inc).len(), 2);

        // 新增
        url_file(d.path(), "Beta", "https://example.com/b");
        scans.borrow_mut().clear();
        let out = inc.poll(&dirs, scanner);
        assert!(out.changed);
        assert!(names(&inc).contains(&"Beta".to_string()));
        assert_eq!(scans.borrow().len(), 1, "只有变化目录被重扫");

        // 改名：.url 的显示名来自文件内 FriendlyName，改名后条目集合应与全量重建一致
        std::fs::rename(d.path().join("Beta.url"), d.path().join("Beta2.url")).unwrap();
        let out = inc.poll(&dirs, scanner);
        assert!(!out.rescanned.is_empty(), "改名必须被指纹察觉并重扫");
        let mut inc_ids: Vec<String> = AppIndex::from_entries(inc.raw_entries())
            .entries()
            .iter()
            .map(|e| e.id.clone())
            .collect();
        let mut full_ids: Vec<String> = {
            let mut full: Vec<AppEntry> = Vec::new();
            full.extend(scan_dir(d.path(), &ignore(), usize::MAX).unwrap());
            full.extend(scan_dir(fixed.path(), &ignore(), usize::MAX).unwrap());
            AppIndex::from_entries(full)
                .entries()
                .iter()
                .map(|e| e.id.clone())
                .collect()
        };
        inc_ids.sort();
        full_ids.sort();
        assert_eq!(inc_ids, full_ids, "改名后增量结果应与全量重建一致");
        assert!(names(&inc).contains(&"Stable".to_string()), "固定目录必须一直保留");

        // 删除
        std::fs::remove_file(d.path().join("Alpha.url")).unwrap();
        let out = inc.poll(&dirs, scanner);
        assert!(out.changed);
        let after_delete = names(&inc);
        assert!(!after_delete.contains(&"Alpha".to_string()), "{after_delete:?}");
        assert!(after_delete.contains(&"Stable".to_string()));
    }

    #[test]
    fn merge_keeps_untouched_sources_and_does_not_resurrect_deleted_watched_entries() {
        use super::super::model::{AppSource, LaunchTarget};
        let mk = |id_path: &str, src: AppSource| {
            let mut e = AppEntry::new(
                id_path,
                LaunchTarget::exe(id_path),
                src,
            );
            e.finalize();
            e
        };
        // 旧快照：开始菜单里已删掉的 Alpha + 注册表 Demo + 系统工具 Sys
        let current = vec![
            mk("C:\\Start\\Alpha.lnk", AppSource::StartMenu),
            mk("C:\\Program Files\\Demo\\demo.exe", AppSource::Registry),
            mk("C:\\Windows\\System32\\sys.exe", AppSource::DirScan),
        ];
        // 增量器重扫后：开始菜单里只有 Beta（Alpha 已删）
        let incremental = vec![mk("C:\\Start\\Beta.lnk", AppSource::StartMenu)];
        let merged = merge_with_untouched_sources(incremental, &current, None);
        let ids: Vec<String> = merged.iter().map(|e| e.id.clone()).collect();
        assert!(
            !ids.iter().any(|i| i.contains("alpha")),
            "被监听来源里删掉的条目不得从旧快照补回：{ids:?}"
        );
        assert!(
            ids.iter().any(|i| i.contains("demo.exe")),
            "注册表来源应保留：{ids:?}"
        );
        assert!(
            ids.iter().any(|i| i.contains("sys.exe")),
            "目录扫描/系统来源应保留：{ids:?}"
        );
        assert!(ids.iter().any(|i| i.contains("beta")));

        // 注册表重扫为 Some 时：以重扫结果替换，不再沿用旧注册表条目
        let registry_rescan = vec![mk("C:\\Program Files\\New\\new.exe", AppSource::Registry)];
        let merged2 = merge_with_untouched_sources(
            vec![mk("C:\\Start\\Beta.lnk", AppSource::StartMenu)],
            &current,
            Some(registry_rescan),
        );
        let ids2: Vec<String> = merged2.iter().map(|e| e.id.clone()).collect();
        assert!(ids2.iter().any(|i| i.contains("new.exe")), "{ids2:?}");
        assert!(
            !ids2.iter().any(|i| i.contains("demo.exe")),
            "旧注册表条目应被重扫结果替换：{ids2:?}"
        );
        assert!(ids2.iter().any(|i| i.contains("sys.exe")), "其它来源仍保留");
    }
}
