//! 本地查询习惯学习：`~/.efto/query_learning.json`。
//!
//! 只记「规范化后的短查询词（去首尾空格、转小写后 1–16 位字母数字）→ 目标 id → 成功时间戳」。
//! 不存命令、路径、插件参数与失败记录；只用于在同词同匹配等级内重排已有应用候选。
//! 默认关闭（设置 `query_learning_enabled`），关闭时既不读也不写。

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::fsutil;
use crate::usage::DAY_SECONDS;

/// 最多保留的词数；超出时淘汰最久未用（按 `last_ts`）的词。
pub const MAX_WORDS: usize = 500;
/// 计数窗口：30 天。31 天后自然归零，恢复基础排序。
pub const WINDOW_SECS: i64 = 30 * DAY_SECONDS;
/// 单个「词 + 目标」最多保留的成功时间戳条数，避免文件无界增长。
pub const MAX_STAMPS_PER_TARGET: usize = 64;
/// 查询词最长长度（字符数）。
pub const MAX_WORD_LEN: usize = 16;

/// 把一个查询规范化为可学习的词；不合格返回 None。
///
/// 规则：去首尾空格、转小写，长度 1–16，且全部是字母/数字（Unicode `is_alphanumeric`，
/// 中文词如「微信」也算——它是本地启动器的常见输入）。带空格、标点、前缀、路径的输入
/// 一律不学，避免把命令与路径写进文件。
pub fn normalize_word(query: &str) -> Option<String> {
    let t = query.trim().to_lowercase();
    if t.is_empty() || t.chars().count() > MAX_WORD_LEN {
        return None;
    }
    if !t.chars().all(|c| c.is_alphanumeric()) {
        return None;
    }
    Some(t)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct TargetStat {
    /// 窗口内的成功时间戳（升序追加）。
    #[serde(default)]
    ts: Vec<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct WordEntry {
    /// 最近一次成功的时间，用于 LRU 淘汰。
    #[serde(default)]
    last_ts: i64,
    #[serde(default)]
    targets: BTreeMap<String, TargetStat>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct LearningFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    words: BTreeMap<String, WordEntry>,
}

/// 查询习惯存储。`load` 失败时退回空存储（原序）并打诊断日志。
#[derive(Debug, Clone, Default)]
pub struct QueryLearning {
    words: BTreeMap<String, WordEntry>,
}

impl QueryLearning {
    pub fn path() -> PathBuf {
        fsutil::data_root().join("query_learning.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    /// 从指定路径载入（测试用）。解析失败记诊断并回空，不影响搜索原序。
    pub fn load_from(path: &std::path::Path) -> Self {
        let Some(text) = fsutil::read_to_string_opt(path) else {
            return Self::default();
        };
        match serde_json::from_str::<LearningFile>(&text) {
            Ok(f) => Self { words: f.words },
            Err(e) => {
                tracing::warn!("query_learning.json 解析失败({e})，按无学习记录处理");
                Self::default()
            }
        }
    }

    pub fn save(&self) -> Result<()> {
        let file = LearningFile {
            version: 1,
            words: self.words.clone(),
        };
        fsutil::write_atomic(
            &Self::path(),
            serde_json::to_string_pretty(&file)?.as_bytes(),
        )
    }

    #[cfg(test)]
    fn save_to(&self, path: &std::path::Path) -> Result<()> {
        let file = LearningFile {
            version: 1,
            words: self.words.clone(),
        };
        fsutil::write_atomic(path, serde_json::to_string_pretty(&file)?.as_bytes())
    }

    /// 记一次「用词 `query` 成功启动了 `target_id`」。
    ///
    /// 返回是否真的记下（查询不合格或关闭时调用方不该调这里）。超出 [`MAX_WORDS`]
    /// 时淘汰最久未用的词。
    pub fn record_success(&mut self, query: &str, target_id: &str, now: i64) -> bool {
        let Some(word) = normalize_word(query) else {
            return false;
        };
        let target_id = target_id.trim();
        if target_id.is_empty() {
            return false;
        }
        let entry = self.words.entry(word).or_default();
        entry.last_ts = now;
        let stat = entry.targets.entry(target_id.to_string()).or_default();
        stat.ts.push(now);
        let cutoff = now - WINDOW_SECS;
        stat.ts.retain(|t| *t >= cutoff);
        if stat.ts.len() > MAX_STAMPS_PER_TARGET {
            let drop_n = stat.ts.len() - MAX_STAMPS_PER_TARGET;
            stat.ts.drain(0..drop_n);
        }
        self.evict(now);
        true
    }

    /// 词数超上限时淘汰最久未用的词（同 last_ts 按词序，稳定可测）。
    fn evict(&mut self, _now: i64) {
        while self.words.len() > MAX_WORDS {
            let victim = self
                .words
                .iter()
                .min_by(|a, b| a.1.last_ts.cmp(&b.1.last_ts).then(a.0.cmp(b.0)))
                .map(|(k, _)| k.clone());
            match victim {
                Some(k) => {
                    self.words.remove(&k);
                }
                None => break,
            }
        }
    }

    /// 近 30 天内「词 + 目标」的成功次数。词不合格或目标没有记录返回 0。
    pub fn count(&self, query: &str, target_id: &str, now: i64) -> u32 {
        let Some(word) = normalize_word(query) else {
            return 0;
        };
        let Some(entry) = self.words.get(&word) else {
            return 0;
        };
        let Some(stat) = entry.targets.get(target_id.trim()) else {
            return 0;
        };
        let cutoff = now - WINDOW_SECS;
        stat.ts.iter().filter(|t| **t >= cutoff).count() as u32
    }

    /// 清空全部学习记录（设置页「清空」）。只清内存，落盘由调用方 `save()`。
    pub fn clear(&mut self) {
        self.words.clear();
    }

    /// 词数（含可能已过期的词——过期在计数时按窗口过滤，这里只做规模观测）。
    pub fn len(&self) -> usize {
        self.words.len()
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// 丢弃所有完全过期（窗口内无计数）的词，文件不会无限膨胀。
    pub fn prune(&mut self, now: i64) -> usize {
        let cutoff = now - WINDOW_SECS;
        let before = self.words.len();
        self.words.retain(|_, entry| {
            entry.targets.retain(|_, stat| {
                stat.ts.retain(|t| *t >= cutoff);
                !stat.ts.is_empty()
            });
            !entry.targets.is_empty()
        });
        before - self.words.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> i64 {
        1_800_000_000
    }

    #[test]
    fn normalize_accepts_only_short_alphanumeric_words() {
        assert_eq!(normalize_word("  VS ").as_deref(), Some("vs"));
        assert_eq!(normalize_word("微信").as_deref(), Some("微信"));
        assert_eq!(normalize_word("a1").as_deref(), Some("a1"));
        assert_eq!(normalize_word(""), None);
        assert_eq!(normalize_word("   "), None);
        assert_eq!(normalize_word("v s"), None, "带空格不学");
        assert_eq!(normalize_word("> ipconfig"), None, "命令不学");
        assert_eq!(normalize_word("C:\\Users\\a"), None, "路径不学");
        assert_eq!(normalize_word("git:status"), None, "插件参数不学");
        assert_eq!(normalize_word(&"a".repeat(17)), None, "超过 16 位不学");
        assert_eq!(normalize_word(&"a".repeat(16)).as_deref(), Some("aaaaaaaaaaaaaaaa"));
    }

    #[test]
    fn counts_per_word_and_target_within_window() {
        let mut l = QueryLearning::default();
        let t = now();
        assert!(l.record_success("v", "app-b", t));
        assert!(l.record_success("v", "app-b", t + 10));
        assert_eq!(l.count("v", "app-b", t + 20), 2);
        assert_eq!(l.count("v", "app-a", t + 20), 0, "别的目标不受影响");
        assert_eq!(l.count("x", "app-b", t + 20), 0, "别的词不受影响");
        assert_eq!(l.count("V", "app-b", t + 20), 2, "大小写归一");
        // 31 天后过期
        assert_eq!(l.count("v", "app-b", t + 31 * DAY_SECONDS), 0);
    }

    #[test]
    fn record_ignores_bad_words_and_empty_targets() {
        let mut l = QueryLearning::default();
        assert!(!l.record_success("> dir", "app-a", now()));
        assert!(!l.record_success("v", "  ", now()));
        assert!(l.is_empty());
    }

    #[test]
    fn lru_evicts_oldest_word_beyond_500() {
        let mut l = QueryLearning::default();
        let t = now();
        for i in 0..MAX_WORDS {
            assert!(l.record_success(&format!("w{i}"), "app-a", t + i as i64));
        }
        assert_eq!(l.len(), MAX_WORDS);
        // 再记一个新词 → 最久未用的 w0 被淘汰
        assert!(l.record_success("fresh", "app-a", t + 1000));
        assert_eq!(l.len(), MAX_WORDS);
        assert_eq!(l.count("w0", "app-a", t + 1000), 0, "最久未用项被淘汰");
        assert_eq!(l.count("fresh", "app-a", t + 1000), 1);
        assert_eq!(l.count("w1", "app-a", t + 1000), 1, "其余词保留");
    }

    #[test]
    fn prune_drops_words_with_only_expired_stamps() {
        let mut l = QueryLearning::default();
        let t = now();
        l.record_success("old", "app-a", t);
        l.record_success("new", "app-a", t + 40 * DAY_SECONDS);
        assert_eq!(l.prune(t + 40 * DAY_SECONDS), 1);
        assert_eq!(l.count("old", "app-a", t + 40 * DAY_SECONDS), 0);
        assert_eq!(l.count("new", "app-a", t + 40 * DAY_SECONDS), 1);
    }

    #[test]
    fn persists_across_restart_and_survives_bad_json() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("query_learning.json");
        let mut l = QueryLearning::default();
        l.record_success("v", "app-b", now());
        l.save_to(&path).unwrap();
        let loaded = QueryLearning::load_from(&path);
        assert_eq!(loaded.count("v", "app-b", now() + 5), 1, "重启保留未过期记录");
        // 坏文件回空，不 panic
        std::fs::write(&path, "{not json").unwrap();
        let broken = QueryLearning::load_from(&path);
        assert!(broken.is_empty());
    }

    #[test]
    fn clear_empties_everything() {
        let mut l = QueryLearning::default();
        l.record_success("v", "app-b", now());
        l.clear();
        assert!(l.is_empty());
        assert_eq!(l.count("v", "app-b", now()), 0);
    }
}
