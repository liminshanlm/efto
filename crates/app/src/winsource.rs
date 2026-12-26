//! 已开窗口搜索源：把当前可见顶层窗口接进搜索框，低分追加在应用条目之后。
//!
//! 匹配与打分是纯函数（[`match_windows`]），枚举来自 [`crate::tile::visible_candidates`]。
//! 分数上限刻意压在所有应用条目之下（应用最低分约 234，见 `everything.rs` 的守卫），
//! 只填空位，绝不抢应用的位次。

use efto_core::search::{MatchReason, SearchHit, HitPayload, SearchText};
use efto_core::ItemKind;

use crate::tile::Candidate;

/// 最多补几条窗口结果。
pub const LIMIT: usize = 5;
/// 低于 2 个字符不触发（与文件源一致）。
pub const MIN_CHARS: usize = 2;
/// 窗口行的最高分：必须低于应用条目最低分 234。
pub const BASE_SCORE: f32 = 220.0;

/// 给一个窗口算分：标题与进程名都参与（含拼音/首字母），返回最高分与命中理由。
pub fn score_window(query: &str, w: &Candidate) -> Option<(f32, MatchReason)> {
    let text = SearchText::build(&[w.title.as_str(), w.process.as_str()]);
    text.best(query)
}

/// 对候选窗口按查询打分，返回按分数降序、上限 [`LIMIT`] 的结果行。
/// 查询去空白后不足 [`MIN_CHARS`] 个字符时返回空。
pub fn match_windows(query: &str, windows: &[Candidate]) -> Vec<SearchHit> {
    let q = query.trim();
    if q.chars().count() < MIN_CHARS {
        return Vec::new();
    }
    let mut scored: Vec<(f32, MatchReason, &Candidate)> = Vec::new();
    for w in windows {
        if w.title.trim().is_empty() || w.pid == 0 {
            continue;
        }
        if let Some((base, reason)) = score_window(q, w) {
            scored.push((base, reason, w));
        }
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.truncate(LIMIT);
    scored
        .into_iter()
        .enumerate()
        .map(|(i, (base, reason, w))| {
            // 1000 分制折算到 220 封顶，再按名次递减；永远低于应用条目
            let score = (BASE_SCORE * (base / 1000.0)).min(BASE_SCORE) - i as f32 * 2.0;
            SearchHit::new(
                ItemKind::Window,
                format!("window:{}:{}", w.pid, w.hwnd),
                w.title.clone(),
                score,
                HitPayload::FocusWindow {
                    pid: w.pid,
                    hwnd: w.hwnd,
                },
            )
            .subtitle(format!("{} · Enter 切换", w.process))
            .reason(reason)
            .source("window")
        })
        .collect()
}

/// 从当前可见窗口枚举并生成结果行。
pub fn hits(query: &str) -> Vec<SearchHit> {
    if query.trim().chars().count() < MIN_CHARS {
        return Vec::new();
    }
    let windows = crate::tile::visible_candidates();
    match_windows(query, &windows)
}

/// 低分补充源（文件、已开窗口）的让路谓词：命令前缀、网页搜索触发词、系统命令、
/// Windows 设置页前缀命中时，补充源一律不出结果。GUI 与 CLI 共用这一份判定，
/// 保证两条通道行为一致（见 window-switcher spec 行为约定 6）。
pub fn supplement_blocked(query: &str, settings: &efto_core::config::Settings) -> bool {
    #[allow(unused_mut)]
    let mut blocked = efto_core::search::command::parse(query, settings).is_some()
        || efto_core::websearch::parse(query, &settings.web_searches).is_some()
        || efto_core::system::parse(query).is_some();
    #[cfg(windows)]
    {
        blocked = blocked || efto_core::search::win_settings::is_query(query);
    }
    blocked
}

/// 窗口行作为低分补充源追加到结果尾部：只填空位（`limit` 减去已有结果数），
/// 绝不挤掉已有结果；让路命中时什么都不做。GUI 与 CLI 共用同一套截断规则。
pub fn supplement(
    out: &mut Vec<SearchHit>,
    query: &str,
    settings: &efto_core::config::Settings,
    limit: usize,
) {
    if supplement_blocked(query, settings) {
        return;
    }
    extend_within_limit(out, hits(query), limit);
}

/// 只填空位的通用截断：把补充行追加到已有结果之后，总量不超过 `limit`。
pub fn extend_within_limit(out: &mut Vec<SearchHit>, rows: Vec<SearchHit>, limit: usize) {
    let room = limit.saturating_sub(out.len());
    out.extend(rows.into_iter().take(room));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(pid: u32, title: &str, process: &str) -> Candidate {
        Candidate {
            pid,
            hwnd: pid as isize,
            process: process.into(),
            title: title.into(),
        }
    }

    #[test]
    fn short_query_returns_nothing() {
        let ws = vec![win(1, "记事本", "notepad.exe")];
        assert!(match_windows("", &ws).is_empty());
        assert!(match_windows("记", &ws).is_empty());
    }

    #[test]
    fn matches_title_and_pinyin() {
        let ws = vec![
            win(1, "记事本", "notepad.exe"),
            win(2, "Chrome", "chrome.exe"),
        ];
        let hits = match_windows("记事", &ws);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "记事本");
        assert_eq!(hits[0].kind, ItemKind::Window);
        assert!(matches!(hits[0].payload, HitPayload::FocusWindow { pid: 1, .. }));
        // 首字母 / 拼音同样命中
        assert_eq!(match_windows("jsb", &ws).len(), 1);
    }

    #[test]
    fn scores_stay_below_apps() {
        let ws = vec![
            win(1, "记事本", "notepad.exe"),
            win(2, "记事本 - 设置", "notepad.exe"),
            win(3, "记事本2", "notepad.exe"),
            win(4, "记事本3", "notepad.exe"),
            win(5, "记事本4", "notepad.exe"),
            win(6, "记事本5", "notepad.exe"),
        ];
        let hits = match_windows("记事本", &ws);
        assert_eq!(hits.len(), LIMIT);
        assert!(hits[0].score <= BASE_SCORE);
        assert!(hits[0].score < 234.0, "窗口行不能抢应用位次: {}", hits[0].score);
        assert!(hits.windows(2).all(|p| p[0].score >= p[1].score), "分数递减");
    }

    #[test]
    fn skips_empty_title() {
        let ws = vec![win(1, "", "notepad.exe")];
        assert!(match_windows("note", &ws).is_empty());
    }

    #[test]
    fn supplement_blocked_yields_to_commands_and_triggers() {
        let s = efto_core::config::Settings::default();
        // 命令前缀 / 网页搜索触发词 / 系统命令命中 → 让路
        assert!(supplement_blocked("> ipconfig", &s));
        assert!(supplement_blocked("g efto", &s));
        assert!(supplement_blocked("emptytrash", &s));
        // 普通查询不拦
        assert!(!supplement_blocked("chrome", &s));
    }

    #[test]
    fn extend_within_limit_fills_only_empty_slots() {
        let base = |n: usize| -> Vec<SearchHit> {
            (0..n)
                .map(|i| {
                    SearchHit::new(
                        ItemKind::App,
                        format!("app:{i}"),
                        format!("App{i}"),
                        300.0,
                        HitPayload::Action { name: format!("app:{i}") },
                    )
                })
                .collect()
        };
        let mut out = base(4);
        extend_within_limit(&mut out, base(3), 5);
        // 只补 1 条：绝不挤掉已有 4 条，也不超 limit 5
        assert_eq!(out.len(), 5);
        assert_eq!(out[4].title, "App0");
        // 已满时不动
        let mut full = base(5);
        extend_within_limit(&mut full, base(1), 5);
        assert_eq!(full.len(), 5);
    }
}
