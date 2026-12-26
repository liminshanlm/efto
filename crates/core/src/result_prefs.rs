//! 关键词绑定与结果管理：精确别名、固定首选、隐藏目标。
//!
//! 目标（`docs/specs/2026-12-26-result-preferences.md`）：
//! - **不修改源清单**：只记"用户对这个稳定 ID 的偏好"。
//! - 三件事：
//!   1. **精确别名**（`exact`）：把某个精确词绑定到目标稳定 ID（`wx` → 微信）。
//!   2. **固定首选**（`pinned`）：把某个查询的首选固定到目标（优先于习惯学习）。
//!   3. **隐藏**（`hidden`）：隐藏目标（搜索不出，可在设置页恢复）。
//! - **按稳定 ID 存储**：目标用 `SearchHit.id`（应用是 `app:<hash>`、插件命令是 `plugin:<id>:<cmd>`）。
//! - **只做精确词绑定**（不做前缀扩展，spec 开放问题的默认方案）。
//!
//! 判定顺序（spec 行为约定 2）：现有特殊入口判定先跑；普通查询再应用
//! **隐藏 → 精确别名 → 显式固定 → 习惯学习 → 基础排序**。
//! **绑定不自动执行**（只影响排序与存在性，不触发任何动作）。

use serde::{Deserialize, Serialize};

use crate::search::{SearchHit};
use crate::ItemKind;

/// 一次精确别名绑定：`query` 精确命中时把目标抬到该组首位。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alias {
    /// 绑定词（精确比较，规范化后小写）
    pub word: String,
    /// 目标稳定 ID（`SearchHit.id`）
    pub target: String,
    /// 展示名（仅用于设置页列出；不影响判定）
    #[serde(default)]
    pub title: String,
}

/// 固定首选：某个查询的首选固定到目标（优先于学习）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    pub query: String,
    pub target: String,
    #[serde(default)]
    pub title: String,
}

/// 用户偏好：别名 / 固定 / 隐藏。按稳定 ID 存，不改源清单。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultPrefs {
    #[serde(default)]
    pub aliases: Vec<Alias>,
    #[serde(default)]
    pub pins: Vec<Pin>,
    /// 隐藏的稳定 ID 列表
    #[serde(default)]
    pub hidden: Vec<String>,
}

/// 设置偏好时的拒绝原因（每一种都要明确报错，不静默丢弃）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrefError {
    /// 空绑定词 / 空目标
    Empty(&'static str),
    /// 重复绑定（同一个词已经有绑定；先解除再加）
    DuplicateWord(String),
    /// 同一个查询已有固定首选
    DuplicatePin(String),
    /// 目标已被隐藏（隐藏与绑定互斥，避免"绑了却搜不出"）
    HiddenTarget(String),
    /// 该词是保留命令 / 特殊入口（`>`、`calc`、时间戳前缀等）—— 不能抢它们的入口
    ReservedWord(String),
    /// 目标不存在于当前结果集
    UnknownTarget(String),
}

impl PrefError {
    pub fn message(&self) -> String {
        match self {
            PrefError::Empty(what) => format!("{what}不能为空"),
            PrefError::DuplicateWord(w) => format!("绑定词 {w} 已经绑定过目标，请先解除"),
            PrefError::DuplicatePin(q) => format!("查询 {q} 已经有固定首选，请先解除"),
            PrefError::HiddenTarget(t) => format!("目标 {t} 已隐藏，请先取消隐藏"),
            PrefError::ReservedWord(w) => format!("词 {w:?} 是保留命令或特殊入口，不能绑定"),
            PrefError::UnknownTarget(t) => format!("目标不存在: {t}"),
        }
    }
}

/// 规范化绑定词：trim + 小写；空返回 None。
pub fn normalize_word(raw: &str) -> Option<String> {
    let w = raw.trim().to_lowercase();
    if w.is_empty() {
        None
    } else {
        Some(w)
    }
}

/// 保留词 / 特殊入口：这些词不能作为绑定词（会抢掉命令、计算器、时间戳等入口）。
///
/// 判据与各处入口**同一口径**：
/// - 以 `>` 开头（搜索框命令）
/// - 以 `ms-settings:` / `x-apple.systempreferences:` 开头（系统设置入口）
/// - 能算出结果的表达式（`crate::search::calc::calc_hit` 命中）
/// - 能解析成时间 / 时间戳（`clock_hits` / `time_hits_at` 命中）
pub fn is_reserved_word(word: &str) -> bool {
    let w = word.trim();
    if w.is_empty() {
        return true;
    }
    if w.starts_with('>') {
        return true;
    }
    // `ms-settings:` 只在 Windows 编译（`win_settings` 模块级 cfg），其他平台它
    // 不是入口，也就不该算保留词；macOS 的 `x-apple.systempreferences:` 模块跨平台编译。
    #[cfg(windows)]
    if w.starts_with(crate::search::win_settings::PREFIX) {
        return true;
    }
    if w.starts_with(crate::search::sys_settings::PREFIX) {
        return true;
    }
    if crate::search::calc::calc_hit(w).is_some() {
        return true;
    }
    let now = chrono::Local::now();
    if !crate::search::clock::clock_hits(w, now).is_empty() {
        return true;
    }
    if !crate::search::timestamp::time_hits_at(w, now).is_empty() {
        return true;
    }
    false
}

/// 目标是否可按稳定 ID 定位（应用 / 插件命令 / 动作；文件与外部目标不参与绑定）。
pub fn is_bindable_kind(kind: ItemKind) -> bool {
    matches!(
        kind,
        ItemKind::App | ItemKind::Plugin | ItemKind::Action | ItemKind::Snippet
    )
}

impl ResultPrefs {
    /// 设置精确别名。拒绝：空值、重复绑定、隐藏目标、保留词、非绑定类型。
    pub fn add_alias(
        &mut self,
        word: &str,
        target: &SearchHit,
    ) -> Result<(), PrefError> {
        let w = normalize_word(word).ok_or(PrefError::Empty("绑定词"))?;
        if target.id.trim().is_empty() {
            return Err(PrefError::Empty("目标"));
        }
        if !is_bindable_kind(target.kind) {
            return Err(PrefError::UnknownTarget(format!(
                "{}（只有应用 / 插件命令 / 动作 / 片段可绑定）",
                target.id
            )));
        }
        if is_reserved_word(&w) {
            return Err(PrefError::ReservedWord(w));
        }
        if self.hidden.iter().any(|h| h == &target.id) {
            return Err(PrefError::HiddenTarget(target.id.clone()));
        }
        if self.aliases.iter().any(|a| a.word == w) {
            return Err(PrefError::DuplicateWord(w));
        }
        self.aliases.push(Alias {
            word: w,
            target: target.id.clone(),
            title: target.title.clone(),
        });
        Ok(())
    }

    /// 设置固定首选。拒绝：空查询、重复固定、隐藏目标、保留词。
    pub fn add_pin(&mut self, query: &str, target: &SearchHit) -> Result<(), PrefError> {
        let q = normalize_word(query).ok_or(PrefError::Empty("查询"))?;
        if target.id.trim().is_empty() {
            return Err(PrefError::Empty("目标"));
        }
        if !is_bindable_kind(target.kind) {
            return Err(PrefError::UnknownTarget(target.id.clone()));
        }
        if is_reserved_word(&q) {
            return Err(PrefError::ReservedWord(q));
        }
        if self.hidden.iter().any(|h| h == &target.id) {
            return Err(PrefError::HiddenTarget(target.id.clone()));
        }
        if self.pins.iter().any(|p| p.query == q) {
            return Err(PrefError::DuplicatePin(q));
        }
        self.pins.push(Pin {
            query: q,
            target: target.id.clone(),
            title: target.title.clone(),
        });
        Ok(())
    }

    /// 隐藏一个目标。幂等（已隐藏返回 false）。
    pub fn hide(&mut self, target_id: &str) -> bool {
        let id = target_id.trim();
        if id.is_empty() || self.hidden.iter().any(|h| h == id) {
            return false;
        }
        // 隐藏与绑定互斥：把指向它的别名/固定一并移除（否则会出现"绑了却搜不出"）
        self.aliases.retain(|a| a.target != id);
        self.pins.retain(|p| p.target != id);
        self.hidden.push(id.to_string());
        true
    }

    /// 取消隐藏（设置页恢复）。
    pub fn unhide(&mut self, target_id: &str) -> bool {
        let before = self.hidden.len();
        self.hidden.retain(|h| h != target_id.trim());
        self.hidden.len() != before
    }

    /// 解除某个词的别名绑定。
    pub fn remove_alias(&mut self, word: &str) -> bool {
        let w = normalize_word(word).unwrap_or_default();
        let before = self.aliases.len();
        self.aliases.retain(|a| a.word != w);
        self.aliases.len() != before
    }

    /// 解除某个查询的固定首选。
    pub fn remove_pin(&mut self, query: &str) -> bool {
        let q = normalize_word(query).unwrap_or_default();
        let before = self.pins.len();
        self.pins.retain(|p| p.query != q);
        self.pins.len() != before
    }

    /// 某个词绑定的目标 id。
    pub fn alias_target(&self, word: &str) -> Option<&str> {
        let w = normalize_word(word)?;
        self.aliases
            .iter()
            .find(|a| a.word == w)
            .map(|a| a.target.as_str())
    }

    /// 某个查询固定的目标 id。
    pub fn pin_target(&self, query: &str) -> Option<&str> {
        let q = normalize_word(query)?;
        self.pins.iter().find(|p| p.query == q).map(|p| p.target.as_str())
    }

    pub fn is_hidden(&self, target_id: &str) -> bool {
        self.hidden.iter().any(|h| h == target_id)
    }

    pub fn is_empty(&self) -> bool {
        self.aliases.is_empty() && self.pins.is_empty() && self.hidden.is_empty()
    }

    /// 载入；文件不存在或解析失败返回默认（不阻断启动）。
    pub fn load(path: &std::path::Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str::<ResultPrefs>(&t).ok())
            .unwrap_or_default()
    }

    /// 落盘（原子替换）。
    pub fn save_to(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text.as_bytes()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }
}

/// 应用用户偏好（在**特殊入口判定之后**、习惯学习**之前**跑）：**隐藏 → 精确别名**。
///
/// - 隐藏：把目标从结果里去掉（它们不会出现在任何查询里）。
/// - 别名：`query` 精确等于某个别名时，把该目标移到它所在 `reason` 组的最前槽位
///   （与习惯学习同样**只交换 App/Plugin 行自己的槽位**，不动文件/时间/计算行）。
///
/// **显式固定不在这里做** —— 它在习惯学习**之后**跑（[`apply_pin`]），
/// 否则学习会把固定到组首的行换走（实测会：`pin_outranks_query_learning_in_search`）。
pub fn apply_prefs(
    hits: Vec<SearchHit>,
    query: &str,
    prefs: &ResultPrefs,
) -> Vec<SearchHit> {
    if prefs.is_empty() {
        return hits;
    }
    // 1) 隐藏：直接移除
    let mut out: Vec<SearchHit> = hits
        .into_iter()
        .filter(|h| !prefs.is_hidden(&h.id))
        .collect();
    if out.is_empty() {
        return out;
    }
    let Some(q) = normalize_word(query) else {
        return out;
    };
    // 2) 精确别名：找到目标行并抬到同 reason 组的最前
    let Some(target_id) = prefs.alias_target(&q) else {
        return out;
    };
    raise_to_group_head(&mut out, target_id);
    out
}

/// 只做**精确别名**的抬升（隐藏已在 [`apply_prefs`] 里做过）。
///
/// 单独暴露的原因是判定顺序：`隐藏 → 精确别名 → 显式固定 → 习惯学习 → 基础排序` 里
/// 别名在习惯学习**之前**，但学习会把别名抬到组首的行换走（与固定同一个坑）。
/// 所以宿主在习惯学习**之后**再调一次 [`apply_alias`]，把别名目标抬回组首，
/// 再由 [`apply_pin`] 抬固定目标 —— 最终优先级仍是 `固定 > 别名 > 学习`。
pub fn apply_alias(
    hits: Vec<SearchHit>,
    query: &str,
    prefs: &ResultPrefs,
) -> Vec<SearchHit> {
    let Some(q) = normalize_word(query) else {
        return hits;
    };
    let Some(target_id) = prefs.alias_target(&q) else {
        return hits;
    };
    let mut out = hits;
    raise_to_group_head(&mut out, target_id);
    out
}

/// 结果顺序的**完整应用链**（GUI 与 CLI 共用一份，保证两通道同口径）：
/// `隐藏 → 别名 → 习惯学习 → 别名（压过学习）→ 固定`。
///
/// 别名在学习之前抬过一次（判定顺序要求），学习会把它换走（与固定同一个坑），
/// 所以学习之后再抬一次别名，最后由 [`apply_pin`] 抬固定 ——
/// 最终优先级仍是 `固定 > 别名 > 学习 > 基础排序`。
pub fn apply_user_preferences(
    hits: Vec<SearchHit>,
    query: &str,
    prefs: &ResultPrefs,
    learning: Option<&crate::query_learning::QueryLearning>,
    now_ts: i64,
) -> Vec<SearchHit> {
    let hits = apply_prefs(hits, query, prefs);
    let hits = match learning {
        Some(l) if !query.trim().is_empty() => {
            crate::search::service::apply_query_learning(hits, query, Some(l), now_ts)
        }
        _ => hits,
    };
    let hits = apply_alias(hits, query, prefs);
    apply_pin(hits, query, prefs)
}

/// 显式固定首选：**在习惯学习之后**跑，把固定目标抬回它所在 `reason` 组的最前槽位。
///
/// 这样「固定 > 学习」是绝对的：学习怎么排都会被固定再抬一次。
pub fn apply_pin(
    hits: Vec<SearchHit>,
    query: &str,
    prefs: &ResultPrefs,
) -> Vec<SearchHit> {
    let Some(q) = normalize_word(query) else {
        return hits;
    };
    let Some(target_id) = prefs.pin_target(&q) else {
        return hits;
    };
    let mut out = hits;
    raise_to_group_head(&mut out, target_id);
    out
}

/// 把 `target_id` 那一行换到它所在 `reason` 组（同 `kind`）的第一个槽位。
///
/// 只交换槽位，不改变其它行的相对顺序；找不到 / 已在首位 / 组内只有一行时什么都不做。
fn raise_to_group_head(out: &mut Vec<SearchHit>, target_id: &str) {
    let Some(pos) = out.iter().position(|h| h.id == target_id) else {
        // 目标不在结果集里（已卸载 / 查询不匹配）：什么都不做（不按同名改绑）
        return;
    };
    let reason = out[pos].reason.clone();
    let kind = out[pos].kind;
    // 只在该行自己的 reason 组（同类行）里前置：与习惯学习的槽位边界同口径
    let slots: Vec<usize> = out
        .iter()
        .enumerate()
        .filter(|(_, h)| h.reason == reason && h.kind == kind)
        .map(|(i, _)| i)
        .collect();
    if slots.len() < 2 {
        return;
    }
    let first_slot = slots[0];
    if first_slot == pos {
        return;
    }
    // 把它换到组内第一个槽位（槽位互换，其它行顺序不变）
    let target_hit = out[pos].clone();
    let first_hit = out[first_slot].clone();
    out[first_slot] = target_hit;
    out[pos] = first_hit;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    use crate::search::HitPayload;

    fn app_hit(id: &str, title: &str, score: f32, reason: &str) -> SearchHit {
        let mut h = SearchHit::new(
            ItemKind::App,
            id,
            title,
            0.0,
            HitPayload::Open {
                path: format!("C:/a/{title}.exe"),
            },
        );
        h.score = score;
        h.reason = reason.to_string();
        h
    }

    fn sample_prefs() -> ResultPrefs {
        ResultPrefs::default()
    }

    #[test]
    fn alias_binds_exact_word_and_records_stable_id() {
        let mut p = sample_prefs();
        let target = app_hit("app:aaa", "微信", 10.0, "subsequence");
        p.add_alias("wx", &target).unwrap();
        assert_eq!(p.alias_target("wx"), Some("app:aaa"));
        assert_eq!(p.alias_target("WX"), Some("app:aaa"), "绑定词大小写不敏感");
        assert_eq!(p.alias_target("wx "), Some("app:aaa"), "两端空白忽略");
        assert_eq!(p.alias_target("w"), None, "不做前缀扩展（只精确词）");
        assert_eq!(p.alias_target("wxx"), None);
        // 解除后恢复
        assert!(p.remove_alias("wx"));
        assert!(!p.remove_alias("wx"));
        assert_eq!(p.alias_target("wx"), None);
    }

    #[test]
    fn rejects_empty_duplicate_reserved_and_hidden_targets() {
        let mut p = sample_prefs();
        let target = app_hit("app:aaa", "微信", 10.0, "subsequence");
        // 空绑定词 / 空目标
        assert!(matches!(p.add_alias("   ", &target).unwrap_err(), PrefError::Empty(_)));
        let blank = app_hit("   ", "x", 1.0, "exact");
        assert!(matches!(p.add_alias("wx", &blank).unwrap_err(), PrefError::Empty(_)));
        // 重复绑定
        p.add_alias("wx", &target).unwrap();
        let e = p.add_alias("wx", &target).unwrap_err();
        assert!(matches!(e, PrefError::DuplicateWord(_)), "{e:?}");
        assert!(e.message().contains("已经绑定"), "{}", e.message());
        // 保留词：命令前缀、计算式、时间词
        // 注意：`1700000000` 这类纯数字**不是**时间入口（timestamp 模块刻意不劫持它），
        // 因此它不算保留词；这里列的是真正会抢占入口的写法。
        for bad in [
            ">",
            "> ls",
            "1+1",
            "date",
            "now",
            "2026-11-16",
            "x-apple.systempreferences:com.apple.preference.general",
        ] {
            let e = match p.add_alias(bad, &target) {
                Ok(()) => panic!("保留词 {bad:?} 竟然允许绑定"),
                Err(e) => e,
            };
            assert!(matches!(e, PrefError::ReservedWord(_)), "{bad}: {e:?}");
        }
        // `ms-settings:` 是 Windows 专有入口：只有 Windows 才算保留词（没有入口的平台不该
        // 被当成入口挡掉合法绑定词）。
        #[cfg(windows)]
        {
            let e = p.add_alias("ms-settings:display", &target).unwrap_err();
            assert!(matches!(e, PrefError::ReservedWord(_)), "{e:?}");
        }
        // 隐藏目标不能绑定
        p.hide("app:aaa");
        let e = p.add_alias("wx2", &target).unwrap_err();
        assert!(matches!(e, PrefError::HiddenTarget(_)), "{e:?}");
        // 非绑定类型（文件行）拒绝
        let file_hit = SearchHit::new(
            ItemKind::File,
            "file:abc",
            "a.txt",
            0.0,
            HitPayload::Open {
                path: "C:/a/a.txt".into(),
            },
        );
        assert!(matches!(
            p.add_alias("aa", &file_hit).unwrap_err(),
            PrefError::UnknownTarget(_)
        ));
    }

    #[test]
    fn pin_rejects_duplicates_and_reserved_words() {
        let mut p = sample_prefs();
        let a = app_hit("app:aaa", "微信", 10.0, "subsequence");
        let b = app_hit("app:bbb", "文档", 10.0, "subsequence");
        p.add_pin("wx", &a).unwrap();
        let e = p.add_pin("wx", &b).unwrap_err();
        assert!(matches!(e, PrefError::DuplicatePin(_)), "{e:?}");
        // 换目标要先解除
        assert!(p.remove_pin("wx"));
        p.add_pin("wx", &b).unwrap();
        assert_eq!(p.pin_target("wx"), Some("app:bbb"));
        assert!(matches!(
            p.add_pin("1+1", &a).unwrap_err(),
            PrefError::ReservedWord(_)
        ));
        assert!(matches!(p.add_pin("", &a).unwrap_err(), PrefError::Empty(_)));
    }

    #[test]
    fn hide_removes_bindings_and_unhide_restores() {
        let mut p = sample_prefs();
        let a = app_hit("app:aaa", "微信", 10.0, "subsequence");
        p.add_alias("wx", &a).unwrap();
        p.add_pin("w", &a).unwrap();
        assert!(p.hide("app:aaa"));
        assert!(!p.hide("app:aaa"), "重复隐藏幂等");
        // 隐藏与绑定互斥：指向它的绑定被清除
        assert_eq!(p.alias_target("wx"), None);
        assert_eq!(p.pin_target("w"), None);
        assert!(p.is_hidden("app:aaa"));
        // 取消隐藏（可从设置页恢复）
        assert!(p.unhide("app:aaa"));
        assert!(!p.unhide("app:aaa"));
        assert!(!p.is_hidden("app:aaa"));
    }

    #[test]
    fn apply_hides_targets_and_raises_alias_to_group_head() {
        let mut p = sample_prefs();
        let target = app_hit("app:aaa", "微信", 10.0, "subsequence");
        p.add_alias("wx", &target).unwrap();
        let hits = vec![
            app_hit("app:bbb", "文档", 20.0, "subsequence"),
            target.clone(),
            app_hit("app:ccc", "无界", 5.0, "subsequence"),
        ];
        let out = apply_prefs(hits.clone(), "wx", &p);
        assert_eq!(out[0].id, "app:aaa", "精确别名把目标抬到组首: {:?}", out.iter().map(|h| &h.id).collect::<Vec<_>>());
        // 其它行仍在（只交换槽位）
        assert_eq!(out.len(), 3);
        assert!(out.iter().any(|h| h.id == "app:bbb"));
        // 非绑定查询：原样返回（顺序不变）
        let same = apply_prefs(hits.clone(), "wd", &p);
        assert_eq!(same.iter().map(|h| h.id.clone()).collect::<Vec<_>>(), vec!["app:bbb", "app:aaa", "app:ccc"]);
    }

    #[test]
    fn hide_filters_out_everywhere() {
        let mut p = sample_prefs();
        p.hide("app:bbb");
        let hits = vec![
            app_hit("app:aaa", "微信", 10.0, "subsequence"),
            app_hit("app:bbb", "文档", 20.0, "subsequence"),
        ];
        let out = apply_prefs(hits, "doc", &p);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, "app:aaa");
        // 取消隐藏后又能搜到
        p.unhide("app:bbb");
        let hits2 = vec![
            app_hit("app:aaa", "微信", 10.0, "subsequence"),
            app_hit("app:bbb", "文档", 20.0, "subsequence"),
        ];
        assert_eq!(apply_prefs(hits2, "doc", &p).len(), 2);
    }

    #[test]
    fn pin_wins_over_alias_and_target_absent_is_noop() {
        let mut p = sample_prefs();
        let a = app_hit("app:aaa", "微信", 10.0, "subsequence");
        let b = app_hit("app:bbb", "文档", 10.0, "subsequence");
        p.add_alias("wx", &a).unwrap();
        p.add_pin("wx", &b).unwrap();
        let hits = vec![a.clone(), b.clone()];
        // 完整顺序：apply_prefs（隐藏+别名）→ 学习 → apply_pin（固定）
        let out = apply_pin(apply_prefs(hits.clone(), "wx", &p), "wx", &p);
        assert_eq!(out[0].id, "app:bbb", "显式固定优先于别名");
        // 即使学习把 a 计了高次，固定仍在组首（apply_pin 在学习之后跑）
        let mut learned = hits.clone();
        learned.reverse(); // 模拟学习把 a 排到 b 前面
        let out2 = apply_pin(learned, "wx", &p);
        assert_eq!(out2[0].id, "app:bbb", "固定必须压过学习");
        // 目标不在结果集：不报错、顺序不变（不按同名自动改绑）
        let mut p2 = sample_prefs();
        p2.add_alias("wx", &app_hit("app:zzz", "不存在", 1.0, "exact")).unwrap();
        let hits2 = vec![a.clone(), b.clone()];
        let out3 = apply_prefs(hits2, "wx", &p2);
        assert_eq!(out3[0].id, "app:aaa");
        assert_eq!(out3.len(), 2);
    }

    #[test]
    fn file_and_time_rows_keep_their_slots() {
        let mut p = sample_prefs();
        let target = app_hit("app:aaa", "微信", 10.0, "subsequence");
        p.add_alias("wx", &target).unwrap();
        let mut calc = SearchHit::new(
            ItemKind::Calc,
            "calc:1",
            "1+1 = 2",
            0.0,
            HitPayload::CopyText {
                text: "2".into(),
                echo: serde_json::json!({}),
            },
        );
        calc.reason = "calc".into();
        let hits = vec![
            app_hit("app:bbb", "文档", 20.0, "subsequence"),
            calc.clone(),
            target.clone(),
        ];
        let out = apply_prefs(hits, "wx", &p);
        // 计算行仍在原槽位（索引 1），不被换走
        assert_eq!(out[1].kind, ItemKind::Calc);
        assert_eq!(out[1].id, "calc:1");
        // App 组里目标被抬到 App 行的第一个槽位（索引 0）
        assert_eq!(out[0].id, "app:aaa");
        assert_eq!(out[2].id, "app:bbb");
    }

    #[test]
    fn prefs_roundtrip_through_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("result-prefs.json");
        let mut p = sample_prefs();
        let a = app_hit("app:aaa", "微信", 10.0, "subsequence");
        p.add_alias("wx", &a).unwrap();
        p.add_pin("w", &a).unwrap();
        p.hide("app:bbb");
        p.save_to(&path).unwrap();
        let loaded = ResultPrefs::load(&path);
        assert_eq!(loaded, p);
        // 解析失败退化成空（不阻断启动）
        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(ResultPrefs::load(&path), ResultPrefs::default());
        // 不存在的文件同理
        assert_eq!(
            ResultPrefs::load(&dir.path().join("nope.json")),
            ResultPrefs::default()
        );
        // 空偏好是空（快路径）
        assert!(ResultPrefs::default().is_empty());
    }

    #[test]
    fn aliases_are_normalized_on_store() {
        let mut p = sample_prefs();
        let a = app_hit("app:aaa", "微信", 10.0, "subsequence");
        p.add_alias("  WX  ", &a).unwrap();
        assert_eq!(p.aliases[0].word, "wx");
        // 映射键也用规范化后的形式
        let mut keys: BTreeMap<String, String> = BTreeMap::new();
        keys.insert(p.aliases[0].word.clone(), p.aliases[0].target.clone());
        assert_eq!(keys.get("wx"), Some(&"app:aaa".to_string()));
    }

    /// 别名要在**习惯学习之后**再抬一次：学习会把别名目标换走（与固定同一个坑）。
    /// 完整链的结果必须是 `固定 > 别名 > 学习`。
    #[test]
    fn alias_still_wins_over_learning_and_pin_wins_over_alias() {
        use crate::query_learning::QueryLearning;

        let a = app_hit("app:aaa", "微信", 10.0, "subsequence");
        let b = app_hit("app:bbb", "文档", 10.0, "subsequence");
        let hits = vec![a.clone(), b.clone()];

        let mut prefs = ResultPrefs::default();
        prefs.add_alias("wx", &b).unwrap();
        // 学习把 a 计了 5 次（会把 a 排到 b 前面）
        let mut learning = QueryLearning::default();
        for i in 0..5 {
            learning.record_success("wx", &a.id, 1_700_000_000 + i);
        }
        let out = apply_user_preferences(hits.clone(), "wx", &prefs, Some(&learning), 1_700_000_100);
        assert_eq!(out[0].id, "app:bbb", "别名必须压过习惯学习: {:?}", out.iter().map(|h| &h.id).collect::<Vec<_>>());

        // 再固定 a：固定 > 别名
        prefs.add_pin("wx", &a).unwrap();
        let out2 = apply_user_preferences(hits.clone(), "wx", &prefs, Some(&learning), 1_700_000_100);
        assert_eq!(out2[0].id, "app:aaa", "固定必须压过别名");

        // 学习关掉时别名照常生效（不需要学习参与）
        let out3 = apply_user_preferences(vec![a.clone(), b.clone()], "wx", &prefs, None, 0);
        assert_eq!(out3[0].id, "app:aaa");
    }
}
