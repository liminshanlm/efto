//! efto 插件运行时：在 Rust 进程里内嵌 V8，给插件提供 `efto.*` API。
//!
//! ## 分层
//! - [`engine`]  一个插件一个线程一个 isolate：V8 初始化、脚本编译、事件循环、微任务推进
//! - [`bridge`]  JS ↔ Rust 边界：三个原生函数（同步调用 / 异步调用 / 模块执行）+ 定时器表
//! - [`prelude`] 注入的 JS 垫片：`efto.*` / CommonJS require / console / 定时器
//! - [`ts`]      TypeScript 类型剥离（SWC，经 deno_ast），不依赖 Node 与 tsc
//! - [`ipc`]     消息与 [`Host`] trait：能力面用 `module.method(args)` 透传，新增 API 不改绑定层
//! - [`pool`]    异步能力的工作线程池，避免插件线程或主线程被 IO 卡住
//! - [`runtime`] 宿主唯一需要使用的门面
//!
//! ## 与宿主的契约
//! 宿主实现 [`ipc::Host`]（读写 db、发通知、开窗口、发 HTTP、解析并加载被 require 的模块），
//! 本 crate 不关心它背后是 Tauri 还是 CLI，因此可以被单独测试。
//!
//! ## 已知边界（第一阶段）
//! - 不支持 node_modules 与 Node 内置模块（垫片会给出明确报错，而不是静默失败）
//! - TS 只做类型剥离：`enum` / 带值的 `namespace` / 装饰器 / JSX 会被拒绝并提示预编译
//! - 取消（协作式停止长任务）与崩溃隔离（独立进程）仍留到后续阶段；
//!   连续执行超时与能力等待超时由 [`watchdog`] 负责

#![warn(missing_docs)]

pub mod bridge;
pub mod engine;
pub mod ipc;
pub mod modules;
pub mod pool;
pub mod prelude;
pub mod runtime;
pub mod ts;
pub mod watchdog;

pub use bridge::PluginShared;
pub use engine::{call_global, eval, init_v8, PluginHandle};
pub use ipc::{Host, HostEvent, JsError, JsResult, PluginContext, PluginEvent, ReplyTo};
pub use modules::{load as load_module, resolve as resolve_module, LoadedModule};
pub use runtime::{prepare_source, PluginRuntime, RuntimeEvent, StartRequest};
pub use ts::{looks_like_jsx, transpile_ts};
pub use watchdog::{
    arm_capability, begin_exec, capability_timeout, finish_exec, ExecOutcome, ExecTicket,
    WatchdogState, DEFAULT_CAP_TIMEOUT_MS, DEFAULT_EXEC_TIMEOUT_MS,
};

/// 跨线程终止句柄：把 V8 的 `IsolateHandle` 包成 crate 自己的类型，
/// 宿主不需要知道 V8。可从任意线程调用 [`Self::terminate_execution`]。
#[derive(Clone)]
pub struct TerminateHandle(pub(crate) v8::IsolateHandle);

impl std::fmt::Debug for TerminateHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TerminateHandle")
    }
}

impl TerminateHandle {
    /// 请求终止当前 isolate 里的执行（任意线程可调）。
    pub fn terminate_execution(&self) -> bool {
        self.0.terminate_execution()
    }
}
