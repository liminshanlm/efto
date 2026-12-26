//! 启动器性能基线与回归的纯逻辑层：
//! - 分段耗时样本（只含匿名会话编号、分段名与毫秒数，不采集查询词）
//! - P50 / P95 统计与预算评估
//! - 会话跟踪：缺一条结束事件时按失败计数
//!
//! 这里不碰时钟、不碰文件系统；写盘在宿主层按「探针是否开启」决定。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// 建议 P95 预算（毫秒）。首版只告警，不阻断。
pub const BUDGETS: &[(&str, f64)] = &[
    ("cache_to_searchable", 500.0),
    ("wake_to_focus", 80.0),
    ("input_to_frame", 50.0),
    ("plugin_first", 150.0),
    ("plugin_reuse", 30.0),
];

pub fn budget_for(name: &str) -> Option<f64> {
    BUDGETS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, ms)| *ms)
}

/// 一条分段样本。**刻意不含**查询词、路径或参数：只留匿名会话编号、分段名与耗时。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub session: String,
    pub name: String,
    pub ms: f64,
    pub ok: bool,
}

/// 线性插值分位数（输入需已升序）。
pub fn percentile(sorted: &[f64], p: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    if sorted.len() == 1 {
        return Some(sorted[0]);
    }
    let p = p.clamp(0.0, 1.0);
    let pos = p * (sorted.len() - 1) as f64;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    if lo == hi {
        Some(sorted[lo])
    } else {
        let w = pos - lo as f64;
        Some(sorted[lo] * (1.0 - w) + sorted[hi] * w)
    }
}

/// 一组样本的汇总（报告里的一行）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupSummary {
    pub name: String,
    /// 有效样本数（不含失败）
    pub samples: usize,
    /// 失败数：缺结束事件、显式失败、超时等
    pub failures: usize,
    pub p50_ms: Option<f64>,
    pub p95_ms: Option<f64>,
    /// 建议预算；没有预算的分段为 None
    pub budget_ms: Option<f64>,
    /// 超标差值（P95 - 预算）；未超或没有样本为 None
    pub over_by_ms: Option<f64>,
}

/// 汇总一组样本；`ok=false` 的计入 `failures`，不参与分位数。
/// 传进来的样本里含别的分段时只统计同名分段（按名字取子集，避免混进别组的分位数）。
pub fn summarize(name: &str, samples: &[Sample]) -> GroupSummary {
    let mine: Vec<&Sample> = samples.iter().filter(|s| s.name == name).collect();
    let mut ok_ms: Vec<f64> = mine.iter().filter(|s| s.ok).map(|s| s.ms).collect();
    ok_ms.sort_by(|a, b| a.total_cmp(b));
    let failures = mine.iter().filter(|s| !s.ok).count();
    let p50 = percentile(&ok_ms, 0.50);
    let p95 = percentile(&ok_ms, 0.95);
    let budget = budget_for(name);
    let over_by = match (p95, budget) {
        (Some(v), Some(b)) if v > b => Some(v - b),
        _ => None,
    };
    GroupSummary {
        name: name.to_string(),
        samples: ok_ms.len(),
        failures,
        p50_ms: p50,
        p95_ms: p95,
        budget_ms: budget,
        over_by_ms: over_by,
    }
}

/// 会话跟踪：`begin` 记下分段开始，`end` 记下结束；`close` 时仍未结束的分段
/// 按失败（`ok=false`）产出一条样本——这是「缺一条结束事件时失败数加一」的落点。
#[derive(Debug, Default)]
pub struct SessionTracker {
    pending: BTreeMap<(String, String), ()>,
    samples: Vec<Sample>,
}

impl SessionTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin(&mut self, session: &str, name: &str) {
        self.pending
            .insert((session.to_string(), name.to_string()), ());
    }

    /// 结束一个分段；没有对应 `begin` 的孤立结束事件也按失败记一条，不静默丢弃。
    pub fn end(&mut self, session: &str, name: &str, ms: f64, ok: bool) {
        let key = (session.to_string(), name.to_string());
        if self.pending.remove(&key).is_none() {
            self.samples.push(Sample {
                session: session.to_string(),
                name: name.to_string(),
                ms: 0.0,
                ok: false,
            });
            return;
        }
        self.samples.push(Sample {
            session: session.to_string(),
            name: name.to_string(),
            ms: if ok { ms.max(0.0) } else { 0.0 },
            ok,
        });
    }

    /// 收尾一个会话：把该会话所有没结束的分段各记一条失败样本。
    pub fn close(&mut self, session: &str) {
        let keys: Vec<(String, String)> = self
            .pending
            .keys()
            .filter(|(s, _)| s == session)
            .cloned()
            .collect();
        for key in keys {
            self.pending.remove(&key);
            self.samples.push(Sample {
                session: key.0,
                name: key.1,
                ms: 0.0,
                ok: false,
            });
        }
    }

    /// 所有尚未结束的分段都按失败收尾（探针关闭/退出时）。
    pub fn close_all(&mut self) {
        let keys: Vec<(String, String)> = self.pending.keys().cloned().collect();
        for key in keys {
            self.pending.remove(&key);
            self.samples.push(Sample {
                session: key.0,
                name: key.1,
                ms: 0.0,
                ok: false,
            });
        }
    }

    /// 取走全部样本。
    pub fn take_samples(&mut self) -> Vec<Sample> {
        std::mem::take(&mut self.samples)
    }

    pub fn samples(&self) -> &[Sample] {
        &self.samples
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
}

/// 每条样本一行 JSON；只有样本字段，不含查询词。
pub fn samples_to_jsonl(samples: &[Sample]) -> String {
    let mut out = String::new();
    for s in samples {
        if let Ok(line) = serde_json::to_string(s) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

/// 把同一会话里的两段（各自独立时钟上测得的耗时）按会话 ID 相加成一段。
///
/// 只做「会话内两段耗时相加」，从不比较两段的时间戳 —— 跨时钟只能按 ID 关联。
/// 某会话缺任一段时按失败计一条（缺一条结束事件 = 失败数 +1），不猜数值。
pub fn combine_pairs(samples: &[Sample], first: &str, second: &str, name: &str) -> Vec<Sample> {
    let mut by_session: BTreeMap<&str, (Option<&Sample>, Option<&Sample>)> = BTreeMap::new();
    for s in samples {
        if s.name == first {
            by_session.entry(s.session.as_str()).or_default().0 = Some(s);
        } else if s.name == second {
            by_session.entry(s.session.as_str()).or_default().1 = Some(s);
        }
    }
    let mut out = Vec::new();
    for (session, (a, b)) in by_session {
        match (a, b) {
            (Some(a), Some(b)) if a.ok && b.ok => out.push(Sample {
                session: session.to_string(),
                name: name.to_string(),
                ms: a.ms + b.ms,
                ok: true,
            }),
            _ => out.push(Sample {
                session: session.to_string(),
                name: name.to_string(),
                ms: 0.0,
                ok: false,
            }),
        }
    }
    out
}

/// 报告环境：硬件、版本、样本数。字段都是可比较的稳定名称。
pub fn environment(hardware: &str, os: &str, version: &str) -> serde_json::Value {
    serde_json::json!({
        "hardware": hardware,
        "os": os,
        "version": version,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(session: &str, name: &str, ms: f64, ok: bool) -> Sample {
        Sample {
            session: session.into(),
            name: name.into(),
            ms,
            ok,
        }
    }

    #[test]
    fn percentile_linear_interpolation() {
        let v = [1.0, 2.0, 3.0, 4.0, 5.0];
        assert_eq!(percentile(&v, 0.0), Some(1.0));
        assert_eq!(percentile(&v, 1.0), Some(5.0));
        assert_eq!(percentile(&v, 0.5), Some(3.0));
        assert!((percentile(&v, 0.95).unwrap() - 4.8).abs() < 1e-9);
        assert_eq!(percentile(&[], 0.5), None);
        assert_eq!(percentile(&[7.0], 0.95), Some(7.0));
    }

    #[test]
    fn summarize_splits_failures_and_flags_over_budget() {
        let samples = vec![
            s("s1", "input_to_frame", 10.0, true),
            s("s2", "input_to_frame", 20.0, true),
            s("s3", "input_to_frame", 0.0, false),
            s("s4", "input_to_frame", 90.0, true),
        ];
        let g = summarize("input_to_frame", &samples);
        assert_eq!(g.samples, 3);
        assert_eq!(g.failures, 1);
        assert_eq!(g.budget_ms, Some(50.0));
        // P95 of [10,20,90] = 20 + 0.9*(90-20) = 83 > 50
        assert!(g.over_by_ms.unwrap() > 30.0, "{g:?}");
        assert_eq!(g.p50_ms, Some(20.0));
    }

    #[test]
    fn within_budget_has_no_over_by_and_unknown_name_no_budget() {
        let ok: Vec<Sample> = (0..10).map(|i| s("x", "wake_to_focus", i as f64, true)).collect();
        let g = summarize("wake_to_focus", &ok);
        assert_eq!(g.over_by_ms, None);
        let g2 = summarize("custom_segment", &ok);
        assert_eq!(g2.budget_ms, None);
        assert_eq!(g2.over_by_ms, None);
    }

    #[test]
    fn missing_end_event_counts_as_one_failure() {
        let mut t = SessionTracker::new();
        t.begin("s1", "wake_to_focus");
        t.end("s1", "wake_to_focus", 12.0, true);
        t.begin("s1", "input_to_frame");
        // 缺结束事件
        t.close("s1");
        let samples = t.take_samples();
        assert_eq!(samples.len(), 2);
        assert_eq!(samples.iter().filter(|x| !x.ok).count(), 1);
        let g = summarize("input_to_frame", &samples);
        assert_eq!(g.failures, 1);
        assert_eq!(g.samples, 0);
        assert_eq!(t.pending_count(), 0);
    }

    #[test]
    fn orphan_end_is_failure_not_silently_dropped() {
        let mut t = SessionTracker::new();
        t.end("ghost", "wake_to_focus", 5.0, true);
        assert_eq!(t.samples().len(), 1);
        assert!(!t.samples()[0].ok);
    }

    #[test]
    fn close_keeps_other_sessions_pending() {
        let mut t = SessionTracker::new();
        t.begin("a", "wake_to_focus");
        t.begin("b", "wake_to_focus");
        t.close("a");
        assert_eq!(t.pending_count(), 1);
        t.end("b", "wake_to_focus", 9.0, true);
        let samples = t.take_samples();
        assert_eq!(samples.len(), 2);
        assert!(samples.iter().any(|x| x.session == "b" && x.ok));
        assert!(samples.iter().any(|x| x.session == "a" && !x.ok));
    }

    #[test]
    fn samples_carry_no_query_text() {
        let sample = s("sess-1", "input_to_frame", 3.5, true);
        let line = samples_to_jsonl(&[sample]);
        let keys: Vec<String> = serde_json::from_str::<serde_json::Value>(
            line.trim(),
        )
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
        let mut keys = keys;
        keys.sort();
        assert_eq!(keys, vec!["ms", "name", "ok", "session"]);
    }

    #[test]
    fn budgets_are_listed_for_all_five_segments() {
        assert_eq!(budget_for("cache_to_searchable"), Some(500.0));
        assert_eq!(budget_for("wake_to_focus"), Some(80.0));
        assert_eq!(budget_for("input_to_frame"), Some(50.0));
        assert_eq!(budget_for("plugin_first"), Some(150.0));
        assert_eq!(budget_for("plugin_reuse"), Some(30.0));
        assert_eq!(budget_for("other"), None);
    }

    #[test]
    fn combine_pairs_adds_by_session_and_counts_missing_half_as_failure() {
        let samples = vec![
            s("s1", "wake_dispatch", 20.0, true),
            s("s1", "wake_focus", 30.0, true),
            s("s2", "wake_dispatch", 15.0, true),
            // s2 缺 wake_focus
            s("s3", "wake_focus", 25.0, true),
            // s3 缺 wake_dispatch
            s("s4", "wake_dispatch", 10.0, true),
            s("s4", "wake_focus", 5.0, false),
        ];
        let combined = combine_pairs(&samples, "wake_dispatch", "wake_focus", "wake_to_focus");
        let g = summarize("wake_to_focus", &combined);
        assert_eq!(g.samples, 1, "{combined:?}");
        assert_eq!(g.failures, 3, "缺一段或任一段失败都按失败计：{combined:?}");
        assert!((g.p50_ms.unwrap() - 50.0).abs() < 1e-9);
    }
}
