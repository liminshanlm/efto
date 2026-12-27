//! 上下文识别与动作推荐（纯逻辑，无平台 API）。
//!
//! 规则（`docs/specs/2026-12-26-context-routing.md`）：
//! - 会话只在两种入口创建：通用动作热键（选区文本）与**显式选取文件**（真实文件选择框 / 拖入）。
//!   文本形式的路径**不自动读盘**，也不会变成 File 类型。
//! - 五类：URL（整串合法 HTTP(S) 地址）、JSON（可完整解析的对象或数组）、普通文本、图片、文件。
//!   判定顺序：URL → JSON → 文本；文件按扩展名分图片/普通文件。
//! - 残缺 JSON（解析失败）退回普通文本。
//! - 每个会话持有**不透明引用**（`ContextRef` 的 id），取消时释放；推荐阶段只给动作 id 与类型，
//!   不给插件正文；执行时再按引用校验授权。

use serde::{Deserialize, Serialize};

/// 上下文类型（五类，spec 开放问题默认方案：先开放五类，避免宽松识别误推荐）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextKind {
    /// 整串合法的 HTTP(S) 地址
    Url,
    /// 可完整解析的 JSON 对象或数组
    Json,
    /// 普通文本
    Text,
    /// 图片文件（按扩展名）
    Image,
    /// 普通文件
    File,
}

impl ContextKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ContextKind::Url => "url",
            ContextKind::Json => "json",
            ContextKind::Text => "text",
            ContextKind::Image => "image",
            ContextKind::File => "file",
        }
    }
}

/// 会话来源：决定允许出现的动作集合与后续授权口径。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextSource {
    /// 通用动作热键抓取的选区文本
    Selection,
    /// 显式选取的文件（系统文件选择框 / 拖入）
    PickedFile,
}

impl ContextSource {
    pub fn as_str(self) -> &'static str {
        match self {
            ContextSource::Selection => "selection",
            ContextSource::PickedFile => "picked_file",
        }
    }
}

/// 图片扩展名（与预览模块口径一致）。
pub const IMAGE_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "ico", "avif", "tif", "tiff",
];

/// 按扩展名判断是否图片文件。扩展名大小写不敏感；没有扩展名返回 false。
pub fn is_image_path(path: &str) -> bool {
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    IMAGE_EXTS.contains(&ext.as_str())
}

/// 文本分类：整串合法 HTTP(S) 地址 → URL；可完整解析的 JSON 对象/数组 → JSON；否则 Text。
///
/// 空串与纯空白返回 `None`（没有内容，不建会话）。
/// 注意：`serde_json::from_str::<Value>` 对裸数字/字符串也会成功，所以这里只把**对象或数组**
/// 认作 JSON（spec："可完整解析的 JSON 对象或数组"）。
pub fn classify_text(text: &str) -> Option<ContextKind> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if is_http_url(t) {
        return Some(ContextKind::Url);
    }
    if looks_like_json(t) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(t) {
            if v.is_object() || v.is_array() {
                return Some(ContextKind::Json);
            }
        }
    }
    Some(ContextKind::Text)
}

/// 整串是否为合法 HTTP(S) URL（不含空白、有主机名）。
///
/// 用 `url` 风格的最小校验而不是引入 url crate：scheme 为 http/https、`://` 之后有主机名、
/// 整串没有空白字符。`www.` 开头不算 URL（spec 说的是"整串合法 HTTP(S) 地址"）。
pub fn is_http_url(text: &str) -> bool {
    let t = text.trim();
    if t.chars().any(|c| c.is_whitespace()) {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("https://") {
        r
    } else if let Some(r) = lower.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let host_end = rest.find('/').unwrap_or(rest.len());
    let host = &rest[..host_end];
    if host.is_empty() {
        return false;
    }
    // 主机名不能只有点或冒号（`http://:80` 这种）
    host.chars().any(|c| c.is_ascii_alphanumeric() || c > '\u{7f}')
}

fn looks_like_json(text: &str) -> bool {
    matches!(text.chars().next(), Some('{') | Some('['))
}

/// 文件分类：按扩展名区分图片/普通文件。只对**已确定存在的真实文件**调用（由调用方保证）。
pub fn classify_file(path: &str) -> ContextKind {
    if path.trim().is_empty() {
        return ContextKind::File;
    }
    if is_image_path(path) {
        ContextKind::Image
    } else {
        ContextKind::File
    }
}

/// 推荐动作：由类型、来源与"翻译/AI 是否可用"决定。
///
/// 始终保留 `copy` 兜底；文本类（URL / JSON / Text）另给 `paste`（贴回前台窗口，与
/// `universal::action_ids` 的既有菜单同口径）；URL 额外给 `open` 与 `web`；
/// 图片/文件给 `preview` / `open` / `reveal`；`translate` / `ai` 只在有文本且插件可用时出现。
pub fn recommended_actions(
    kind: ContextKind,
    translate: bool,
    ai: bool,
) -> Vec<&'static str> {
    match kind {
        ContextKind::Url => {
            let mut v = vec!["open", "copy", "paste", "web"];
            if translate {
                v.push("translate");
            }
            if ai {
                v.push("ai");
            }
            v
        }
        ContextKind::Json => {
            // 选中即处理（spec 2026-12-27-selection-json）：完整的对象/数组额外给出
            // 保真格式化与压缩；普通文本 / URL / 残缺 JSON 不出现这两项。
            let mut v = vec!["copy", "paste", "web", "json.pretty", "json.compact"];
            if translate {
                v.push("translate");
            }
            if ai {
                v.push("ai");
            }
            v
        }
        ContextKind::Text => {
            let mut v = vec!["copy", "paste", "web"];
            if translate {
                v.push("translate");
            }
            if ai {
                v.push("ai");
            }
            v
        }
        ContextKind::Image => vec!["preview", "copy_path", "reveal", "open"],
        ContextKind::File => vec!["copy_path", "reveal", "open"],
    }
}

/// 不透明引用：会话持有、取消时释放。`kind` 用于执行前复核（引用还在且类型一致才允许执行）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextRef {
    pub id: u64,
    pub kind: ContextKind,
    pub source: ContextSource,
    /// 会话内保存的正文（文本/路径）；**不对外暴露给插件**（推荐阶段只给动作 id）
    pub body: String,
}

/// 会话窗口的数据：一次通用动作/选区文件选取的上下文。
#[derive(Debug, Clone, PartialEq)]
pub struct ContextSession {
    pub ref_: ContextRef,
    /// 推荐动作 id（不含正文）
    pub actions: Vec<&'static str>,
}

impl ContextSession {
    /// 给前端/宿主的投影：只有动作 id、类型与来源，**没有正文**（插件拿不到正文）。
    pub fn summary(&self) -> SessionSummary {
        SessionSummary {
            kind: self.ref_.kind.as_str().to_string(),
            source: self.ref_.source.as_str().to_string(),
            actions: self.actions.iter().map(|s| s.to_string()).collect(),
        }
    }
}

/// 可外发的会话摘要（推荐阶段用）：无正文。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSummary {
    pub kind: String,
    pub source: String,
    pub actions: Vec<String>,
}

/// 会话引用表：创建 / 按 id 校验 / 取消时释放。
///
/// 不保存历史：取消后旧 id 立即失效（`take` 返回 None），下一次会话是全新 id；
/// 同一时刻最多一个活动会话（通用动作窗口本来就是单例）。
#[derive(Debug, Default)]
pub struct ContextRefs {
    next_id: u64,
    current: Option<ContextRef>,
}

impl ContextRefs {
    pub fn new() -> Self {
        Self::default()
    }

    /// 用一段选区文本建会话（空/空白不建，返回 None —— 抓取失败不生成推荐）。
    pub fn open_text(
        &mut self,
        text: &str,
        source: ContextSource,
        translate: bool,
        ai: bool,
    ) -> Option<ContextSession> {
        let kind = classify_text(text)?;
        let actions = recommended_actions(kind, translate, ai);
        self.next_id += 1;
        let id = self.next_id;
        let r = ContextRef {
            id,
            kind,
            source,
            body: text.to_string(),
        };
        self.current = Some(r.clone());
        Some(ContextSession { ref_: r, actions })
    }

    /// 用显式选取的文件建会话（真实文件选择框/拖入；最多取第一个文件作主类型）。
    pub fn open_file(&mut self, path: &str, source: ContextSource) -> Option<ContextSession> {
        let p = path.trim();
        if p.is_empty() {
            return None;
        }
        let kind = classify_file(p);
        let actions = recommended_actions(kind, false, false);
        self.next_id += 1;
        let id = self.next_id;
        let r = ContextRef {
            id,
            kind,
            source,
            body: p.to_string(),
        };
        self.current = Some(r.clone());
        Some(ContextSession { ref_: r, actions })
    }

    /// 当前活动引用（只读）。
    pub fn current(&self) -> Option<&ContextRef> {
        self.current.as_ref()
    }

    /// 取消/关闭会话：释放引用并返回被释放的 id（没有活动会话返回 None）。
    pub fn cancel(&mut self) -> Option<u64> {
        self.current.take().map(|r| r.id)
    }

    /// 执行前校验：只允许对当前活动引用执行指定动作，避免过期窗口用旧引用触发动作。
    pub fn authorize(&self, id: Option<u64>, action: &str) -> Result<&ContextRef, String> {
        let Some(r) = self.current.as_ref() else {
            return Err("上下文会话已取消或已过期".into());
        };
        if let Some(want) = id {
            if want != r.id {
                return Err("上下文引用已失效（会话已更新或取消）".into());
            }
        }
        let allowed = recommended_actions(r.kind, true, true);
        if !allowed.contains(&action) {
            return Err(format!(
                "动作 {action} 不适用于当前内容类型（{}）",
                r.kind.as_str()
            ));
        }
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_url_json_and_text_in_order() {
        assert_eq!(classify_text("https://example.com/a?b=1"), Some(ContextKind::Url));
        assert_eq!(classify_text("  http://localhost:8080  "), Some(ContextKind::Url));
        // JSON 对象/数组
        assert_eq!(classify_text("{\"a\":1}"), Some(ContextKind::Json));
        assert_eq!(classify_text("[1,2,3]"), Some(ContextKind::Json));
        // 残缺 JSON 退回文本
        assert_eq!(classify_text("{\"a\":1"), Some(ContextKind::Text));
        assert_eq!(classify_text("[1,2,"), Some(ContextKind::Text));
        // 空/空白不建会话
        assert_eq!(classify_text("   "), None);
        assert_eq!(classify_text(""), None);
        // 裸数字/字符串不算 JSON（只认对象或数组）
        assert_eq!(classify_text("123"), Some(ContextKind::Text));
        assert_eq!(classify_text("\"hi\""), Some(ContextKind::Text));
        // 非 HTTP(S) 地址是文本
        assert_eq!(classify_text("ftp://example.com"), Some(ContextKind::Text));
        assert_eq!(classify_text("www.example.com"), Some(ContextKind::Text));
        assert_eq!(classify_text("https://has space/x"), Some(ContextKind::Text));
        assert_eq!(classify_text("https://"), Some(ContextKind::Text));
        assert_eq!(classify_text("hello world"), Some(ContextKind::Text));
    }

    #[test]
    fn classifies_image_and_plain_files_by_extension() {
        assert_eq!(classify_file("C:\\a\\b.png"), ContextKind::Image);
        assert_eq!(classify_file("C:\\a\\B.JPG"), ContextKind::Image);
        assert_eq!(classify_file("C:\\a\\doc.pdf"), ContextKind::File);
        assert_eq!(classify_file("/tmp/noext"), ContextKind::File);
        assert_eq!(classify_file("  "), ContextKind::File);
    }

    #[test]
    fn recommended_actions_per_kind_keep_copy_fallback() {
        // URL：打开 + 复制 + 网页搜索
        let url = recommended_actions(ContextKind::Url, false, false);
        assert!(url.contains(&"open") && url.contains(&"copy"));
        // JSON 与文本：复制兜底，不推荐 open
        for k in [ContextKind::Json, ContextKind::Text] {
            let v = recommended_actions(k, false, false);
            assert!(v.contains(&"copy"), "{k:?}: {v:?}");
            assert!(!v.contains(&"open"), "{k:?}: {v:?}");
        }
        // 图片 / 文件：预览/打开/定位
        let img = recommended_actions(ContextKind::Image, false, false);
        assert!(img.contains(&"preview") && img.contains(&"copy_path"));
        let file = recommended_actions(ContextKind::File, false, false);
        assert!(!file.contains(&"preview"), "普通文件不推荐预览: {file:?}");
        assert!(file.contains(&"open") && file.contains(&"copy_path"));
        // 文本类必须给 `paste`（与 universal 菜单同口径），图片/文件不适用粘贴文本
        for k in [ContextKind::Url, ContextKind::Json, ContextKind::Text] {
            assert!(
                recommended_actions(k, false, false).contains(&"paste"),
                "{k:?} 缺 paste 动作"
            );
        }
        assert!(!img.contains(&"paste") && !file.contains(&"paste"));
        // 翻译/AI 只在有文本且可用时出现（文件类型不带）
        assert!(!recommended_actions(ContextKind::Text, false, false).contains(&"translate"));
        assert!(recommended_actions(ContextKind::Text, true, true).contains(&"translate"));
        assert!(!recommended_actions(ContextKind::Image, true, true).contains(&"translate"));
    }

    /// 验收 1/2（spec 2026-12-27-selection-json）：只有完整对象或数组才给出格式化/压缩；
    /// 普通文本、URL、残缺 JSON、标量都不出现这两项。
    #[test]
    fn json_actions_only_for_complete_json_containers() {
        let json = recommended_actions(ContextKind::Json, false, false);
        assert!(json.contains(&"json.pretty") && json.contains(&"json.compact"), "{json:?}");
        for k in [ContextKind::Url, ContextKind::Text, ContextKind::Image, ContextKind::File] {
            let v = recommended_actions(k, true, true);
            assert!(!v.contains(&"json.pretty") && !v.contains(&"json.compact"), "{k:?}: {v:?}");
        }
        // 会话按真实选区分类：残缺 JSON / 网址 / 标量都不给 JSON 动作
        for (text, expect_json) in [
            ("{\"a\":1}", true),
            ("[1,2]", true),
            ("{\"a\":1", false),
            ("https://example.com/{\"a\":1}", false),
            ("123", false),
            ("\"hi\"", false),
        ] {
            let mut refs = ContextRefs::new();
            let s = refs.open_text(text, ContextSource::Selection, false, false).unwrap();
            let has = s.actions.iter().any(|a| *a == "json.pretty");
            assert_eq!(has, expect_json, "{text}: {:?}", s.actions);
        }
    }

    /// 授权：JSON 会话可执行格式化/压缩；文本会话执行被拒；无活动会话（取消/过期后）拒绝。
    #[test]
    fn authorize_allows_json_actions_only_in_a_live_json_session() {
        let mut refs = ContextRefs::new();
        let s = refs.open_text("{\"a\":1}", ContextSource::Selection, false, false).unwrap();
        assert!(refs.authorize(Some(s.ref_.id), "json.pretty").is_ok());
        assert!(refs.authorize(Some(s.ref_.id), "json.compact").is_ok());
        // 取消后（过期等价）旧引用不能再执行
        let id = refs.cancel().unwrap();
        assert!(refs.authorize(Some(id), "json.pretty").is_err());
        // 普通文本会话：JSON 动作不适用
        let t = refs.open_text("hello", ContextSource::Selection, false, false).unwrap();
        let err = refs.authorize(Some(t.ref_.id), "json.pretty").unwrap_err();
        assert!(err.contains("不适用"), "{err}");
        // 残缺 JSON 是文本，同样被拒
        let bad = refs.open_text("{\"a\":1", ContextSource::Selection, false, false).unwrap();
        assert!(refs.authorize(Some(bad.ref_.id), "json.pretty").is_err());
    }

    #[test]
    fn selection_session_classifies_and_summary_hides_body() {
        let mut refs = ContextRefs::new();
        let s = refs
            .open_text("https://example.com", ContextSource::Selection, true, true)
            .expect("URL 应建会话");
        assert_eq!(s.ref_.kind, ContextKind::Url);
        let sum = s.summary();
        assert_eq!(sum.kind, "url");
        assert_eq!(sum.source, "selection");
        assert!(sum.actions.iter().any(|a| a == "open"));
        // 摘要结构里没有正文
        let json = serde_json::to_string(&sum).unwrap();
        assert!(!json.contains("example.com"), "推荐阶段不得携带正文：{json}");
        // 文本引用里仍保留正文供执行
        assert_eq!(refs.current().unwrap().body, "https://example.com");
    }

    #[test]
    fn failed_selection_does_not_create_session_or_reuse_old_state() {
        let mut refs = ContextRefs::new();
        assert!(refs
            .open_text("", ContextSource::Selection, true, true)
            .is_none());
        assert!(refs.current().is_none(), "空选区不得留下活动引用");
        // 空白同理
        assert!(refs
            .open_text("   \n ", ContextSource::Selection, true, true)
            .is_none());
    }

    #[test]
    fn cancel_releases_ref_and_invalidates_old_ids() {
        let mut refs = ContextRefs::new();
        let s1 = refs
            .open_text("hello", ContextSource::Selection, false, false)
            .unwrap();
        let id1 = s1.ref_.id;
        // 取消：释放并返回 id
        assert_eq!(refs.cancel(), Some(id1));
        assert!(refs.current().is_none());
        assert_eq!(refs.cancel(), None, "重复取消无副作用");
        // 旧 id 已失效
        let err = refs.authorize(Some(id1), "copy").unwrap_err();
        assert!(err.contains("取消") || err.contains("过期"), "{err}");
        // 新会话拿到新 id，旧 id 仍不可用
        let s2 = refs
            .open_text("world", ContextSource::Selection, false, false)
            .unwrap();
        assert!(s2.ref_.id > id1);
        let err = refs.authorize(Some(id1), "copy").unwrap_err();
        assert!(err.contains("失效"), "{err}");
        assert!(refs.authorize(Some(s2.ref_.id), "copy").is_ok());
    }

    #[test]
    fn authorize_rejects_action_not_valid_for_kind() {
        let mut refs = ContextRefs::new();
        let s = refs
            .open_text("{\"a\":1}", ContextSource::Selection, false, false)
            .unwrap();
        assert_eq!(s.ref_.kind, ContextKind::Json);
        assert!(refs.authorize(Some(s.ref_.id), "copy").is_ok());
        let err = refs.authorize(Some(s.ref_.id), "open").unwrap_err();
        assert!(err.contains("不适用"), "{err}");
        // 文件的 preview 只适用 Image
        let mut refs2 = ContextRefs::new();
        let f = refs2
            .open_file("C:\\a\\x.pdf", ContextSource::PickedFile)
            .unwrap();
        assert_eq!(f.ref_.kind, ContextKind::File);
        let err = refs2.authorize(Some(f.ref_.id), "preview").unwrap_err();
        assert!(err.contains("不适用"), "{err}");
        assert!(refs2.authorize(Some(f.ref_.id), "open").is_ok());
    }

    #[test]
    fn file_session_marks_picked_source_and_kind() {
        let mut refs = ContextRefs::new();
        let img = refs.open_file("C:\\Pics\\a.png", ContextSource::PickedFile).unwrap();
        assert_eq!(img.ref_.kind, ContextKind::Image);
        assert_eq!(img.ref_.source, ContextSource::PickedFile);
        assert_eq!(img.summary().source, "picked_file");
        assert!(img.summary().actions.iter().any(|a| a == "preview"));
        assert!(refs.open_file("   ", ContextSource::PickedFile).is_none());
    }
}
