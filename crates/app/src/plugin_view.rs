//! 插件声明式视图（列表 / 表单）：共享窗口 + 一次一个请求。
//!
//! 规则（`docs/specs/2026-12-26-plugin-standard-ui.md`）：
//! - 插件的 `efto.ui.showList(options)` / `showForm(options)` 是**异步能力**（Promise）。
//!   宿主校验结构（`efto_core::plugin_view`）→ 打开共享视图窗口 → 用户确认/取消 →
//!   确认返回 id 或字段值，取消返回 `null`。
//! - **一次一个请求**：同一时刻只保留一个待结算请求，新请求结算旧的（旧请求拿 null）。
//!   `request_id` 由宿主分配，前端回传它，旧窗口的延迟提交不会串到新请求上（防串线）。
//! - 窗口关闭（用户点 X / Esc）或插件退出：清理请求并给插件回 `null`（只结算一次）。
//! - 就绪前排队：窗口还没建好时把 `plugin-view:render` 存起来，页面握手 `plugin_view_ready`
//!   后补发（与插件 UI 的 `flush_pending` 同一思路）。
//! - 独立线程建窗（硬约束：主线程 build 会自锁，见 `windows::open_plugin_ui` 注释）。

use std::sync::Arc;

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, EventTarget, Manager};

use efto_core::plugin_view::{ViewResult, ViewSpec};

use crate::state::Shared;

/// 共享视图窗口 label。
pub const VIEW_LABEL: &str = "plugin-view";

/// 一个待结算的视图请求。
pub struct PendingView {
    /// 宿主分配的不透明请求号（前端回传，校验防串线）
    pub request_id: u64,
    /// 发起请求的插件 id
    pub plugin: String,
    /// 已校验的规格
    pub spec: ViewSpec,
    /// 回投给插件线程的应答通道
    pub reply: efto_jsrt::ReplyTo,
    /// 对应的异步调用 id
    pub call_id: u64,
}

/// 待结算请求表（同一时刻最多一个）。
#[derive(Default)]
pub struct ViewState {
    next_id: u64,
    pub pending: Option<PendingView>,
}

impl ViewState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn next_request_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }
}

/// 结算当前请求：成功（`Some(result)`）或取消/失效（`None` → 插件收到 null、Promise resolve(null)）。
///
/// 只在确实有请求且（若给了 `request_id`）请求号匹配时才结算 —— 保证「取消只结算一次」，
/// 且旧窗口的迟到提交不会误结算新请求。
pub fn settle(
    state: &mut ViewState,
    request_id: Option<u64>,
    result: Option<Value>,
) -> bool {
    let Some(p) = state.pending.as_ref() else {
        return false;
    };
    if let Some(want) = request_id {
        if p.request_id != want {
            return false;
        }
    }
    let p = state.pending.take().expect("checked above");
    let _ = p.reply.send(p.result(result));
    true
}

impl PendingView {
    /// 给插件的回应：`Some(v)` 是确认结果（ViewResult 的 JSON），`None` 是取消（null）。
    fn result(&self, result: Option<Value>) -> efto_jsrt::HostEvent {
        efto_jsrt::HostEvent::Reply {
            id: self.call_id,
            ok: true,
            result: result.unwrap_or(Value::Null),
        }
    }
}

/// 打开/复用共享视图窗口并把规格交给页面。
pub fn present(app: &AppHandle, request_id: u64, spec: &ViewSpec) -> Result<(), String> {
    let payload = json!({ "request_id": request_id, "spec": spec });
    let w = app.get_webview_window(VIEW_LABEL);
    match w {
        Some(w) => {
            let _ = w.show();
            let _ = w.set_focus();
            let _ = w.emit_to(EventTarget::window(VIEW_LABEL), "plugin-view:render", payload);
            Ok(())
        }
        None => {
            // 窗口还没建：排队，等页面握手后补发
            *QUEUED.lock().unwrap_or_else(|e| e.into_inner()) = Some(payload);
            crate::windows::open_plugin_view_window(app, VIEW_LABEL).map_err(|e| e) 
        }
    }
}

static QUEUED: once_cell::sync::Lazy<std::sync::Mutex<Option<Value>>> =
    once_cell::sync::Lazy::new(|| std::sync::Mutex::new(None));

/// 页面握手就绪：把排队的渲染指令补发出去。
pub fn flush_ready(app: &AppHandle) {
    let queued = QUEUED.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(payload) = queued {
        let _ = app.emit_to(EventTarget::window(VIEW_LABEL), "plugin-view:render", payload);
    }
}

/// 关闭共享视图窗口（结算后）。
pub fn close_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(VIEW_LABEL) {
        let _ = w.hide();
    }
}

/// 隐藏并清理（窗口被关闭时调用：等同取消）。
pub fn cancel_current(app: &AppHandle, request_id: Option<u64>) {
    if let Some(data) = app.try_state::<Shared>() {
        let mut st = data.plugin_view.lock();
        settle(&mut st, request_id, None);
    }
    close_window(app);
}

/// 主入口：给 `TauriHost::call_async` 用。返回给插件的最终值由 [`settle`] 回投。
pub fn begin_request(
    app: &Arc<AppHandle>,
    data: &Shared,
    plugin: &str,
    spec: Result<ViewSpec, String>,
    reply: efto_jsrt::ReplyTo,
    call_id: u64,
) -> Result<(), String> {
    let spec = spec?;
    let mut st = data.plugin_view.lock();
    // 新请求结算旧请求（旧请求拿 null），保证同一时刻只有一个待结算
    if st.pending.is_some() {
        settle(&mut st, None, None);
    }
    let id = st.next_request_id();
    st.pending = Some(PendingView {
        request_id: id,
        plugin: plugin.to_string(),
        spec: spec.clone(),
        reply,
        call_id,
    });
    drop(st);
    present(app, id, &spec)
}

/// 当前待结算请求的规格（前端拉取用；没有返回 null）。
pub fn current_payload(app: &AppHandle) -> Value {
    let Some(data) = app.try_state::<Shared>() else {
        return Value::Null;
    };
    let st = data.plugin_view.lock();
    match st.pending.as_ref() {
        Some(p) => json!({ "request_id": p.request_id, "spec": p.spec, "plugin": p.plugin }),
        None => Value::Null,
    }
}

/// 前端确认（提交）：按规格校验后结算，插件收到结果。
pub fn submit(app: &AppHandle, request_id: u64, value: Value) -> Result<(), String> {
    let data = app.try_state::<Shared>().ok_or("宿主状态未就绪")?;
    let mut st = data.plugin_view.lock();
    let Some(p) = st.pending.as_ref() else {
        return Err("没有待确认的视图请求".into());
    };
    if p.request_id != request_id {
        return Err("视图请求已失效（被新的请求或关闭覆盖）".into());
    }
    let spec = p.spec.clone();
    drop(st);
    // 按规格校验提交值
    let result: ViewResult = match &spec {
        ViewSpec::List { .. } => {
            let id = value
                .as_str()
                .ok_or("列表提交需要选中的 id 字符串")?;
            efto_core::plugin_view::validate_list_pick(&spec, id)?
        }
        ViewSpec::Form { .. } => efto_core::plugin_view::validate_form_submit(&spec, &value)?,
    };
    let mut st = data.plugin_view.lock();
    let json = serde_json::to_value(&result).map_err(|e| e.to_string())?;
    if !settle(&mut st, Some(request_id), Some(json)) {
        return Err("视图请求已失效".into());
    }
    drop(st);
    close_window(app);
    Ok(())
}

/// 前端取消：结算为 null。
pub fn cancel(app: &AppHandle, request_id: u64) -> bool {
    let Some(data) = app.try_state::<Shared>() else {
        return false;
    };
    let mut st = data.plugin_view.lock();
    let ok = settle(&mut st, Some(request_id), None);
    drop(st);
    if ok {
        close_window(app);
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossbeam_channel::unbounded;

    fn pending(id: u64, spec: ViewSpec) -> (PendingView, crossbeam_channel::Receiver<efto_jsrt::HostEvent>) {
        let (tx, rx) = unbounded::<efto_jsrt::HostEvent>();
        (
            PendingView {
                request_id: id,
                plugin: "p".into(),
                spec,
                reply: tx,
                call_id: 7,
            },
            rx,
        )
    }

    fn list_spec() -> ViewSpec {
        efto_core::plugin_view::parse_list(&serde_json::json!({
            "items": [{ "id": "a", "title": "A" }, { "id": "b", "title": "B" }]
        }))
        .unwrap()
    }

    /// 确认结算一次；重复提交/重复取消都被拒绝（只结算一次）。
    #[test]
    fn settle_once_only_and_reject_duplicates() {
        let mut st = ViewState::new();
        let (p, rx) = pending(1, list_spec());
        st.pending = Some(p);
        let result = serde_json::json!({ "kind": "list", "id": "a" });
        assert!(settle(&mut st, Some(1), Some(result)));
        let ev = rx.try_recv().expect("应回投一次 Reply");
        match ev {
            efto_jsrt::HostEvent::Reply { id, ok, result } => {
                assert_eq!(id, 7);
                assert!(ok);
                assert_eq!(result["id"], "a");
            }
            other => panic!("{other:?}"),
        }
        // 第二次结算无效（pending 已空），也不会再回投
        assert!(!settle(&mut st, Some(1), Some(serde_json::json!("again"))));
        assert!(!settle(&mut st, Some(1), None));
        assert!(rx.try_recv().is_err(), "只应结算一次");
    }

    /// 取消结算为 null；旧请求号的提交不得结算新请求（防串线）。
    #[test]
    fn stale_request_id_cannot_settle_new_request() {
        let mut st = ViewState::new();
        let (p1, rx1) = pending(1, list_spec());
        st.pending = Some(p1);
        // 新请求进来：旧请求被结算为 null
        assert!(settle(&mut st, None, None));
        match rx1.try_recv() {
            Ok(efto_jsrt::HostEvent::Reply { ok, result, .. }) => {
                assert!(ok);
                assert!(result.is_null(), "被覆盖的旧请求应拿 null");
            }
            other => panic!("{other:?}"),
        }
        let (p2, rx2) = pending(2, list_spec());
        st.pending = Some(p2);
        // 旧窗口拿 request_id=1 提交：不得结算请求 2
        assert!(!settle(&mut st, Some(1), Some(serde_json::json!("x"))));
        assert!(rx2.try_recv().is_err());
        assert!(st.pending.is_some(), "请求 2 仍在等待");
        // 正确请求号可结算
        assert!(settle(&mut st, Some(2), Some(serde_json::json!({ "kind": "list", "id": "b" }))));
    }

    /// 取消（或关闭窗口）结算为 null，只一次。
    #[test]
    fn cancel_settles_null_once() {
        let mut st = ViewState::new();
        let (p, rx) = pending(3, list_spec());
        st.pending = Some(p);
        assert!(settle(&mut st, Some(3), None));
        match rx.try_recv() {
            Ok(efto_jsrt::HostEvent::Reply { ok, result, .. }) => {
                assert!(ok);
                assert!(result.is_null());
            }
            other => panic!("{other:?}"),
        }
        assert!(!settle(&mut st, Some(3), None), "重复取消不再结算");
    }

    /// 请求号自增且不重复（两个插件并发也不会拿到同一个号）。
    #[test]
    fn request_ids_are_unique_and_increasing() {
        let mut a = ViewState::new();
        let mut b = ViewState::new();
        assert_eq!(a.next_request_id(), 1);
        assert_eq!(a.next_request_id(), 2);
        assert_eq!(b.next_request_id(), 1);
        assert!(a.next_request_id() > 2);
    }
}
