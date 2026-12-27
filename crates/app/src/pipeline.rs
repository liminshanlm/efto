//! 跨插件显式传递的宿主侧落地（spec 2026-12-26-plugin-pipeline / 2026-12-27-pipeline-next-menu）。
//!
//! 模型在 `efto_core::plugins::pipeline`（纯逻辑、可单测）；这里负责：
//! - `offer`：把插件的 `efto.pipeline.offer` 参数校验后落到 `Shared::pipeline`；
//! - 列出「下一步」候选接收方（按清单 `accepts` 过滤，且必须已启用/可用/有后端入口）；
//! - `bind_for_launch`：用户选定接收方 → 宿主复核来源 / 接收方 / 权限 → 绑定 → 按既有插件生命周期
//!   以 `cmd = "pipeline:take"`、`payload = 引用 id` 唤起目标**一次**（契约见 docs/plugin-development.md）；
//! - `take`：**异步挂起**，等用户选定接收方并结算后才回投结果；取消 / 过期 / 停用 / 撤权 / 启动失败
//!   都会释放引用并让挂起的请求拿到明确错误；
//! - 每次状态变化向主窗口发 `pipeline:changed` 事件（**永不含正文与路径**）；
//! - 日志只写 id / 类型 / 字节数，**不写正文**。

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, Weak};

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use efto_core::plugins::pipeline::{Content, ContentKind, TakeError, REF_TTL_SECS};
use efto_core::plugins::Permission;

use crate::state::Shared;

/// 「下一步」的接收入口：用户选定接收方后，宿主以
/// `onPluginEnter({ code: "pipeline:take", payload: "<引用 id>" })` 唤起接收插件一次。
pub const TAKE_CMD: &str = "pipeline:take";

/// 主窗口监听的刷新事件名。
pub const CHANGED_EVENT: &str = "pipeline:changed";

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

/// 宿主侧补充记账（不改 `AppData` 字段）：
/// - `last_offer_by_plugin`：把 offer ID 绑定到**来源插件**（菜单只认该插件自己的引用，
///   不用当前全局最新值替代）；
/// - `bound`：已选定 / 已唤起的接收方（按 offer_id 唯一，避免双击重复唤起）。
#[derive(Default)]
struct Extra {
    last_offer_by_plugin: HashMap<String, u64>,
    bound: Option<Bound>,
}

#[derive(Clone)]
struct Bound {
    offer_id: u64,
    receiver: String,
    launched: bool,
}

struct Slot {
    weak: Weak<crate::state::AppData>,
    extra: Extra,
}

static EXTRA: OnceLock<parking_lot::Mutex<HashMap<usize, Slot>>> = OnceLock::new();
static EMITTER: OnceLock<AppHandle> = OnceLock::new();

/// 记账按 `Shared` 实例隔离（指针 + 弱引用核对，避免测试间地址复用串味）。
fn with_extra<R>(data: &Shared, f: impl FnOnce(&mut Extra) -> R) -> R {
    let key = Arc::as_ptr(data) as usize;
    let mut all = EXTRA.get_or_init(|| parking_lot::Mutex::new(HashMap::new())).lock();
    let stale = match all.get(&key) {
        Some(s) => match s.weak.upgrade() {
            Some(arc) => !std::ptr::eq(Arc::as_ptr(&arc), Arc::as_ptr(data)),
            None => true,
        },
        None => true,
    };
    if stale {
        all.insert(
            key,
            Slot {
                weak: Arc::downgrade(data),
                extra: Extra::default(),
            },
        );
    }
    f(&mut all.get_mut(&key).expect("inserted above").extra)
}

/// 登记宿主 AppHandle（用于向主窗口发 `pipeline:changed`）。重复调用无效果。
pub fn set_emitter(app: &AppHandle) {
    let _ = EMITTER.set(app.clone());
}

/// `pipeline:changed` 的载荷（纯函数，可单测）：**永远不含正文与路径**。
fn changed_payload(data: &Shared, event: &str, offer_id: u64, reason: Option<&str>) -> Value {
    json!({
        "event": event,
        "offer_id": offer_id,
        "reason": reason,
        "state": state(data),
    })
}

fn emit_changed(data: &Shared, event: &str, offer_id: u64, reason: Option<&str>) {
    let Some(app) = EMITTER.get() else { return };
    let payload = changed_payload(data, event, offer_id, reason);
    let _ = app.emit_to(
        tauri::EventTarget::window("main"),
        CHANGED_EVENT,
        payload,
    );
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
    // 新引用替换旧引用：旧绑定/旧唤起记录一起作废；挂起在旧引用上的 take 立即拿到明确错误
    with_extra(data, |e| {
        e.last_offer_by_plugin.insert(plugin.to_string(), handle.id);
        e.bound = None;
    });
    fail_pending_if_stale(data, handle.id);
    // 正文不进日志：只写 id / 类型 / 字节数
    tracing::info!(
        "[pipeline] offer id={} from={} kind={} bytes={}",
        handle.id,
        plugin,
        handle.kind.as_str(),
        handle.bytes
    );
    emit_changed(data, "offer", handle.id, None);
    Ok(json!({
        "id": handle.id,
        "kind": handle.kind.as_str(),
        "bytes": handle.bytes,
        "ttl_secs": REF_TTL_SECS,
        "receivers": receivers_for_source(data, handle.kind, Some(plugin)),
    }))
}

/// 按类型列出可选的接收方（清单 `accepts` 含该类型 + 插件已启用可用 + 有后端入口 + 非指定来源）。
pub fn receivers_for_source(data: &Shared, kind: ContentKind, exclude: Option<&str>) -> Vec<Value> {
    let reg = data.registry.read();
    let mut out: Vec<Value> = Vec::new();
    for d in reg.plugins().iter() {
        if !d.usable() || !d.has_backend() {
            continue;
        }
        if !d.manifest.accepts.contains(&kind) {
            continue;
        }
        let id = d.id();
        if exclude == Some(id.as_str()) {
            continue;
        }
        out.push(json!({
            "plugin": id,
            "name": d.manifest.name,
            "accepts": d.manifest.accepts.iter().map(|k| k.as_str()).collect::<Vec<_>>(),
        }));
    }
    drop(reg);
    out.sort_by(|a, b| {
        a["plugin"].as_str().unwrap_or("").cmp(b["plugin"].as_str().unwrap_or(""))
    });
    out
}

/// 按类型列出可选的接收方（旧接口，不排除任何来源；保留给既有测试与兼容调用）。
#[allow(dead_code)]
pub fn receivers_for(data: &Shared, kind: ContentKind) -> Vec<Value> {
    receivers_for_source(data, kind, None)
}

/// 当前待领取引用的状态（给「下一步」菜单用；不含正文、不含路径）。
pub fn state(data: &Shared) -> Value {
    let now = unix_now();
    let offer = {
        let mut board = data.pipeline.lock();
        board.current(now).cloned()
    };
    let Some(o) = offer else {
        return Value::Null;
    };
    let bound = with_extra(data, |e| {
        e.bound
            .as_ref()
            .filter(|b| b.offer_id == o.id)
            .map(|b| (b.receiver.clone(), b.launched))
    });
    json!({
        "offer_id": o.id,
        "from": o.from,
        "from_name": data.plugin_name(&o.from),
        "kind": o.kind.as_str(),
        "label": o.label,
        "bytes": o.bytes,
        "age_secs": now.saturating_sub(o.created_at),
        "remaining_secs": REF_TTL_SECS.saturating_sub(now.saturating_sub(o.created_at)),
        "ttl_secs": REF_TTL_SECS,
        "bound_to": bound.as_ref().map(|(r, _)| r.clone()),
        "launched": bound.as_ref().map(|(_, l)| *l).unwrap_or(false),
        "receivers": receivers_for_source(data, o.kind, Some(&o.from)),
    })
}

/// 「下一步」菜单查询：只返回**这个来源插件自己的**当前引用。
///
/// 返回 `{ offer, reason }`；`reason`：`ok` / `no_content`（没有可用引用）/
/// `other_source`（当前引用不是这个来源提交的）/ `no_receivers`（没有已启用且接受该类型的插件）。
pub fn next_for(data: &Shared, plugin: &str) -> Value {
    let now = unix_now();
    let current = {
        let mut board = data.pipeline.lock();
        board.current_id(now)
    };
    let Some(cid) = current else {
        return json!({ "offer": Value::Null, "reason": "no_content" });
    };
    let last = with_extra(data, |e| e.last_offer_by_plugin.get(plugin).copied());
    if last != Some(cid) {
        return json!({ "offer": Value::Null, "reason": "other_source" });
    }
    let st = state(data);
    if st.is_null() || st["from"].as_str() != Some(plugin) {
        return json!({ "offer": Value::Null, "reason": "other_source" });
    }
    let none = st["receivers"]
        .as_array()
        .map(|a| a.is_empty())
        .unwrap_or(true);
    let reason = if none { "no_receivers" } else { "ok" };
    json!({ "offer": st, "reason": reason })
}

/// 用户选定接收方后的结果（`bind_for_launch`）。
#[derive(Debug)]
pub enum BindOutcome {
    /// 接收方已经挂着 take 请求：直接结算，不需要再唤起
    Delivered(Value),
    /// 之前已经选定并唤起过：不重复执行（双击 / 重复点击只唤起一次）
    AlreadyLaunched(Value),
    /// 需要宿主按既有生命周期唤起接收方一次
    Launch { receiver: String, payload: String },
}

/// 绑定接收方（宿主复核来源 / 接收方 / 权限），并决定是否需要唤起接收方。
///
/// 复核不过、拒绝（未授权 / 未声明 accepts / 是来源自身 / 没有后端入口）时**释放对应引用**并明确报错。
pub fn bind_for_launch(data: &Shared, offer_id: u64, receiver: &str) -> Result<BindOutcome, String> {
    let now = unix_now();
    let current = {
        let mut board = data.pipeline.lock();
        board.current(now).cloned()
    };
    let Some(o) = current else {
        fail_pending(data, TakeError::NotFound(offer_id));
        return Err(TakeError::NotFound(offer_id).message());
    };
    if o.id != offer_id {
        return Err(TakeError::NotFound(offer_id).message());
    }
    // 已绑定 / 已唤起：同一接收方不重复执行；不同接收方拒绝（不改交）
    let existing = with_extra(data, |e| {
        e.bound
            .as_ref()
            .filter(|b| b.offer_id == offer_id)
            .map(|b| (b.receiver.clone(), b.launched))
    });
    if let Some((r, launched)) = existing {
        if r == receiver {
            return Ok(BindOutcome::AlreadyLaunched(json!({
                "offer_id": offer_id,
                "receiver": r,
                "delivered": false,
                "launched": launched,
                "already": true,
                "message": format!("已唤起 {r}，等待它领取内容"),
            })));
        }
        return Err(format!("引用 {offer_id} 已选定接收方 {r}，不能改交给 {receiver}"));
    }
    // 来源仍可用
    let (_, source_usable) = plugin_caps(data, &o.from);
    if !source_usable {
        release(data, offer_id, "source_disabled");
        return Err(format!("来源插件 {} 已停用或不可用，传递已取消", o.from));
    }
    // 接收方复核：可用 / 非自身 / accepts / context 权限 / 后端入口
    let (accepts, usable) = plugin_caps(data, receiver);
    if !usable {
        release(data, offer_id, "receiver_disabled");
        return Err(TakeError::ReceiverDisabled(receiver.to_string()).message());
    }
    if o.from == receiver {
        release(data, offer_id, "same_plugin");
        return Err(TakeError::SamePlugin(offer_id).message());
    }
    if !accepts.contains(&o.kind) {
        release(data, offer_id, "kind_not_accepted");
        return Err(TakeError::KindNotAccepted {
            id: offer_id,
            receiver: receiver.to_string(),
            kind: o.kind,
        }
        .message());
    }
    if let Err(e) = data.check_permission(receiver, Permission::Context) {
        release(data, offer_id, "permission_denied");
        return Err(format!("接收方 {receiver} 权限校验未通过：{e}"));
    }
    if !plugin_has_backend(data, receiver) {
        release(data, offer_id, "no_backend");
        return Err(format!("接收方 {receiver} 没有可运行的后端入口（main），无法领取内容"));
    }
    // 绑定到板（来源 / 目标 / 引用）
    {
        let mut board = data.pipeline.lock();
        board
            .bind_receiver(offer_id, receiver, &accepts, usable, now)
            .map_err(|e| e.message())?;
    }
    with_extra(data, |e| {
        e.bound = Some(Bound {
            offer_id,
            receiver: receiver.to_string(),
            launched: false,
        })
    });
    // 之前挂起的 take 如果属于别的接收方：它已经不可能领到这次内容，立刻失败不残留等待
    fail_pending_if_other(data, offer_id, receiver);
    // 该接收方已经挂着 take：直接结算（它已在运行，不再唤起第二次）
    if settle_pending(data, offer_id, receiver)? {
        with_extra(data, |e| e.bound = None);
        emit_changed(data, "consumed", offer_id, None);
        tracing::info!("[pipeline] bind offer={offer_id} receiver={receiver} delivered=true");
        return Ok(BindOutcome::Delivered(json!({
            "offer_id": offer_id,
            "receiver": receiver,
            "delivered": true,
            "launched": false,
        })));
    }
    with_extra(data, |e| {
        if let Some(b) = e.bound.as_mut() {
            b.launched = true;
        }
    });
    tracing::info!("[pipeline] bind offer={offer_id} receiver={receiver} launch=1");
    Ok(BindOutcome::Launch {
        receiver: receiver.to_string(),
        payload: offer_id.to_string(),
    })
}

/// 唤起接收方成功：通知主窗口并回报结果（只唤起这一次）。
pub fn launch_done(data: &Shared, offer_id: u64, receiver: &str) -> Value {
    emit_changed(data, "bind", offer_id, None);
    json!({
        "offer_id": offer_id,
        "receiver": receiver,
        "delivered": false,
        "launched": true,
        "message": format!("已唤起 {receiver}，等待它领取内容"),
    })
}

/// 唤起接收方失败（启动失败 / 唤起失败）：释放引用，不残留等待。
pub fn launch_failed(data: &Shared, offer_id: u64, receiver: &str, err: &str) -> String {
    release(data, offer_id, "startup_failed");
    // 日志不写正文与路径：只记 id / 接收方 / 原因码
    tracing::warn!("[pipeline] 唤起接收方失败 offer={offer_id} receiver={receiver} reason=startup_failed");
    format!("唤起接收方 {receiver} 失败：{err}（引用已释放）")
}

/// 用户选定接收方：绑定并（若该接收方有挂起的 take）立刻结算。
///
/// 返回 `{ offer_id, receiver, delivered }`；`delivered=false` 表示只是绑定，
/// 该接收方尚未请求领取（它下次 `take` 时直接拿到内容）。旧接口保留给既有测试，
/// 命令通道走 [`bind_for_launch`]（多一层权限复核与唤起）。
#[allow(dead_code)]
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
    if delivered {
        with_extra(data, |e| e.bound = None);
        emit_changed(data, "consumed", offer_id, None);
    }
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
    drop(pending);
    let event = match taken {
        Ok((kind, content)) => {
            with_extra(data, |e| e.bound = None);
            efto_jsrt::HostEvent::Reply {
                id: p.call_id,
                ok: true,
                result: content_payload(kind, &content),
            }
        }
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

/// 取消当前引用（旧接口；命令通道用 [`cancel_by_id`]）。
pub fn cancel(data: &Shared) -> Option<u64> {
    let id = {
        let mut board = data.pipeline.lock();
        board.cancel()
    };
    if let Some(id) = id {
        fail_pending(data, TakeError::NotFound(id));
        clear_bound(data, id);
        emit_changed(data, "cancel", id, None);
    }
    id
}

/// 按 ID 取消：旧面板拿旧 id 来取消时，不会影响后来出现的新引用。
pub fn cancel_by_id(data: &Shared, offer_id: u64) -> Option<u64> {
    let now = unix_now();
    let id = {
        let mut board = data.pipeline.lock();
        if board.current_id(now) == Some(offer_id) {
            board.cancel()
        } else {
            None
        }
    };
    if let Some(id) = id {
        fail_pending(data, TakeError::NotFound(id));
        clear_bound(data, id);
        emit_changed(data, "cancel", id, None);
    }
    id
}

/// 释放引用（拒绝 / 撤权 / 启动失败等）：引用失效、挂起的 take 拿到错误、绑定记录清掉。
fn release(data: &Shared, offer_id: u64, reason: &str) {
    let now = unix_now();
    let cancelled = {
        let mut board = data.pipeline.lock();
        if board.current_id(now) == Some(offer_id) {
            board.cancel()
        } else {
            None
        }
    };
    if cancelled.is_some() {
        fail_pending(data, TakeError::NotFound(offer_id));
    }
    clear_bound(data, offer_id);
    emit_changed(data, "release", offer_id, Some(reason));
}

fn clear_bound(data: &Shared, offer_id: u64) {
    with_extra(data, |e| {
        if e.bound.as_ref().map(|b| b.offer_id == offer_id).unwrap_or(false) {
            e.bound = None;
        }
    });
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

/// 挂起的 take 属于**别的**接收方：引用已交给当前接收方，它永远领不到，立刻失败。
fn fail_pending_if_other(data: &Shared, offer_id: u64, receiver: &str) {
    let other = {
        let pending = data.pipeline_take.lock();
        match pending.as_ref() {
            Some(p) if p.offer_id == offer_id && p.receiver != receiver => Some(p.receiver.clone()),
            _ => None,
        }
    };
    if let Some(r) = other {
        fail_pending(
            data,
            TakeError::NotTheReceiver {
                id: offer_id,
                receiver: r,
            },
        );
    }
}

/// 挂起的 take 指向的引用已经不是当前引用：立刻让它拿到「不存在」错误。
fn fail_pending_if_stale(data: &Shared, keep_id: u64) {
    let stale = {
        let pending = data.pipeline_take.lock();
        match pending.as_ref() {
            Some(p) if p.offer_id != keep_id => Some(p.offer_id),
            _ => None,
        }
    };
    if let Some(id) = stale {
        fail_pending(data, TakeError::NotFound(id));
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
        clear_bound(data, id);
        emit_changed(data, "expire", id, None);
    }
    // 同时检查挂起的 take 是否已超过引用有效期（被替换 / 消费 / 过期）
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
    // 等待中的接收方后来被撤权：挂起的 take 立刻失败，不留残留等待
    let pending_receiver = {
        let pending = data.pipeline_take.lock();
        pending.as_ref().map(|p| p.receiver.clone())
    };
    if let Some(r) = pending_receiver {
        if !plugin_caps(data, &r).1 || data.check_permission(&r, Permission::Context).is_err() {
            fail_pending(data, TakeError::ReceiverDisabled(r));
        }
    }
    // 已绑定但接收方后来被停用 / 撤权：释放引用
    let bound = with_extra(data, |e| {
        e.bound.as_ref().map(|b| (b.offer_id, b.receiver.clone()))
    });
    if let Some((offer_id, receiver)) = bound {
        let current = {
            let mut board = data.pipeline.lock();
            board.current_id(now)
        };
        if current != Some(offer_id) {
            clear_bound(data, offer_id);
        } else if !plugin_caps(data, &receiver).1 {
            release(data, offer_id, "receiver_disabled");
        } else if data.check_permission(&receiver, Permission::Context).is_err() {
            release(data, offer_id, "permission_denied");
        }
    }
}

/// 插件被停用/卸载时清掉它提交的引用，或释放已绑定给它的引用。
pub fn drop_plugin(data: &Shared, plugin: &str) {
    let dropped = {
        let mut board = data.pipeline.lock();
        board.drop_from(plugin)
    };
    if let Some(id) = dropped {
        tracing::info!("[pipeline] 生产者 {plugin} 停用，引用 {id} 失效");
        fail_pending(data, TakeError::NotFound(id));
        clear_bound(data, id);
        emit_changed(data, "drop", id, Some("source_disabled"));
        return;
    }
    let bound = with_extra(data, |e| {
        e.bound
            .as_ref()
            .filter(|b| b.receiver == plugin)
            .map(|b| b.offer_id)
    });
    if let Some(offer_id) = bound {
        tracing::info!("[pipeline] 接收方 {plugin} 停用，引用 {offer_id} 释放");
        release(data, offer_id, "receiver_disabled");
    }
}

/// 异步 `efto.pipeline.take(id)`：挂起，等用户选定接收方；已绑定则立刻结算。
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
    let bound_to_me = {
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
        board.state().1 == Some(plugin.to_string())
    };
    // 如果已经绑定给它，直接结算（一次性）
    if bound_to_me {
        let taken = {
            let mut board = data.pipeline.lock();
            board.take(offer_id, plugin, &accepts, now)
        };
        match taken {
            Ok((kind, content)) => {
                clear_bound(data, offer_id);
                emit_changed(data, "consumed", offer_id, None);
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

/// 插件的 `accepts` 与启用/可用状态。
fn plugin_caps(data: &Shared, plugin: &str) -> (Vec<ContentKind>, bool) {
    let reg = data.registry.read();
    match reg.plugins().iter().find(|d| d.id() == plugin) {
        Some(d) => (d.manifest.accepts.clone(), d.usable()),
        None => (Vec::new(), false),
    }
}

/// 插件是否有可运行的后端入口（`main`）。
fn plugin_has_backend(data: &Shared, plugin: &str) -> bool {
    let reg = data.registry.read();
    reg.plugins()
        .iter()
        .find(|d| d.id() == plugin)
        .map(|d| d.has_backend())
        .unwrap_or(false)
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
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

    /// 夹具插件集合（id, accepts, 是否有 main）+ 授权 `context` 权限（写内存授权表，不碰用户文件）。
    fn make_fixture(plugins: &[(&str, &[&str], bool)]) -> (tempfile::TempDir, Shared) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for (id, accepts, has_main) in plugins {
            let d = root.join(id);
            std::fs::create_dir_all(&d).unwrap();
            let acc: Vec<String> = accepts.iter().map(|s| format!("\"{s}\"")).collect();
            let main_field = if *has_main {
                ",\"main\":\"main.js\""
            } else {
                ""
            };
            std::fs::write(
                d.join("efto-plugin.json"),
                format!(
                    "{{\"name\":\"{id}\",\"version\":\"0.0.1\",\"permissions\":[\"context\"],\"accepts\":[{}]{main_field}}}",
                    acc.join(",")
                ),
            )
            .unwrap();
            if *has_main {
                std::fs::write(d.join("main.js"), b"exports.onPluginEnter = function () {};").unwrap();
            }
        }
        let mut registry = efto_core::plugins::PluginRegistry::discover(&[root.to_path_buf()]);
        registry.set_disabled(&[]);
        let data = shared();
        data.set_bundled_ids_for_test(&[]);
        {
            let mut reg = data.registry.write();
            *reg = registry;
        }
        // 夹具插件不是「随附插件」：显式批准 `context` 权限（只写内存授权表）
        let roots: Vec<(String, std::path::PathBuf)> = data
            .registry
            .read()
            .plugins()
            .iter()
            .map(|p| (p.id(), p.root.clone()))
            .collect();
        for (id, root) in roots {
            let digest = data.grant_digest(&id, &root);
            data.plugin_grants.lock().approve(
                &id,
                &digest,
                &[Permission::Context],
                0,
            ).unwrap();
        }
        (dir, data)
    }

    fn approve_context(data: &Shared, id: &str) {
        let root = data
            .registry
            .read()
            .get(id)
            .map(|p| p.root.clone())
            .expect("夹具插件应存在");
        let digest = data.grant_digest(id, &root);
        data.plugin_grants
            .lock()
            .approve(id, &digest, &[Permission::Context], 0)
            .unwrap();
    }

    fn offer_id_of(data: &Shared, plugin: &str, opts: Value) -> u64 {
        offer(data, plugin, &opts).unwrap()["id"].as_u64().unwrap()
    }

    fn reply_text(ev: efto_jsrt::HostEvent) -> (bool, Value) {
        match ev {
            efto_jsrt::HostEvent::Reply { ok, result, .. } => (ok, result),
            other => panic!("应为 Reply: {other:?}"),
        }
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

    /// 验收 1（旧规格）：夹具插件 A 输出文本，B 收到一次原文，不匹配的 C 不出现。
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

    /// 验收 3（旧规格）：旧插件无声明时维持原输出，图片与文件传递只带路径引用、不改变原件。
    #[test]
    fn undeclared_plugins_keep_their_output_and_files_are_referenced_only() {
        let data = shared();
        // 单测不依赖本机已装插件：换成一个空的夹具注册表
        let empty = tempfile::tempdir().unwrap();
        {
            let mut reg = data.registry.write();
            *reg = efto_core::plugins::PluginRegistry::discover(&[empty.path().to_path_buf()]);
        }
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

    /// 验收 1（下一步菜单）：三类结果各自只出现兼容接收方，绑定后按 `pipeline:take`
    /// 只唤起目标一次；接收方各领取一次，双击 / 重复领取不重复执行。
    #[test]
    fn three_kinds_bind_once_and_each_receiver_takes_once() {
        let (dir, data) = make_fixture(&[
            ("producer-a", &[], true),
            ("consumer-text", &["text"], true),
            ("consumer-file", &["file"], true),
            ("consumer-image", &["image"], true),
        ]);

        // ---- text ----
        let out = offer(&data, "producer-a", &json!({ "type": "text", "text": "原文内容" })).unwrap();
        let id = out["id"].as_u64().unwrap();
        let names: Vec<&str> = out["receivers"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["plugin"].as_str())
            .collect();
        assert_eq!(names, vec!["consumer-text"], "只列出接受 text 的接收方");
        let n = next_for(&data, "producer-a");
        assert_eq!(n["reason"], "ok");
        assert_eq!(n["offer"]["offer_id"], id);
        assert_eq!(n["offer"]["receivers"][0]["plugin"], "consumer-text");
        // 第一次选定：给出唤起计划（cmd / payload 冻结为 pipeline:take / 引用 id）
        match bind_for_launch(&data, id, "consumer-text").unwrap() {
            BindOutcome::Launch { receiver, payload } => {
                assert_eq!(receiver, "consumer-text");
                assert_eq!(payload, id.to_string());
            }
            other => panic!("首次选定应唤起: {other:?}"),
        }
        // 双击 / 重复选定：不再唤起
        match bind_for_launch(&data, id, "consumer-text").unwrap() {
            BindOutcome::AlreadyLaunched(v) => assert_eq!(v["already"], true),
            other => panic!("重复选定不得再次唤起: {other:?}"),
        }
        // 接收方启动后调用 take：拿到一次原文
        let (tx, rx) = crossbeam_channel::unbounded::<efto_jsrt::HostEvent>();
        begin_take(&data, "consumer-text", id, tx.clone(), 9).unwrap();
        let (ok, result) = reply_text(rx.try_recv().expect("应回投一次"));
        assert!(ok, "{result}");
        assert_eq!(result["type"], "text");
        assert_eq!(result["text"], "原文内容");
        assert!(state(&data).is_null(), "领取后引用消失");
        // 重复领取不重复执行
        let e = begin_take(&data, "consumer-text", id, tx.clone(), 10).unwrap_err();
        assert!(e.contains("不存在"), "{e}");
        // 已消费：再次绑定 / 再次唤起都失败
        let e = bind_for_launch(&data, id, "consumer-text").unwrap_err();
        assert!(e.contains("不存在"), "{e}");

        // ---- file ----
        let file = dir.path().join("doc.txt");
        std::fs::write(&file, b"FILEDATA").unwrap();
        data.file_grants.grant("producer-a", [file.clone()]);
        let before = std::fs::read(&file).unwrap();
        let out = offer(&data, "producer-a", &json!({ "type": "file", "path": file.to_string_lossy() })).unwrap();
        let id = out["id"].as_u64().unwrap();
        assert_eq!(out["receivers"][0]["plugin"], "consumer-file");
        assert_eq!(out["receivers"].as_array().unwrap().len(), 1);
        assert!(matches!(
            bind_for_launch(&data, id, "consumer-file").unwrap(),
            BindOutcome::Launch { .. }
        ));
        let (tx, rx) = crossbeam_channel::unbounded::<efto_jsrt::HostEvent>();
        begin_take(&data, "consumer-file", id, tx, 11).unwrap();
        let (ok, result) = reply_text(rx.try_recv().expect("应回投一次"));
        assert!(ok, "{result}");
        assert_eq!(result["type"], "file");
        assert_eq!(result["path"], file.to_string_lossy().as_ref());
        assert_eq!(std::fs::read(&file).unwrap(), before, "文件传递不改原件");
        assert!(file.exists());

        // ---- image ----
        let img = dir.path().join("shot.png");
        std::fs::write(&img, b"PNGDATA").unwrap();
        data.file_grants.grant("producer-a", [img.clone()]);
        let before = std::fs::read(&img).unwrap();
        let out = offer(&data, "producer-a", &json!({ "type": "image", "path": img.to_string_lossy() })).unwrap();
        let id = out["id"].as_u64().unwrap();
        assert_eq!(out["receivers"][0]["plugin"], "consumer-image");
        assert_eq!(out["receivers"].as_array().unwrap().len(), 1);
        assert!(matches!(
            bind_for_launch(&data, id, "consumer-image").unwrap(),
            BindOutcome::Launch { .. }
        ));
        let (tx, rx) = crossbeam_channel::unbounded::<efto_jsrt::HostEvent>();
        begin_take(&data, "consumer-image", id, tx, 12).unwrap();
        let (ok, result) = reply_text(rx.try_recv().expect("应回投一次"));
        assert!(ok, "{result}");
        assert_eq!(result["type"], "image");
        assert_eq!(result["path"], img.to_string_lossy().as_ref());
        assert_eq!(std::fs::read(&img).unwrap(), before, "图片传递不改原件");
    }

    /// 验收 2（下一步菜单）：A 后 B 交错时，旧 A 的取消不影响 B；被替换引用上挂起的 take 立刻失败。
    #[test]
    fn stale_cancel_does_not_affect_newer_offer() {
        let (_dir, data) = make_fixture(&[
            ("producer-a", &[], true),
            ("consumer-text", &["text"], true),
        ]);
        let a = offer_id_of(&data, "producer-a", json!({ "type": "text", "text": "A" }));
        // A 的旧面板还开着时，A 自己又提交了 B（B 替换 A）
        let b = offer_id_of(&data, "producer-a", json!({ "type": "text", "text": "B" }));
        assert!(b > a);
        // 旧面板拿旧 ID 取消：无操作，B 仍在
        assert_eq!(cancel_by_id(&data, a), None, "旧 ID 的取消不得影响新引用");
        assert_eq!(state(&data)["offer_id"], b);
        assert_eq!(next_for(&data, "producer-a")["offer"]["offer_id"], b);
        // B 正常绑定与领取（旧 A 的取消没有投递到 B）
        match bind_for_launch(&data, b, "consumer-text").unwrap() {
            BindOutcome::Launch { payload, .. } => assert_eq!(payload, b.to_string()),
            other => panic!("B 应唤起: {other:?}"),
        }
        let (tx, rx) = crossbeam_channel::unbounded::<efto_jsrt::HostEvent>();
        begin_take(&data, "consumer-text", b, tx, 21).unwrap();
        let (ok, result) = reply_text(rx.try_recv().expect("B 的内容应回投"));
        assert!(ok, "{result}");
        assert_eq!(result["text"], "B");
        assert!(state(&data).is_null());
        // 按 ID 取消有效（当前引用就是它时）
        let c = offer_id_of(&data, "producer-a", json!({ "type": "text", "text": "C" }));
        assert_eq!(cancel_by_id(&data, c), Some(c));
        assert!(state(&data).is_null());

        // 被替换引用上挂起的 take：B 替换 A 时立刻拿到「不存在」
        let a2 = offer_id_of(&data, "producer-a", json!({ "type": "text", "text": "A2" }));
        let (tx2, rx2) = crossbeam_channel::unbounded::<efto_jsrt::HostEvent>();
        begin_take(&data, "consumer-text", a2, tx2, 22).unwrap();
        assert!(data.pipeline_take.lock().is_some());
        let b2 = offer_id_of(&data, "producer-a", json!({ "type": "text", "text": "B2" }));
        let (ok, result) = reply_text(rx2.try_recv().expect("被替换的挂起请求应立即失败"));
        assert!(!ok);
        assert!(result.as_str().unwrap_or("").contains("不存在"), "{result}");
        assert!(data.pipeline_take.lock().is_none(), "不得残留等待");
        assert_eq!(state(&data)["offer_id"], b2);
    }

    /// 验收 2（下一步菜单）：撤权、过期、启动失败都释放引用且无残留等待。
    #[test]
    fn revoke_expire_and_startup_failure_release_without_residue() {
        let (_dir, data) = make_fixture(&[
            ("producer-a", &[], true),
            ("consumer-text", &["text"], true),
        ]);

        // 1) 权限不足（未授权 / 撤权）：拒绝并释放引用
        let id = offer_id_of(&data, "producer-a", json!({ "type": "text", "text": "x1" }));
        assert!(data.plugin_grants.lock().revoke("consumer-text"));
        let e = bind_for_launch(&data, id, "consumer-text").unwrap_err();
        assert!(e.contains("权限"), "{e}");
        assert!(state(&data).is_null(), "拒绝后引用应释放");
        let n = next_for(&data, "producer-a");
        assert!(n["offer"].is_null());
        assert_eq!(n["reason"], "no_content");
        assert!(data.pipeline_take.lock().is_none(), "拒绝后不得残留等待");

        // 2) 启动失败：释放引用、清掉绑定、不能再次绑定
        approve_context(&data, "consumer-text");
        let id = offer_id_of(&data, "producer-a", json!({ "type": "text", "text": "x2" }));
        assert!(matches!(
            bind_for_launch(&data, id, "consumer-text").unwrap(),
            BindOutcome::Launch { .. }
        ));
        let msg = launch_failed(&data, id, "consumer-text", "插件启动失败: boom");
        assert!(msg.contains("唤起接收方"), "{msg}");
        assert!(msg.contains("引用已释放"), "{msg}");
        assert!(state(&data).is_null(), "启动失败后引用应释放");
        assert!(data.pipeline_take.lock().is_none(), "启动失败后不得残留等待");
        let e = bind_for_launch(&data, id, "consumer-text").unwrap_err();
        assert!(e.contains("不存在"), "{e}");

        // 3) 已绑定后撤权：周期复核释放引用并清掉绑定记录
        let id = offer_id_of(&data, "producer-a", json!({ "type": "text", "text": "x3" }));
        assert!(matches!(
            bind_for_launch(&data, id, "consumer-text").unwrap(),
            BindOutcome::Launch { .. }
        ));
        assert!(state(&data)["launched"].as_bool().unwrap());
        assert_eq!(state(&data)["bound_to"], "consumer-text");
        data.plugin_grants.lock().revoke("consumer-text");
        expire_due(&data);
        assert!(state(&data).is_null(), "撤权后已绑定的引用应释放");
        assert!(data.pipeline_take.lock().is_none(), "撤权后不得残留等待");

        // 4) 等待中的 take 遇到撤权：挂起请求拿到明确错误，不留残留
        approve_context(&data, "consumer-text");
        let id = offer_id_of(&data, "producer-a", json!({ "type": "text", "text": "x4" }));
        let (tx, rx) = crossbeam_channel::unbounded::<efto_jsrt::HostEvent>();
        begin_take(&data, "consumer-text", id, tx, 31).unwrap();
        assert!(data.pipeline_take.lock().is_some());
        data.plugin_grants.lock().revoke("consumer-text");
        expire_due(&data);
        let (ok, result) = reply_text(rx.try_recv().expect("撤权后挂起的 take 应立刻失败"));
        assert!(!ok);
        assert!(result.as_str().unwrap_or("").contains("接收方"), "{result}");
        assert!(data.pipeline_take.lock().is_none());
        // 该引用再绑定也被拒绝并释放
        let e = bind_for_launch(&data, id, "consumer-text").unwrap_err();
        assert!(e.contains("权限"), "{e}");
        assert!(state(&data).is_null());

        // 5) 过期：引用失效、不能绑定
        let _id = offer_id_of(&data, "producer-a", json!({ "type": "text", "text": "x5" }));
        {
            let mut board = data.pipeline.lock();
            let o = board.current(unix_now()).cloned().unwrap();
            board.cancel();
            board.offer(&o.from, o.kind, o.content.clone(), &o.label, 1).unwrap();
        }
        expire_due(&data);
        assert!(state(&data).is_null(), "过期后引用应失效");
    }

    /// 不可接的接收方（未声明 accepts / 没有后端入口 / 来源自身）不出现、被拒绝时释放引用。
    #[test]
    fn ineligible_receivers_are_rejected_and_release_the_offer() {
        let (_dir, data) = make_fixture(&[
            ("producer-a", &[], true),
            ("producer-self", &["text"], true),
            ("consumer-file", &["file"], true),
            ("consumer-nomain", &["text"], false),
        ]);
        // 没有后端入口的接收方不进候选列表：说明「没有已启用且接受该类型的插件」
        // （来源自身不出现在自己的候选里；consumer-file 不接受 text；consumer-nomain 没有后端入口）
        let out = offer(&data, "producer-self", &json!({ "type": "text", "text": "y0" })).unwrap();
        assert!(out["receivers"].as_array().unwrap().is_empty(), "{out}");
        assert_eq!(next_for(&data, "producer-self")["reason"], "no_receivers");
        let e = bind_for_launch(&data, out["id"].as_u64().unwrap(), "consumer-nomain").unwrap_err();
        assert!(e.contains("后端入口"), "{e}");
        assert!(state(&data).is_null(), "拒绝后引用应释放");

        // producer-a 提交 text 时，consumer-nomain 没有后端入口，不会出现在候选里
        let out = offer(&data, "producer-a", &json!({ "type": "text", "text": "y1" })).unwrap();
        let id = out["id"].as_u64().unwrap();
        let names: Vec<&str> = out["receivers"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["plugin"].as_str())
            .collect();
        assert_eq!(names, vec!["producer-self"], "只列有后端入口且接受 text 的接收方: {names:?}");
        let n = next_for(&data, "producer-a");
        assert_eq!(n["reason"], "ok");
        // 硬要绑定无后端接收方：拒绝并释放引用
        let e = bind_for_launch(&data, id, "consumer-nomain").unwrap_err();
        assert!(e.contains("后端入口"), "{e}");
        assert!(state(&data).is_null(), "拒绝后引用应释放");

        // 未声明 accepts 的接收方：拒绝并释放
        let id = offer_id_of(&data, "producer-a", json!({ "type": "text", "text": "y2" }));
        let e = bind_for_launch(&data, id, "consumer-file").unwrap_err();
        assert!(e.contains("没有声明接受 text"), "{e}");
        assert!(state(&data).is_null(), "拒绝后引用应释放");

        // 来源插件自己不能领取：拒绝并释放
        let id = offer_id_of(&data, "producer-self", json!({ "type": "text", "text": "y3" }));
        let e = bind_for_launch(&data, id, "producer-self").unwrap_err();
        assert!(e.contains("不能由生产者自己领取"), "{e}");
        assert!(state(&data).is_null(), "拒绝后引用应释放");
    }

    /// 挂起的 take 属于别的接收方：用户选了另一个接收方后，它立刻失败（不留残留等待）。
    #[test]
    fn bound_other_receiver_fails_pending_take() {
        let (_dir, data) = make_fixture(&[
            ("producer-a", &[], true),
            ("consumer-text", &["text"], true),
            ("consumer-alt", &["text"], true),
        ]);
        let id = offer_id_of(&data, "producer-a", json!({ "type": "text", "text": "z1" }));
        // consumer-text 先挂起 take（还没选定接收方）
        let (tx, rx) = crossbeam_channel::unbounded::<efto_jsrt::HostEvent>();
        begin_take(&data, "consumer-text", id, tx, 71).unwrap();
        assert!(data.pipeline_take.lock().is_some());
        // 用户改选 consumer-alt
        match bind_for_launch(&data, id, "consumer-alt").unwrap() {
            BindOutcome::Launch { payload, .. } => assert_eq!(payload, id.to_string()),
            other => panic!("应唤起 consumer-alt: {other:?}"),
        }
        // consumer-text 的挂起请求立刻失败，且不残留
        let (ok, result) = reply_text(rx.try_recv().expect("挂起的 take 应立即失败"));
        assert!(!ok);
        assert!(result.as_str().unwrap_or("").contains("不是提供给"), "{result}");
        assert!(data.pipeline_take.lock().is_none(), "不得残留等待");
        assert_eq!(state(&data)["bound_to"], "consumer-alt");
    }

    /// 反例：无内容 / 别的来源的结果不弹「下一步」菜单，且状态与事件载荷都不含正文和路径。
    #[test]
    fn next_menu_requires_matching_source_offer_and_never_leaks_content() {
        let (dir, data) = make_fixture(&[
            ("producer-a", &[], true),
            ("producer-b", &[], true),
            ("consumer-text", &["text"], true),
        ]);
        // 无内容：reason = no_content
        let n = next_for(&data, "producer-a");
        assert!(n["offer"].is_null());
        assert_eq!(n["reason"], "no_content");

        // A 提交文本；状态与事件载荷都不含正文
        let a = offer_id_of(&data, "producer-a", json!({ "type": "text", "text": "私密正文AAA" }));
        let st = state(&data);
        assert!(!st.to_string().contains("私密正文AAA"), "状态不得带正文: {st}");
        let payload = changed_payload(&data, "offer", a, None);
        assert_eq!(payload["event"], "offer");
        assert_eq!(payload["offer_id"], a);
        assert!(payload["reason"].is_null());
        assert_eq!(payload["state"]["offer_id"], a);
        assert!(!payload.to_string().contains("私密正文AAA"), "事件载荷不得带正文");
        assert_eq!(next_for(&data, "producer-a")["reason"], "ok");
        // 没有提交过的来源：不拿全局最新值顶替
        let n = next_for(&data, "producer-b");
        assert!(n["offer"].is_null());
        assert_eq!(n["reason"], "other_source");

        // B 后来提交图片（替换 A）：A 的结果行不再拿到 B 的引用
        let img = dir.path().join("shot.png");
        std::fs::write(&img, b"PNGDATA").unwrap();
        data.file_grants.grant("producer-b", [img.clone()]);
        let b = offer_id_of(&data, "producer-b", json!({ "type": "image", "path": img.to_string_lossy() }));
        let n = next_for(&data, "producer-a");
        assert!(n["offer"].is_null(), "不得用当前全局最新值替代: {n}");
        assert_eq!(n["reason"], "other_source");
        let n = next_for(&data, "producer-b");
        assert_eq!(n["offer"]["offer_id"], b);
        assert_eq!(n["offer"]["kind"], "image");
        // 图片状态/载荷只带字节数，不带路径
        let payload = changed_payload(&data, "offer", b, None);
        assert!(!payload.to_string().contains("shot.png"), "事件载荷不得带路径");
        assert!(!state(&data).to_string().contains("shot.png"), "状态不得带路径");
    }
}
