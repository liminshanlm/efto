//! 跨插件显式内容传递（单步、手动、不自动串联）。
//!
//! 设计要点（`docs/specs/2026-12-26-plugin-pipeline.md`）：
//! - **生产者主动提交**：插件 A 调用 `efto.pipeline.offer({ type, text | path, label? })`
//!   提交一个带类型的中间结果；宿主把它变成一条**一次性引用**（带会话与有效期）。
//! - **接收者清单声明接受类型**：插件 B 在 `efto-plugin.json` 的 `accepts` 里写自己接受
//!   哪些类型（`text` / `file` / `image`）。宿主按类型列出可选的下一步 —— 不匹配的插件不出现。
//! - **用户选择接收方**后才绑定「来源 / 目标 / 会话 / 引用」，接收时复核权限并**一次性消费**。
//! - **一次性**：消费、取消、停用、超时都让引用失效；**禁止跨插件重放**（引用只能从
//!   创建它的来源被领取，且被领取一次后就没了）。
//! - **正文不进日志**：引用只带不透明的 id 与类型；日志里只写 id / 类型 / 长度，不写内容。
//! - 文本上限 1 MiB；文件按授权引用读取（不复制、不移动原件）。

use serde::{Deserialize, Serialize};

/// 传递内容的类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentKind {
    /// 纯文本（≤ 1 MiB）
    Text,
    /// 文件（按授权路径引用，不改原件）
    File,
    /// 图片（按授权路径引用，不改原件）
    Image,
}

impl ContentKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ContentKind::Text => "text",
            ContentKind::File => "file",
            ContentKind::Image => "image",
        }
    }
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "text" => Some(ContentKind::Text),
            "file" => Some(ContentKind::File),
            "image" => Some(ContentKind::Image),
            _ => None,
        }
    }
    pub fn all() -> &'static [ContentKind] {
        &[ContentKind::Text, ContentKind::File, ContentKind::Image]
    }
}

/// 文本上限：1 MiB。
pub const MAX_TEXT_BYTES: usize = 1024 * 1024;

/// 引用有效期（秒）：60 秒后自动失效（spec 开放问题的默认方案）。
pub const REF_TTL_SECS: u64 = 60;

/// 一次提交的内容（给宿主，不入日志）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Text(String),
    /// 文件 / 图片：绝对路径（必须是插件已获授权的路径，或用户刚挑选/拖入的）
    Path(String),
}

impl Content {
    pub fn len_bytes(&self) -> usize {
        match self {
            Content::Text(t) => t.len(),
            Content::Path(p) => p.len(),
        }
    }
    pub fn kind(&self) -> ContentKind {
        match self {
            Content::Text(_) => ContentKind::Text,
            Content::Path(_) => ContentKind::File,
        }
    }
}

/// 一条待领取的中间结果（一次性引用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// 不透明的引用 id（宿主分配；前端与插件只见它）
    pub id: u64,
    /// 生产者插件 id
    pub from: String,
    /// 内容类型
    pub kind: ContentKind,
    /// 展示标签（**不含正文**；只用于"下一步"菜单里的说明）
    pub label: String,
    /// 正文长度（字节；日志与界面显示用，不含内容本身）
    pub bytes: usize,
    /// 创建时刻（Unix 秒）
    pub created_at: u64,
    /// 内容本体（**不参与序列化**、不进日志）
    pub content: Content,
}

impl Offer {
    /// 是否已过期（`now` 秒后超过 TTL）。
    pub fn expired(&self, now: u64) -> bool {
        now.saturating_sub(self.created_at) > REF_TTL_SECS
    }
}

/// 领取失败的原因（每一类都明确报错，不静默返回空）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TakeError {
    /// 引用不存在（已被消费 / 取消 / 从未创建）
    NotFound(u64),
    /// 引用已过期
    Expired(u64),
    /// 领取者不是「用户选定的接收方」
    NotTheReceiver { id: u64, receiver: String },
    /// 生产者与接收者相同（不允许插件把内容转给自己）
    SamePlugin(u64),
    /// 接收方没声明接受该类型
    KindNotAccepted { id: u64, receiver: String, kind: ContentKind },
    /// 接收方已被停用 / 卸载
    ReceiverDisabled(String),
    /// 内容超限（文本 > 1 MiB）
    TooLarge { bytes: usize, limit: usize },
    /// 内容不合法（空文本 / 非法路径）
    BadContent(String),
}

impl TakeError {
    pub fn message(&self) -> String {
        match self {
            TakeError::NotFound(id) => format!("引用 {id} 不存在（已消费、已取消或从未创建）"),
            TakeError::Expired(id) => format!("引用 {id} 已过期（超过 {REF_TTL_SECS} 秒），请重新提交"),
            TakeError::NotTheReceiver { id, receiver } => {
                format!("引用 {id} 不是提供给 {receiver} 的：跨插件重放被拒绝")
            }
            TakeError::SamePlugin(id) => format!("引用 {id} 不能由生产者自己领取"),
            TakeError::KindNotAccepted { receiver, kind, .. } => format!(
                "插件 {receiver} 没有声明接受 {} 类型的内容",
                kind.as_str()
            ),
            TakeError::ReceiverDisabled(p) => format!("接收方 {p} 已停用或卸载，传递已拒绝"),
            TakeError::TooLarge { bytes, limit } => {
                format!("内容过大：{bytes} 字节，上限 {limit} 字节（1 MiB）")
            }
            TakeError::BadContent(why) => format!("内容不合法: {why}"),
        }
    }
}

/// 接收方清单声明：插件在 `efto-plugin.json` 里写 `accepts: ["text", "file"]`。
///
/// 未知取值**明确拒绝**（不静默忽略）；空数组/缺失 = 不接受任何传递（不会出现在下一步菜单）。
pub fn parse_accepts(raw: &[String]) -> Result<Vec<ContentKind>, String> {
    let mut out: Vec<ContentKind> = Vec::new();
    for item in raw {
        let k = ContentKind::parse(item).ok_or_else(|| {
            format!(
                "未知的 accepts 取值: {item}（允许: text / file / image）"
            )
        })?;
        if !out.contains(&k) {
            out.push(k);
        }
    }
    out.sort();
    Ok(out)
}

/// 一次提交的校验：类型合法、内容合法、不超限。
pub fn validate_offer(kind: ContentKind, content: &Content) -> Result<(), TakeError> {
    match content {
        Content::Text(t) => {
            if kind != ContentKind::Text {
                return Err(TakeError::BadContent(format!(
                    "声明的类型是 {}，但内容是文本",
                    kind.as_str()
                )));
            }
            if t.is_empty() {
                return Err(TakeError::BadContent("文本不能为空".into()));
            }
            if t.len() > MAX_TEXT_BYTES {
                return Err(TakeError::TooLarge {
                    bytes: t.len(),
                    limit: MAX_TEXT_BYTES,
                });
            }
            Ok(())
        }
        Content::Path(p) => {
            if kind == ContentKind::Text {
                return Err(TakeError::BadContent(
                    "声明的类型是 text，但内容是路径".into(),
                ));
            }
            if p.trim().is_empty() {
                return Err(TakeError::BadContent("路径不能为空".into()));
            }
            Ok(())
        }
    }
}

/// 提交表：当前待领取的引用（同一时刻只保留最近一次提交；新提交替换旧的）。
///
/// 为什么只留一条：这是**单步**手动传递 —— 用户从 A 的结果里选一步交给 B，
/// 不需要队列。留多条只会扩大"重放"的机会。
#[derive(Debug, Default)]
pub struct OfferBoard {
    next_id: u64,
    current: Option<Offer>,
    /// 当前引用被指定的接收方（由用户选择接收方时绑定）
    receiver: Option<String>,
}

/// 提交结果：引用 id + 可按类型接的接收方（由调用方按清单过滤）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferHandle {
    pub id: u64,
    pub kind: ContentKind,
    pub bytes: usize,
}

impl OfferBoard {
    pub fn new() -> Self {
        Self::default()
    }

    /// 提交一个内容：替换旧的引用（旧的立即失效），返回新引用 id。
    pub fn offer(
        &mut self,
        from: &str,
        kind: ContentKind,
        content: Content,
        label: &str,
        now: u64,
    ) -> Result<OfferHandle, TakeError> {
        validate_offer(kind, &content)?;
        let id = self.next_id + 1;
        self.next_id = id;
        let bytes = content.len_bytes();
        self.current = Some(Offer {
            id,
            from: from.to_string(),
            kind,
            label: label.to_string(),
            bytes,
            created_at: now,
            content,
        });
        // 新提交：接收方要重新选（旧的绑定随旧引用一起失效）
        self.receiver = None;
        Ok(OfferHandle { id, kind, bytes })
    }

    /// 当前引用（过期则顺手清掉）。
    pub fn current(&mut self, now: u64) -> Option<&Offer> {
        if self.current.as_ref().map(|o| o.expired(now)).unwrap_or(false) {
            self.current = None;
            self.receiver = None;
        }
        self.current.as_ref()
    }

    /// 当前引用的 id（无则 None）；过期会自动清掉。
    pub fn current_id(&mut self, now: u64) -> Option<u64> {
        self.current(now).map(|o| o.id)
    }

    /// 用户选定接收方：绑定「来源 / 目标 / 引用」。
    ///
    /// 拒绝：引用不存在/过期、接收方与生产者相同、接收方不接受该类型、接收方未启用。
    pub fn bind_receiver(
        &mut self,
        id: u64,
        receiver: &str,
        receiver_accepts: &[ContentKind],
        receiver_enabled: bool,
        now: u64,
    ) -> Result<(), TakeError> {
        if !receiver_enabled {
            return Err(TakeError::ReceiverDisabled(receiver.to_string()));
        }
        let Some(offer) = self.current(now).cloned() else {
            return Err(TakeError::NotFound(id));
        };
        if offer.id != id {
            return Err(TakeError::NotFound(id));
        }
        if offer.from == receiver {
            return Err(TakeError::SamePlugin(id));
        }
        if !receiver_accepts.contains(&offer.kind) {
            return Err(TakeError::KindNotAccepted {
                id,
                receiver: receiver.to_string(),
                kind: offer.kind,
            });
        }
        self.receiver = Some(receiver.to_string());
        Ok(())
    }

    /// 领取（一次性消费）：只有**被绑定的接收方**能领，领完引用即失效。
    ///
    /// 拒绝：引用不存在/过期、领取者不是绑定接收方（跨插件重放）、接收方没声明接受。
    pub fn take(
        &mut self,
        id: u64,
        receiver: &str,
        receiver_accepts: &[ContentKind],
        now: u64,
    ) -> Result<(ContentKind, Content), TakeError> {
        let Some(offer) = self.current(now).cloned() else {
            return Err(TakeError::NotFound(id));
        };
        if offer.id != id {
            return Err(TakeError::NotFound(id));
        }
        let bound = self.receiver.clone();
        if bound.as_deref() != Some(receiver) {
            return Err(TakeError::NotTheReceiver {
                id,
                receiver: receiver.to_string(),
            });
        }
        if !receiver_accepts.contains(&offer.kind) {
            return Err(TakeError::KindNotAccepted {
                id,
                receiver: receiver.to_string(),
                kind: offer.kind,
            });
        }
        // 一次性：消费后引用与绑定一起清掉（再领就是 NotFound，禁止重放）
        let kind = offer.kind;
        let content = offer.content.clone();
        self.current = None;
        self.receiver = None;
        Ok((kind, content))
    }

    /// 取消当前引用（用户取消 / 关闭下一步菜单）。
    pub fn cancel(&mut self) -> Option<u64> {
        let id = self.current.as_ref().map(|o| o.id);
        self.current = None;
        self.receiver = None;
        id
    }

    /// 插件停用/卸载时清掉它提交的引用（避免"生产者已经没了还能被领"）。
    pub fn drop_from(&mut self, plugin: &str) -> Option<u64> {
        if self.current.as_ref().map(|o| o.from == plugin).unwrap_or(false) {
            let id = self.current.as_ref().unwrap().id;
            self.current = None;
            self.receiver = None;
            return Some(id);
        }
        None
    }

    /// 过期清理（宿主定时器调用）。
    pub fn expire(&mut self, now: u64) -> Option<u64> {
        if self.current.as_ref().map(|o| o.expired(now)).unwrap_or(false) {
            let id = self.current.as_ref().unwrap().id;
            self.current = None;
            self.receiver = None;
            return Some(id);
        }
        None
    }

    /// 当前是否有一条可领取的引用，以及它被绑定的接收方。
    pub fn state(&self) -> (Option<u64>, Option<String>) {
        (
            self.current.as_ref().map(|o| o.id),
            self.receiver.clone(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board_with_text() -> (OfferBoard, u64) {
        let mut b = OfferBoard::new();
        let h = b
            .offer(
                "producer",
                ContentKind::Text,
                Content::Text("hello".into()),
                "一段文本",
                100,
            )
            .unwrap();
        (b, h.id)
    }

    #[test]
    fn offer_validate_and_kind_roundtrip() {
        for k in ContentKind::all() {
            assert_eq!(ContentKind::parse(k.as_str()), Some(*k));
        }
        assert!(ContentKind::parse("video").is_none());
        // 类型与内容不一致要拒绝
        let mut b = OfferBoard::new();
        let e = b
            .offer("a", ContentKind::File, Content::Text("x".into()), "", 1)
            .unwrap_err();
        assert!(matches!(e, TakeError::BadContent(_)), "{e:?}");
        let e = b
            .offer("a", ContentKind::Text, Content::Path("C:/x".into()), "", 1)
            .unwrap_err();
        assert!(matches!(e, TakeError::BadContent(_)), "{e:?}");
        // 空文本拒绝
        let e = b
            .offer("a", ContentKind::Text, Content::Text(String::new()), "", 1)
            .unwrap_err();
        assert!(matches!(e, TakeError::BadContent(_)), "{e:?}");
        // 超 1 MiB 拒绝
        let big = "x".repeat(MAX_TEXT_BYTES + 1);
        let e = b
            .offer("a", ContentKind::Text, Content::Text(big), "", 1)
            .unwrap_err();
        assert!(matches!(e, TakeError::TooLarge { .. }), "{e:?}");
        assert!(e.message().contains("1 MiB"), "{}", e.message());
        // 恰好 1 MiB 接受
        let ok = "x".repeat(MAX_TEXT_BYTES);
        assert!(b
            .offer("a", ContentKind::Text, Content::Text(ok), "", 1)
            .is_ok());
    }

    #[test]
    fn accepts_declaration_parses_and_rejects_unknown() {
        assert_eq!(parse_accepts(&[]).unwrap(), vec![]);
        let list = parse_accepts(&["text".into(), "FILE".into(), "text".into()]).unwrap();
        assert_eq!(list, vec![ContentKind::Text, ContentKind::File]);
        let e = parse_accepts(&["video".into()]).unwrap_err();
        assert!(e.contains("未知的 accepts"), "{e}");
        assert!(e.contains("text"), "{e}");
    }

    #[test]
    fn one_receiver_only_and_single_consumption() {
        let (mut b, id) = board_with_text();
        let all = [ContentKind::Text, ContentKind::File, ContentKind::Image];
        // 绑定 B（接受 text）
        b.bind_receiver(id, "consumer-b", &[ContentKind::Text], true, 101)
            .unwrap();
        // 领取一次成功，原文完整
        let (kind, content) = b.take(id, "consumer-b", &[ContentKind::Text], 102).unwrap();
        assert_eq!(kind, ContentKind::Text);
        assert_eq!(content, Content::Text("hello".into()));
        // 再领：NotFound（一次性，禁止重放）
        let e = b.take(id, "consumer-b", &[ContentKind::Text], 103).unwrap_err();
        assert!(matches!(e, TakeError::NotFound(_)), "{e:?}");
    }

    #[test]
    fn non_matching_consumer_cannot_be_bound_or_take() {
        let (mut b, id) = board_with_text();
        // C 不接受 text：绑定直接拒绝
        let e = b
            .bind_receiver(id, "consumer-c", &[ContentKind::File], true, 101)
            .unwrap_err();
        assert!(matches!(e, TakeError::KindNotAccepted { .. }), "{e:?}");
        // 绑定给 B 后，C 去领 → NotTheReceiver（跨插件重放被拒）
        b.bind_receiver(id, "consumer-b", &[ContentKind::Text], true, 101)
            .unwrap();
        let e = b.take(id, "consumer-c", &[ContentKind::Text], 102).unwrap_err();
        assert!(matches!(e, TakeError::NotTheReceiver { .. }), "{e:?}");
        assert!(e.message().contains("重放被拒绝"), "{}", e.message());
        // 生产者自己领也拒绝
        let e = b.take(id, "producer", &[ContentKind::Text], 102).unwrap_err();
        assert!(matches!(e, TakeError::NotTheReceiver { .. }), "{e:?}");
    }

    #[test]
    fn same_plugin_cannot_bind_itself() {
        let (mut b, id) = board_with_text();
        let e = b
            .bind_receiver(id, "producer", &[ContentKind::Text], true, 101)
            .unwrap_err();
        assert!(matches!(e, TakeError::SamePlugin(_)), "{e:?}");
    }

    #[test]
    fn expiry_and_cancel_invalidate_the_reference() {
        let (mut b, id) = board_with_text();
        // 超 TTL（60 秒）→ 过期
        assert!(b.current(100 + REF_TTL_SECS).is_some(), "刚好 60 秒仍有效");
        assert!(b.current(100 + REF_TTL_SECS + 1).is_none(), "超过 60 秒失效");
        let e = b
            .bind_receiver(id, "consumer-b", &[ContentKind::Text], true, 200)
            .unwrap_err();
        assert!(matches!(e, TakeError::NotFound(_) | TakeError::Expired(_)), "{e:?}");
        // 取消：引用清掉
        let (mut b, id) = board_with_text();
        assert_eq!(b.cancel(), Some(id));
        assert_eq!(b.cancel(), None);
        assert!(b.take(id, "consumer-b", &[ContentKind::Text], 102).is_err());
    }

    #[test]
    fn new_offer_replaces_old_and_clears_receiver_binding() {
        let (mut b, id1) = board_with_text();
        b.bind_receiver(id1, "consumer-b", &[ContentKind::Text], true, 101)
            .unwrap();
        // 新提交替换旧引用；旧 id 立即失效
        let h2 = b
            .offer(
                "producer",
                ContentKind::Text,
                Content::Text("second".into()),
                "",
                102,
            )
            .unwrap();
        assert!(h2.id > id1);
        assert!(b.take(id1, "consumer-b", &[ContentKind::Text], 103).is_err());
        // 新引用要重新绑定接收方（旧绑定不继承）
        let e = b.take(h2.id, "consumer-b", &[ContentKind::Text], 103).unwrap_err();
        assert!(matches!(e, TakeError::NotTheReceiver { .. }), "{e:?}");
    }

    #[test]
    fn disabled_receiver_and_producer_unload_clean_up() {
        let (mut b, id) = board_with_text();
        // 接收方被停用 → 绑定拒绝
        let e = b
            .bind_receiver(id, "consumer-b", &[ContentKind::Text], false, 101)
            .unwrap_err();
        assert!(matches!(e, TakeError::ReceiverDisabled(_)), "{e:?}");
        // 生产者停用/卸载 → 它的引用被清掉
        assert_eq!(b.drop_from("producer"), Some(id));
        assert!(b.current(102).is_none());
    }

    #[test]
    fn file_and_image_offers_keep_the_original_path_untouched() {
        let mut b = OfferBoard::new();
        let path = "C:/data/report.pdf";
        let h = b
            .offer(
                "producer",
                ContentKind::File,
                Content::Path(path.into()),
                "report.pdf",
                10,
            )
            .unwrap();
        b.bind_receiver(h.id, "consumer-b", &[ContentKind::File], true, 11)
            .unwrap();
        let (kind, content) = b.take(h.id, "consumer-b", &[ContentKind::File], 12).unwrap();
        assert_eq!(kind, ContentKind::File);
        // 传递只带路径引用：原路径字面一致，不做复制/移动/改写
        assert_eq!(content, Content::Path(path.into()));
        // 图片同理
        let h = b
            .offer(
                "producer",
                ContentKind::Image,
                Content::Path("C:/data/shot.png".into()),
                "shot.png",
                20,
            )
            .unwrap();
        b.bind_receiver(h.id, "consumer-b", &[ContentKind::Image], true, 21)
            .unwrap();
        let (kind, content) = b.take(h.id, "consumer-b", &[ContentKind::Image], 22).unwrap();
        assert_eq!(kind, ContentKind::Image);
        assert_eq!(content, Content::Path("C:/data/shot.png".into()));
    }
}
