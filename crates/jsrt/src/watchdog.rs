//! 插件执行的看门狗：限制**连续** JS 执行与能力请求等待的时长。
//!
//! 规则（`docs/specs/2026-12-26-plugin-watchdog.md`）：
//! - 每进入一段 JS 执行（入口求值、事件分发、定时器）领一个**代次**，同时把代次与
//!   跨线程终止句柄交给调度线程；默认连续执行 3 秒即 `terminate_execution`。
//!   等待事件（空闲 UI、等用户输入）不在执行里，不计时。
//! - **旧计时器不得终止下一次调用**：计时器醒来先比对"当前代次是否仍是自己领的那个"，
//!   不是就什么也不做。
//! - 能力请求（异步能力调用）独立限时：默认 2 分钟；请求里带了明确期限
//!   （`timeoutMs` / `timeoutSecs` / `timeout_ms`）就沿用它的期限。超时后向插件回
//!   `Reply{ok:false}` 拒绝请求，并把该 id 记入作废集合，**迟到结果按 id 丢弃**
//!   （不宣称撤销外部副作用）。

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::Value;

/// 默认连续执行超时（毫秒）。
pub const DEFAULT_EXEC_TIMEOUT_MS: u64 = 3000;
/// 默认异步能力请求等待上限（毫秒）：两分钟。与连续执行上限独立。
pub const DEFAULT_CAP_TIMEOUT_MS: u64 = 120_000;
/// 调度线程一次最长睡眠（毫秒）：保证新任务能被及时接上。
const TICK_MS: u64 = 50;

/// 一次 JS 执行的登记。
#[derive(Clone, Debug)]
pub struct ExecTicket {
    /// 代次（用于证明"这段执行还轮到"）
    pub token: u64,
    /// 截止时刻
    pub deadline: Instant,
}

/// 执行结束后的判定结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecOutcome {
    /// 正常结束（没超时）
    Completed,
    /// 已被看门狗终止
    Terminated,
}

enum Job {
    Exec {
        deadline: Instant,
        plugin: String,
        token: u64,
        shared: Arc<crate::bridge::PluginShared>,
    },
    Cap {
        deadline: Instant,
        wait_ms: u64,
        plugin: String,
        id: u64,
        shared: Arc<crate::bridge::PluginShared>,
    },
}

impl Job {
    fn deadline(&self) -> Instant {
        match self {
            Job::Exec { deadline, .. } | Job::Cap { deadline, .. } => *deadline,
        }
    }
}

static SCHEDULER: Lazy<Sender<Job>> = Lazy::new(|| {
    let (tx, rx) = mpsc::channel::<Job>();
    let _ = std::thread::Builder::new()
        .name("efto-jsrt-watchdog".into())
        .spawn(move || {
            let mut jobs: VecDeque<Job> = VecDeque::new();
            loop {
                while let Ok(j) = rx.try_recv() {
                    jobs.push_back(j);
                }
                let now = Instant::now();
                let mut rest: VecDeque<Job> = VecDeque::new();
                while let Some(j) = jobs.pop_front() {
                    if j.deadline() <= now {
                        fire(j);
                    } else {
                        rest.push_back(j);
                    }
                }
                jobs = rest;
                let next = jobs
                    .iter()
                    .map(|j| j.deadline().saturating_duration_since(Instant::now()))
                    .min();
                match next {
                    Some(d) if d > Duration::from_millis(TICK_MS) => {
                        // 睡到"最多 TICK_MS"，期间来的新任务会在 recv_timeout 里被接住
                        if let Ok(j) = rx.recv_timeout(Duration::from_millis(TICK_MS)) {
                            jobs.push_back(j);
                        }
                    }
                    Some(d) if d > Duration::from_millis(1) => {
                        if let Ok(j) = rx.recv_timeout(d) {
                            jobs.push_back(j);
                        }
                    }
                    _ => {
                        std::thread::sleep(Duration::from_millis(1));
                        if let Ok(j) = rx.try_recv() {
                            jobs.push_back(j);
                        }
                    }
                }
            }
        });
    tx
});

    fn fire(job: Job) {
    match job {
        Job::Exec {
            plugin,
            token,
            shared,
            ..
        } => {
            // 代次已变（执行已结束、或已是下一次调用）：旧计时器不得终止它
            if shared.current_exec_gen() != token {
                return;
            }
            shared.mark_exec_timed_out(token);
            tracing::warn!("插件 {plugin} 连续执行超过看门狗时限，终止本次执行（代次 {token}）");
            shared.terminate_execution();
        }
        Job::Cap {
            plugin, id, shared, wait_ms, ..
        } => {
            if shared.expire_capability_call(id) {
                tracing::warn!("插件 {plugin} 能力调用 #{id} 等待超时，已拒绝并丢弃迟到结果");
                // 回一条拒绝：JS 侧的 Promise 立刻 reject（只失败一次）。
                // 用 ok=false 的 Reply，垫片侧 reject 后可能还会收到迟到的 ok 回复，
                // 但该 id 已在作废集合里，dispatch_guarded 会直接丢弃。
                let _ = shared.inbound.send(crate::ipc::HostEvent::Reply {
                    id,
                    ok: false,
                    result: Value::String(capability_timeout_message(wait_ms)),
                });
            }
        }
    }
}

/// 登记一次 JS 执行：发代次、上计时器。执行结束必须调用 [`finish_exec`]。
pub fn begin_exec(shared: &Arc<crate::bridge::PluginShared>) -> ExecTicket {
    let token = shared.next_exec_gen();
    let timeout = shared.exec_timeout();
    let deadline = Instant::now() + timeout;
    let _ = SCHEDULER.send(Job::Exec {
        deadline,
        plugin: shared.plugin_id.clone(),
        token,
        shared: shared.clone(),
    });
    ExecTicket { token, deadline }
}

/// 结束一次 JS 执行：清掉当前代次（旧计时器醒来会看到代次不符而什么也不做）。
pub fn finish_exec(shared: &Arc<crate::bridge::PluginShared>) -> ExecOutcome {
    shared.clear_exec_gen();
    if shared.exec_was_timed_out() {
        ExecOutcome::Terminated
    } else {
        ExecOutcome::Completed
    }
}

/// 登记一次异步能力请求的到期时间，并交给调度线程。
pub fn arm_capability(shared: &Arc<crate::bridge::PluginShared>, id: u64, timeout: Duration) {
    shared.track_capability(id);
    let deadline = Instant::now() + timeout;
    let wait_ms = timeout.as_millis().min(u128::from(u64::MAX)) as u64;
    let _ = SCHEDULER.send(Job::Cap {
        deadline,
        wait_ms,
        plugin: shared.plugin_id.clone(),
        id,
        shared: shared.clone(),
    });
}

/// 从请求参数里取明确期限（`timeoutMs` / `timeout_ms` / `timeoutSecs`），没有就用默认值。
///
/// 约定：带明确期限的请求沿用它的期限（再留 2 秒余量让宿主自己先报错）；
/// 否则用默认 2 分钟。上限 10 分钟，避免一个坏参数把请求无限期挂住。
pub fn capability_timeout(args: &[Value]) -> Duration {
    let ms = args.first().and_then(|v| v.as_object()).and_then(|o| {
        // 毫秒字段优先（efto.exec 的 timeoutMs）；秒字段允许小数（efto.ai.chat 的 timeoutSecs）
        if let Some(v) = o.get("timeoutMs").or_else(|| o.get("timeout_ms")) {
            if let Some(n) = v.as_f64() {
                return Some(if n > 0.0 { n as u64 } else { 0 });
            }
        }
        o.get("timeoutSecs")
            .or_else(|| o.get("timeout_secs"))
            .and_then(|v| v.as_f64())
            .map(|s| if s > 0.0 { (s * 1000.0) as u64 } else { 0 })
    });
    match ms {
        Some(ms) if ms > 0 => Duration::from_millis(ms.saturating_add(2000).min(600_000)),
        _ => Duration::from_millis(DEFAULT_CAP_TIMEOUT_MS),
    }
}

/// 超时拒绝文案使用该请求实际采用的期限，不是另一项连续执行的上限。
fn capability_timeout_message(wait_ms: u64) -> String {
    format!("能力调用等待超时（看门狗：{wait_ms}ms）")
}

/// 一个插件实例的看门狗状态（随 `PluginShared` 一起存活）。
#[derive(Debug, Default)]
pub struct WatchdogState {
    /// 下一个执行代次
    next_gen: AtomicU64,
    /// 当前正在执行的代次（0 = 空闲）
    current_gen: AtomicU64,
    /// 被看门狗终止的代次（0 = 没发生）
    timed_out_gen: AtomicU64,
    /// 连续执行超时（毫秒）
    exec_timeout_ms: AtomicU64,
    /// 进行中的能力调用 id
    caps: Mutex<Vec<u64>>,
    /// 已作废（超时）的能力调用 id：迟到结果按 id 丢弃
    expired_caps: Mutex<Vec<u64>>,
    /// 已超时、但"拒绝"还没投递给 JS 的能力调用 id
    /// （看门狗发的拒绝与宿主迟到的回复走同一条 Reply 通道，得认得出谁是谁）
    timeout_reports: Mutex<Vec<u64>>,
    /// isolate 终止句柄（装配后登记）
    terminate: Mutex<Option<crate::TerminateHandle>>,
}

impl WatchdogState {
    /// 新建看门狗状态：默认连续执行 3 秒、异步能力等待 2 分钟。
    pub fn new() -> Self {
        let s = Self::default();
        s.exec_timeout_ms
            .store(DEFAULT_EXEC_TIMEOUT_MS, Ordering::SeqCst);
        s
    }

    /// 设置连续执行超时（毫秒）。最小 1ms。
    pub fn set_exec_timeout_ms(&self, ms: u64) {
        self.exec_timeout_ms.store(ms.max(1), Ordering::SeqCst);
    }

    /// 当前连续执行超时。
    pub fn exec_timeout(&self) -> Duration {
        Duration::from_millis(self.exec_timeout_ms.load(Ordering::SeqCst).max(1))
    }

    pub(crate) fn next_exec_gen(&self) -> u64 {
        let g = self.next_gen.fetch_add(1, Ordering::SeqCst) + 1;
        self.current_gen.store(g, Ordering::SeqCst);
        g
    }

    /// 当前正在执行的代次（0 表示空闲）。
    pub fn current_exec_gen(&self) -> u64 {
        self.current_gen.load(Ordering::SeqCst)
    }

    pub(crate) fn clear_exec_gen(&self) {
        self.current_gen.store(0, Ordering::SeqCst);
    }

    pub(crate) fn mark_exec_timed_out(&self, token: u64) {
        self.timed_out_gen.store(token, Ordering::SeqCst);
    }

    /// 本次执行是否被看门狗终止过（`finish_exec` 之后读）。
    pub fn exec_was_timed_out(&self) -> bool {
        self.timed_out_gen.load(Ordering::SeqCst) != 0
    }

    /// 清掉"已超时"标记（重启新实例时用）。
    pub fn reset_timeout_flag(&self) {
        self.timed_out_gen.store(0, Ordering::SeqCst);
    }

    /// 登记跨线程终止句柄（`engine::run_loop` 建好 isolate 后调用）。
    pub fn set_terminate_handle(&self, handle: crate::TerminateHandle) {
        *self.terminate.lock() = Some(handle);
    }

    pub(crate) fn terminate_execution(&self) {
        if let Some(h) = self.terminate.lock().clone() {
            let _ = h.terminate_execution();
        }
    }

    pub(crate) fn track_capability(&self, id: u64) {
        let mut c = self.caps.lock();
        if !c.contains(&id) {
            c.push(id);
        }
    }

    /// 能力调用收到回复：从进行中移除（返回 false 表示它早已超时作废 → 迟到结果要丢弃）。
    pub fn complete_capability(&self, id: u64) -> bool {
        let mut c = self.caps.lock();
        if let Some(pos) = c.iter().position(|x| *x == id) {
            c.remove(pos);
            return true;
        }
        // 不在进行中：要么已被超时作废，要么从未登记（重复回复）。一律按"作废"处理。
        false
    }

    /// 能力调用超时：若它仍在进行中则作废并返回 true（调用方负责回拒绝）。
    pub(crate) fn expire_capability_call(&self, id: u64) -> bool {
        let mut c = self.caps.lock();
        let Some(pos) = c.iter().position(|x| *x == id) else {
            return false;
        };
        c.remove(pos);
        {
            let mut e = self.expired_caps.lock();
            e.push(id);
            if e.len() > 512 {
                let drop_n = e.len() - 512;
                e.drain(0..drop_n);
            }
        }
        self.timeout_reports.lock().push(id);
        true
    }

    /// 取走一个"应投递给 JS 的超时拒绝" id（没有就返回 None）。
    pub(crate) fn take_timeout_report(&self, id: u64) -> bool {
        let mut t = self.timeout_reports.lock();
        if let Some(pos) = t.iter().position(|x| *x == id) {
            t.remove(pos);
            return true;
        }
        false
    }

    /// 该能力调用 id 是否已作废（迟到结果丢弃判定）。
    pub fn capability_expired(&self, id: u64) -> bool {
        self.expired_caps.lock().iter().any(|x| *x == id)
    }

    /// 丢弃该 id 的作废标记（已经处理过一次迟到结果后调用，避免无界增长）。
    pub(crate) fn forget_expired(&self, id: u64) {
        self.expired_caps.lock().retain(|x| *x != id);
    }

    /// 正在等待的能力调用数量（诊断/测试用）。
    pub fn pending_capabilities(&self) -> usize {
        self.caps.lock().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_timeout_uses_default_or_explicit() {
        assert_eq!(DEFAULT_EXEC_TIMEOUT_MS, 3000);
        assert_eq!(DEFAULT_CAP_TIMEOUT_MS, 120_000);
        assert_eq!(
            capability_timeout(&[]),
            Duration::from_millis(DEFAULT_CAP_TIMEOUT_MS)
        );
        // 没有期限字段
        assert_eq!(
            capability_timeout(&[serde_json::json!({"name": "x"})]),
            Duration::from_millis(DEFAULT_CAP_TIMEOUT_MS)
        );
        // 明确毫秒
        assert_eq!(
            capability_timeout(&[serde_json::json!({"timeoutMs": 500})]),
            Duration::from_millis(2500)
        );
        // 明确秒
        assert_eq!(
            capability_timeout(&[serde_json::json!({"timeoutSecs": 5})]),
            Duration::from_millis(7000)
        );
        // 0 或负数当作没给
        assert_eq!(
            capability_timeout(&[serde_json::json!({"timeoutMs": 0})]),
            Duration::from_millis(DEFAULT_CAP_TIMEOUT_MS)
        );
        // 上限 10 分钟
        assert_eq!(
            capability_timeout(&[serde_json::json!({"timeoutMs": 9_999_999})]),
            Duration::from_millis(600_000)
        );
        // 默认只补没有有效期限的请求；显式短期限、下划线别名和负秒不被改写。
        assert_eq!(
            capability_timeout(&[serde_json::json!({"timeout_ms": 250})]),
            Duration::from_millis(2250)
        );
        assert_eq!(
            capability_timeout(&[serde_json::json!({"timeout_secs": 0.25})]),
            Duration::from_millis(2250)
        );
        assert_eq!(
            capability_timeout(&[serde_json::json!({"timeoutSecs": -1})]),
            Duration::from_millis(DEFAULT_CAP_TIMEOUT_MS)
        );
        // 拒绝原因描述本次请求的等待上限，而不是默认连续执行上限。
        assert!(capability_timeout_message(DEFAULT_CAP_TIMEOUT_MS).contains("120000ms"));
        assert!(capability_timeout_message(2250).contains("2250ms"));
        let w = WatchdogState::new();
        assert_eq!(w.exec_timeout().as_millis(), 3000);
    }

    #[test]
    fn capability_calls_track_expire_and_drop_late_results() {
        let w = WatchdogState::new();
        w.track_capability(7);
        assert_eq!(w.pending_capabilities(), 1);
        assert!(!w.capability_expired(7));
        // 正常完成
        assert!(w.complete_capability(7));
        assert_eq!(w.pending_capabilities(), 0);
        // 再回一次同 id：视为作废/重复
        assert!(!w.complete_capability(7));

        // 超时路径
        w.track_capability(9);
        assert!(w.expire_capability_call(9));
        assert_eq!(w.pending_capabilities(), 0);
        assert!(w.capability_expired(9), "超时后该 id 必须标记为作废");
        assert!(!w.expire_capability_call(9), "作废不可重复触发");
        // 迟到回复要丢弃
        assert!(w.capability_expired(9));
        w.forget_expired(9);
        assert!(!w.capability_expired(9));
    }

    #[test]
    fn generation_makes_stale_timer_inert() {
        let w = WatchdogState::new();
        let t1 = w.next_exec_gen();
        assert_eq!(w.current_exec_gen(), t1);
        // 第一次执行结束，开始第二次
        w.clear_exec_gen();
        let t2 = w.next_exec_gen();
        assert_ne!(t1, t2);
        // 旧计时器（t1）醒来时看到代次不符，不终止
        let stale_matches = w.current_exec_gen() == t1;
        assert!(!stale_matches, "旧代次的计时器不得命中新的调用");
        assert_eq!(w.current_exec_gen(), t2);
    }

    #[test]
    fn timeout_flag_is_set_and_reset() {
        let w = WatchdogState::new();
        let t = w.next_exec_gen();
        assert!(!w.exec_was_timed_out());
        w.mark_exec_timed_out(t);
        assert!(w.exec_was_timed_out());
        w.reset_timeout_flag();
        assert!(!w.exec_was_timed_out());
        w.clear_exec_gen();
        assert_eq!(w.current_exec_gen(), 0);
    }

    #[test]
    fn exec_timeout_defaults_to_three_seconds() {
        let w = WatchdogState::new();
        assert_eq!(w.exec_timeout(), Duration::from_millis(3000));
        w.set_exec_timeout_ms(5);
        assert_eq!(w.exec_timeout(), Duration::from_millis(5));
    }
}
