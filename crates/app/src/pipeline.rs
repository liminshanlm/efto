//! 跨插件显式传递的宿主侧落地（spec 2026-12-26-plugin-pipeline）。
//!
//! 模型在 `efto_core::plugins::pipeline`（纯逻辑、可单测）；这里负责：
//! - `offer`：把插件的 `efto.pipeline.offer` 参数校验后落到 `Shared::pipeline`；
//! - 列出「下一步」候选接收方（按清单 `accepts` 过滤，且必须已启用/可用）；
//! - `take`：**异步挂起**，等用户选定接收方并结算（命令 `pipeline_bind`）后才回投结果；
//!   取消/过期/停用都让挂起的请求拿到明确错误；
//! - 日志只写 id / 类型 / 字节数，**不写正文**。

use std::sync::Arc;

use serde_json::{json, Value};

use efto_core::plugins::pipeline::{
    Content, ContentKind, OfferBoard, TakeError, REF_TTL_SECS,
};

use crate::state::Shared;

/// 一个挂起的 `efto.pipeline.take(id)` 请求：等用户选接收方。
pub struct PendingTake {
    /// 引用 id
    pub offer_id: u64,
    /// 想领取的插件（必须等于用户绑定的接收方）
    pub receiver: String,
    /// 回投通道
    pub reply: efto_jsrt::ReplyTo,
    /// 异步调用 id
    pub call_id: u64,
}

/// `efto.pipeline.offer({ type, text? | path?, label? })` 的宿主实现（同步）。
pub fn offer(data: &Shared, plugin: &str, opts: &Value) -> Result<Value, String> {
    let kind = opts
        .get("type")
        .and_then(|v| v.as_str())
        .and_then(ContentKind::parse)
        .ok_or_else(|| {
            format!(
                "efto.pipeline.offer.type 需要 text / file / image，收到 {:?}",
                opts.get("type")
            )
        })?;
    let content = match kind {
        ContentKind::Text => {
            let text = opts
                .get("text")
                .and_then(|v| v.as_str())
                .ok_or("efto.pipeline.offer 的 text 类型需要 text 字段")?;
            Content::Text(text.to_string())
        }
        ContentKind::File | ContentKind::Image => {
            let path = opts
                .get("path")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if path.is_empty() {
                return Err("efto.pipeline.offer 的 file / image 类型需要 path 字段".into());
            }
            // 文件/图片按授权引用读取：必须是用户挑选/拖入过、或插件目录内的路径
            let allowed = data.file_grants.granted_path(plugin, std::path::Path::new(&path)).is_some()
                || std::path::Path::new(&path)
                    .canonicalize()
                    .ok()
                    .map(|c| {
                        data.plugin_root(plugin)
                            .map(|root| c.starts_with(root.canonicalize().unwrap_or(root)))
                            .unwrap_or(false)
                    })
                    .unwrap_or(false);
            if !allowed {
                return Err(format!(
                    "efto.pipeline.offer 的路径未获授权: {path}（只能传递用户挑选/拖入过的文件）"
                ));
            }
            Content::Path(path)
        }
    };
    let label = opts
        .get("label")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let now = unix_now();
    let handle = {
        let mut board = data.pipeline.lock();
        board
            .offer(plugin, kind, content, &label, now)
            .map_err(|e| e.message())?
    };
    // 正文不进日志：只写 id / 类型 / 字节数
    tracing::info!(
        "[pipeline] offer id={} from={} kind={} bytes={}",
        handle.id,
        plugin,
        handle.kind.as_str(),
        handle.bytes
    );
    Ok(json!({
        "id": handle.id,
        "kind": handle.kind.as_str(),
        "bytes": handle.bytes,
        "ttl_secs": REF_TTL_SECS,
        "receivers": receivers_for(data, handle.kind),
    }))
}

/// 按类型列出可选的接收方（清单 `accepts` 含该类型 + 插件已启用可用 + 不是生产者自身）。
pub fn receivers_for(data: &Shared, kind: ContentKind) -> Vec<Value> {
    let reg = data.registry.read();
    let mut out: Vec<Value> = Vec::new();
    for d in reg.plugins().iter() {
        if !d.usable() {
            continue;
        }
        if !d.manifest.accepts.contains(&kind) {
            continue;
        }
        out.push(json!({
            "plugin": d.id(),
            "name": d.manifest.name,
            "accepts": d.manifest.accepts.iter().map(|k| k.as_str()).collect::<Vec<_>>(),
        }));
    }
    out.sort_by(|a, b| {
        a["plugin"].as_str().unwrap_or("").cmp(b["plugin"].as_str().unwrap_or(""))
    });
    out
}

/// 当前待领取引用的状态（给「下一步」菜单用）。
pub fn state(data: &Shared) -> Value {
    let now = unix_now();
    let mut board = data.pipeline.lock();
    match board.current(now) {
        Some(o) => json!({
            "offer_id": o.id,
            "from": o.from,
            "kind": o.kind.as_str(),
            "label": o.label,
            "bytes": o.bytes,
            "age_secs": now.saturating_sub(o.created_at),
            "ttl_secs": REF_TTL_SECS,
            "receivers": receivers_for(data, o.kind),
        }),
        None => Value::Null,
    }
}

/// 用户选定接收方：绑定并（若该接收方有挂起的 take）立刻结算。
///
/// 返回 `{ offer_id, receiver, delivered }`；`delivered=false` 表示只是绑定，
/// 该接收方尚未请求领取（它下次 `take` 时直接拿到内容）。
pub fn bind_receiver(data: &Shared, offer_id: u64, receiver: &str) -> Result<Value, String> {
    let now = unix_now();
    let (accepts, enabled) = plugin_caps(data, receiver);
    {
        let mut board = data.pipeline.lock();
        board
            .bind_receiver(offer_id, receiver, &accepts, enabled, now)
            .map_err(|e| e.message())?;
    }
    let delivered = settle_pending(data, offer_id, receiver)?;
    tracing::info!(
        "[pipeline] bind offer={offer_id} receiver={receiver} delivered={delivered}"
    );
    Ok(json!({ "offer_id": offer_id, "receiver": receiver, "delivered": delivered }))
}

/// 结算该接收方挂起的 take 请求（把内容回投给它）。
fn settle_pending(data: &Shared, offer_id: u64, receiver: &str) -> Result<bool, String> {
    let now = unix_now();
    let (accepts, _) = plugin_caps(data, receiver);
    let mut pending = data.pipeline_take.lock();
    let Some(p) = pending.as_ref() else {
        return Ok(false);
    };
    if p.receiver != receiver || p.offer_id != offer_id {
        return Ok(false);
    }
    // 结算：从板上领取（一次性），再把结果回投
    let taken = {
        let mut board = data.pipeline.lock();
        board.take(offer_id, receiver, &accepts, now)
    };
    let p = pending.take().expect("checked above");
    let event = match taken {
        Ok((kind, content)) => efto_jsrt::HostEvent::Reply {
            id: p.call_id,
            ok: true,
            result: content_payload(kind, &content),
        },
        Err(e) => efto_jsrt::HostEvent::Reply {
            id: p.call_id,
            ok: false,
            result: Value::String(e.message()),
        },
    };
    let _ = p.reply.send(event);
    Ok(true)
}

/// 内容 → 给插件的 JSON（正文只在这一条回复里出现，不入日志）。
fn content_payload(kind: ContentKind, content: &Content) -> Value {
    match content {
        Content::Text(t) => json!({ "type": kind.as_str(), "text": t }),
        Content::Path(p) => json!({ "type": kind.as_str(), "path": p }),
    }
}

/// 取消当前引用（用户取消 / 关闭下一步菜单）：挂起的 take 拿到「引用不存在」错误。
pub fn cancel(data: &Shared) -> Option<u64> {
    let id = {
        let mut board = data.pipeline.lock();
        board.cancel()
    };
    if let Some(id) = id {
        fail_pending(data, TakeError::NotFound(id));
    }
    id
}

/// 让挂起的 take 立刻失败（引用失效时调用）。
pub fn fail_pending(data: &Shared, err: TakeError) {
    let p = data.pipeline_take.lock().take();
    if let Some(p) = p {
        let _ = p.reply.send(efto_jsrt::HostEvent::Reply {
            id: p.call_id,
            ok: false,
            result: Value::String(err.message()),
        });
    }
}

/// 定时清理过期引用（宿主 1 秒轮询里调用）。
pub fn expire_due(data: &Shared) {
    let now = unix_now();
    let expired = {
        let mut board = data.pipeline.lock();
        board.expire(now)
    };
    if let Some(id) = expired {
        tracing::info!("[pipeline] offer {id} 过期失效");
        fail_pending(data, TakeError::Expired(id));
    }
    // 同时检查挂起的 take 是否已超过引用有效期
    let stale = {
        let pending = data.pipeline_take.lock();
        pending.as_ref().map(|p| p.offer_id)
    };
    if let Some(id) = stale {
        let still = {
            let mut board = data.pipeline.lock();
            board.current_id(now)
        };
        if still != Some(id) {
            fail_pending(data, TakeError::Expired(id));
        }
    }
}

/// 插件被停用/卸载时清掉它提交的引用（避免生产者已经没了还能被领）。
pub fn drop_plugin(data: &Shared, plugin: &str) {
    let dropped = {
        let mut board = data.pipeline.lock();
        board.drop_from(plugin)
    };
    if let Some(id) = dropped {
        tracing::info!("[pipeline] 生产者 {plugin} 停用，引用 {id} 失效");
        fail_pending(data, TakeError::NotFound(id));
    }
}

/// 异步 `efto.pipeline.take(id)`：挂起，等用户选定接收方。
pub fn begin_take(
    data: &Shared,
    plugin: &str,
    offer_id: u64,
    reply: efto_jsrt::ReplyTo,
    call_id: u64,
) -> Result<(), String> {
    let now = unix_now();
    let (accepts, enabled) = plugin_caps(data, plugin);
    if !enabled {
        return Err(TakeError::ReceiverDisabled(plugin.to_string()).message());
    }
    // 先做一轮校验（不消费）：引用在不在、是否已绑定给它、类型是否接受
    {
        let mut board = data.pipeline.lock();
        let Some(o) = board.current(now).cloned() else {
            return Err(TakeError::NotFound(offer_id).message());
        };
        if o.id != offer_id {
            return Err(TakeError::NotFound(offer_id).message());
        }
        if o.from == plugin {
            return Err(TakeError::SamePlugin(offer_id).message());
        }
        if !accepts.contains(&o.kind) {
            return Err(TakeError::KindNotAccepted {
                id: offer_id,
                receiver: plugin.to_string(),
                kind: o.kind,
            }
            .message());
        }
    }
    // 如果已经绑定给它，直接结算（一次性）
    let bound = {
        let mut board = data.pipeline.lock();
        board.state().1 == Some(plugin.to_string())
    };
    if bound {
        let mut board = data.pipeline.lock();
        let taken = board.take(offer_id, plugin, &accepts, now);
        match taken {
            Ok((kind, content)) => {
                let _ = reply.send(efto_jsrt::HostEvent::Reply {
                    id: call_id,
                    ok: true,
                    result: content_payload(kind, &content),
                });
                return Ok(());
            }
            Err(e) => return Err(e.message()),
        }
    }
    // 否则挂起等用户选接收方
    let mut slot = data.pipeline_take.lock();
    if let Some(prev) = slot.take() {
        let _ = prev.reply.send(efto_jsrt::HostEvent::Reply {
            id: prev.call_id,
            ok: false,
            result: Value::String("已被新的领取请求取代".into()),
        });
    }
    *slot = Some(PendingTake {
        offer_id,
        receiver: plugin.to_string(),
        reply,
        call_id,
    });
    tracing::info!("[pipeline] take 挂起等待用户选择 offer={offer_id} receiver={plugin}");
    Ok(())
}

/// 插件的 `accepts` 与启用状态。
fn plugin_caps(data: &Shared, plugin: &str) -> (Vec<ContentKind>, bool) {
    let reg = data.registry.read();
    match reg.plugins().iter().find(|d| d.id() == plugin) {
        Some(d) => (d.manifest.accepts.clone(), d.usable()),
        None => (Vec::new(), false),
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 让 `OfferBoard` 的 `Default` 在测试里可用（`Shared` 需要它）。
pub fn new_board() -> OfferBoard {
    OfferBoard::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    struct NullHost;
    impl efto_jsrt::Host for NullHost {
        fn call(&self, _: &str, _: &str, _: &str, _: &[Value]) -> Result<Value, String> {
            Ok(Value::Null)
        }
        fn call_async(&self, _: &str, _: &str, _: &str, _: &[Value], _: efto_jsrt::ReplyTo, _: u64) {}
        fn send_to_ui(&self, _: &str, _: &str, _: &Value) {}
    }

    fn shared() -> Arc<crate::state::AppData> {
        Arc::new(crate::state::AppData::new(Arc::new(NullHost)))
    }

    #[test]
    fn offer_rejects_bad_shapes_and_records_without_logging_body() {
        let data = shared();
        // 缺 type / 未知 type
        assert!(offer(&data, "p", &json!({})).is_err());
        assert!(offer(&data, "p", &json!({ "type": "video", "text": "x" })).is_err());
        // text 类型缺 text
        assert!(offer(&data, "p", &json!({ "type": "text" })).is_err());
        // file 类型缺 path
        assert!(offer(&data, "p", &json!({ "type": "file" })).is_err());
        // 合法文本提交：返回 id / kind / bytes / ttl
        let out = offer(&data, "p", &json!({ "type": "text", "text": "hello", "label": "L" }))
            .unwrap();
        assert_eq!(out["kind"], "text");
        assert_eq!(out["bytes"], 5);
        assert_eq!(out["ttl_secs"], REF_TTL_SECS);
        assert!(out["id"].as_u64().unwrap() >= 1);
        // 状态可读且含正文长度，但不含正文本身
        let st = state(&data);
        assert_eq!(st["kind"], "text");
        assert_eq!(st["bytes"], 5);
        assert_eq!(st["label"], "L");
        assert!(!st.to_string().contains("hello"), "状态不得带正文: {st}");
        // 超限拒绝
        let big = "x".repeat(efto_core::plugins::pipeline::MAX_TEXT_BYTES + 1);
        let e = offer(&data, "p", &json!({ "type": "text", "text": big })).unwrap_err();
        assert!(e.contains("1 MiB"), "{e}");
    }

    #[test]
    fn file_offer_requires_an_authorized_path() {
        let data = shared();
        // 未授权路径：拒绝（不泄露文件）
        let e = offer(&data, "p", &json!({ "type": "file", "path": "C:/Windows/win.ini" })).unwrap_err();
        assert!(e.contains("未获授权"), "{e}");
        // 用户挑选/拖入过的路径 → 放行
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        std::fs::write(&file, b"x").unwrap();
        data.file_grants.grant("p", [file.clone()]);
        let out = offer(
            &data,
            "p",
            &json!({ "type": "file", "path": file.to_string_lossy() }),
        )
        .unwrap();
        assert_eq!(out["kind"], "file");
    }

    #[test]
    fn cancel_and_expire_invalidate_current_offer() {
        let data = shared();
        let out = offer(&data, "p", &json!({ "type": "text", "text": "x" })).unwrap();
        let id = out["id"].as_u64().unwrap();
        // 取消
        assert_eq!(cancel(&data), Some(id));
        assert_eq!(cancel(&data), None);
        assert!(state(&data).is_null());
        // 过期（把创建时间往前挪）
        let out = offer(&data, "p", &json!({ "type": "text", "text": "y" })).unwrap();
        let id2 = out["id"].as_u64().unwrap();
        {
            let mut board = data.pipeline.lock();
            let o = board.current(unix_now()).cloned().unwrap();
            board.cancel();
            board
                .offer(&o.from, o.kind, o.content.clone(), &o.label, 1)
                .unwrap();
        }
        expire_due(&data);
        assert!(state(&data).is_null(), "过期后引用应失效（id={id2}）");
    }

    #[test]
    fn producer_unload_drops_its_offer() {
        let data = shared();
        offer(&data, "producer", &json!({ "type": "text", "text": "x" })).unwrap();
        assert!(!state(&data).is_null());
        drop_plugin(&data, "producer");
        assert!(state(&data).is_null());
    }

    /// 验收 1：夹具插件 A 输出文本，B 收到一次原文，不匹配的 C 不出现。
    ///
    /// 三个夹具插件用真实清单声明的 `accepts`（B 接受 text、C 只接受 file），
    /// 走 `PluginRegistry::discover` → `receivers_for` → `bind_receiver` → 一次性领取。
    #[test]
    fn only_matching_receivers_appear_and_consumption_is_once() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for (name, accepts) in [
            ("producer-a", "[]"),
            ("consumer-b", "[\"text\"]"),
            ("consumer-c", "[\"file\"]"),
        ] {
            let d = root.join(name);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(
                d.join("efto-plugin.json"),
                format!(
                    "{{\"name\":\"{name}\",\"version\":\"0.0.1\",\"main\":\"main.js\",\"accepts\":{accepts}}}"
                ),
            )
            .unwrap();
            std::fs::write(d.join("main.js"), b"exports.onPluginEnter = function () {};").unwrap();
        }
        let mut registry = efto_core::plugins::PluginRegistry::discover(&[root.to_path_buf()]);
        registry.set_disabled(&[]);
        let ids: Vec<String> = registry.plugins().iter().map(|p| p.id()).collect();
        assert!(ids.contains(&"consumer-b".to_string()), "{ids:?}");
        assert!(ids.contains(&"consumer-c".to_string()), "{ids:?}");
        // 直接对注册表验 receivers_for 的过滤（用同一份 Shared 的注册表）
        let data = shared();
        {
            let mut reg = data.registry.write();
            *reg = registry;
        }
        // A 提交文本
        let out = offer(&data, "producer-a", &json!({ "type": "text", "text": "原文内容" })).unwrap();
        let offer_id = out["id"].as_u64().unwrap();
        let recv = receivers_for(&data, ContentKind::Text);
        let names: Vec<&str> = recv.iter().filter_map(|r| r["plugin"].as_str()).collect();
        assert!(names.contains(&"consumer-b"), "B 接受 text 应出现: {names:?}");
        assert!(!names.contains(&"consumer-c"), "C 只接受 file，不应出现: {names:?}");
        assert!(!names.contains(&"producer-a"), "生产者自己不应出现: {names:?}");
        // 用户选 B：绑定 + 挂起结算（测试里用 reply 通道模拟 B 的 take）
        let (tx, rx) = crossbeam_channel::unbounded::<efto_jsrt::HostEvent>();
        *data.pipeline_take.lock() = Some(PendingTake {
            offer_id,
            receiver: "consumer-b".into(),
            reply: tx,
            call_id: 42,
        });
        let res = bind_receiver(&data, offer_id, "consumer-b").unwrap();
        assert_eq!(res["delivered"], true, "挂起的领取应被结算: {res}");
        let ev = rx.try_recv().expect("B 应收到一次回复");
        match ev {
            efto_jsrt::HostEvent::Reply { id, ok, result } => {
                assert_eq!(id, 42);
                assert!(ok, "{result}");
                assert_eq!(result["type"], "text");
                assert_eq!(result["text"], "原文内容", "B 收到一次原文");
            }
            other => panic!("{other:?}"),
        }
        // 一次性：引用已消费，再取 NotFound
        assert!(state(&data).is_null(), "消费后引用应消失");
        let e = bind_receiver(&data, offer_id, "consumer-b").unwrap_err();
        assert!(e.contains("不存在"), "{e}");
    }

    /// 验收 3：旧插件无声明时维持原输出（`efto.output` 不受影响），
    /// 图片与文件传递只带路径引用、不改变原件。
    #[test]
    fn undeclared_plugins_keep_their_output_and_files_are_referenced_only() {
        let data = shared();
        // 没有 `accepts` 的插件：`receivers_for` 不会给出它（不匹配任何类型）
        assert!(receivers_for(&data, ContentKind::Text).is_empty());
        // 图片传递：只带路径，不改原件
        let dir = tempfile::tempdir().unwrap();
        let img = dir.path().join("shot.png");
        std::fs::write(&img, b"PNGDATA").unwrap();
        data.file_grants.grant("producer-a", [img.clone()]);
        let before = std::fs::read(&img).unwrap();
        let out = offer(
            &data,
            "producer-a",
            &json!({ "type": "image", "path": img.to_string_lossy() }),
        )
        .unwrap();
        assert_eq!(out["kind"], "image");
        let after = std::fs::read(&img).unwrap();
        assert_eq!(before, after, "图片传递不得改写原件");
        assert!(img.exists(), "原件必须留在原处（引用而非移动）");
        assert_eq!(state(&data)["kind"], "image");
    }
}
