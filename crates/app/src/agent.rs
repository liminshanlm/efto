//! Only the one-shot, host-owned review window can approve its own plan.
use efto_core::exec::{AgentOutput, AgentTerminal};
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc, Arc,
};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

struct Review {
    label: String,
    preview: Value,
    decision: mpsc::Sender<bool>,
}
struct Running {
    key: String,
    started: Instant,
    output: AgentOutput,
    result: mpsc::Receiver<Result<Value, String>>,
}
struct Turn {
    request: String,
    attachments: Vec<std::path::PathBuf>,
    running: Option<Running>,
    id: String,
    cancelled: Arc<AtomicBool>,
    review: Option<Review>,
}
static ACTIVE: Mutex<Option<Turn>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);

pub fn begin(request: &str, attachments: Vec<std::path::PathBuf>) -> String {
    let id = NEXT.fetch_add(1, Ordering::Relaxed).to_string();
    let mut active = ACTIVE.lock();
    if let Some(old) = active.take() {
        old.cancelled.store(true, Ordering::Release);
    }
    *active = Some(Turn {
        request: request.to_owned(),
        attachments,
        running: None,
        id: id.clone(),
        cancelled: Arc::default(),
        review: None,
    });
    id
}

pub fn stop(id: Option<&str>) {
    let mut active = ACTIVE.lock();
    if active
        .as_ref()
        .is_some_and(|t| id.is_none() || id == Some(&t.id))
    {
        if let Some(t) = active.take() {
            t.cancelled.store(true, Ordering::Release);
        }
    }
}

fn review(label: &str, decision: Option<bool>) -> Result<Value, String> {
    let mut active = ACTIVE.lock();
    let t = active.as_mut().ok_or("任务已结束")?;
    let r = t
        .review
        .as_ref()
        .filter(|r| r.label == label)
        .ok_or("非当前确认窗口")?;
    if let Some(allow) = decision {
        let _ = r.decision.send(allow);
        t.review = None;
        Ok(Value::Null)
    } else {
        Ok(r.preview.clone())
    }
}

#[tauri::command]
pub fn agent_review(webview: WebviewWindow, decision: Option<bool>) -> Result<Value, String> {
    review(webview.label(), decision)
}

pub fn run(app: &AppHandle, opts: &Value) -> Result<Value, String> {
    let id = opts["id"].as_str().ok_or("缺少任务编号")?;
    if let Some(key) = opts["poll"].as_str() {
        return poll(id, key);
    }
    let purpose = opts["purpose"]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 1000)
        .ok_or("缺少目的或目的过长")?;
    let attachments = match opts.get("attachments") {
        Some(paths) => serde_json::from_value(paths.clone()).map_err(|_| "附件路径格式错误")?,
        None => Vec::new(),
    };
    let request = {
        let active = ACTIVE.lock();
        let turn = active.as_ref().filter(|t| t.id == id && t.running.is_none())
            .ok_or("任务已停止或忙碌")?;
        (turn.attachments == attachments).then(|| turn.request.clone())
    };
    let mut plan = AgentTerminal::prepare(
        opts["command"].as_str().ok_or("缺少命令")?,
        dirs::home_dir().ok_or("无法获取主目录")?,
    )?
    .with_attachments(attachments)?;
    let preview = json!({"purpose":purpose,"plan":plan.preview()});
    if !request.is_some_and(|text| plan.select_readonly(&text)) {
        approve(app, id, preview.clone(), false, &AtomicBool::new(false))?;
    }
    let mut active = ACTIVE.lock();
    let turn = active
        .as_mut()
        .filter(|t| t.id == id && t.running.is_none())
        .ok_or("任务已停止或忙碌")?;
    let cancel = turn.cancelled.clone();
    let key = NEXT.fetch_add(1, Ordering::Relaxed).to_string();
    let (tx, result) = mpsc::channel();
    let output = AgentOutput::default();
    let worker_output = output.clone();
    let app = app.clone();
    let owner = id.to_owned();
    let started = Instant::now();
    std::thread::Builder::new()
        .name("agent-monitor".into())
        .spawn(move || {
            let outcome = monitor(
                &cancel,
                |finished| {
                    let mut request = preview.clone();
                    request["renew"] = json!(true);
                    approve(&app, &owner, request, true, finished)
                },
                Duration::from_secs(1800),
                move |stop| {
                    let r = plan
                        .execute_live(stop, worker_output)
                        .map_err(|e| e.to_string())?;
                    Ok(report(&r.stdout, &r.stderr, r.code, r.truncated))
                },
            );
            let _ = tx.send(outcome);
        })
        .map_err(|e| e.to_string())?;
    turn.running = Some(Running {
        key: key.clone(),
        started,
        output,
        result,
    });
    Ok(json!({"running":key,"elapsed":0}))
}

fn monitor(
    cancel: &AtomicBool,
    mut renew: impl FnMut(&AtomicBool) -> Result<(), String>,
    interval: Duration,
    execute: impl FnOnce(&AtomicBool) -> Result<Value, String> + Send,
) -> Result<Value, String> {
    let finished = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let (tx, rx) = mpsc::channel();
        let done = &finished;
        scope.spawn(move || {
            let outcome = execute(cancel);
            done.store(true, Ordering::Release);
            let _ = tx.send(outcome);
        });
        loop {
            match rx.recv_timeout(interval) {
                Ok(r) => return r,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err("终端线程异常退出".into()),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Err(e) = renew(&finished) {
                        if finished.load(Ordering::Acquire) {
                            continue;
                        }
                        cancel.store(true, Ordering::Release);
                        return Err(format!("命令已停止，续时确认失败：{e}"));
                    }
                }
            }
        }
    })
}

fn poll(id: &str, key: &str) -> Result<Value, String> {
    let mut active = ACTIVE.lock();
    let turn = active.as_mut().filter(|t| t.id == id).ok_or("任务已停止")?;
    let run = turn
        .running
        .as_ref()
        .filter(|r| r.key == key)
        .ok_or("命令已结束")?;
    match run.result.try_recv() {
        Ok(result) => {
            turn.running = None;
            result
        }
        Err(mpsc::TryRecvError::Disconnected) => {
            turn.running = None;
            Err("终端通信中断".into())
        }
        Err(mpsc::TryRecvError::Empty) => {
            let elapsed = run.started.elapsed().as_secs();
            let output = run.output.clone();
            drop(active);
            let mut v = if elapsed >= 5 {
                let [out, err] = output.snapshot();
                report(&out, &err, 0, false)
            } else {
                json!({})
            };
            v["running"] = json!(key);
            v["elapsed"] = json!(elapsed);
            Ok(v)
        }
    }
}

fn report(out: &str, err: &str, code: i32, truncated: bool) -> Value {
    let cap = |s: &str| s.chars().take(8000).collect::<String>();
    let stdout = cap(out);
    let stderr = cap(err);
    json!({"code":code,"stdout":stdout,"stderr":stderr,"truncated":truncated || stdout.len()!=out.len() || stderr.len()!=err.len()})
}

fn approve(
    app: &AppHandle,
    id: &str,
    preview: Value,
    renew: bool,
    finished: &AtomicBool,
) -> Result<(), String> {
    let label = format!("terminal-review-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let (tx, rx) = mpsc::channel();
    let cancelled = {
        let mut active = ACTIVE.lock();
        let t = active.as_mut().filter(|t| t.id == id).ok_or("任务已停止")?;
        if t.review.is_some() || (!renew && t.running.is_some()) {
            return Err("已有命令等待确认".into());
        }
        t.review = Some(Review {
            label: label.clone(),
            preview,
            decision: tx,
        });
        t.cancelled.clone()
    };
    let visible = || {
        app.get_webview_window(&crate::windows::ui_label("ai-chat"))
            .is_some_and(|w| w.is_visible().unwrap_or(false))
    };
    let approved = (|| -> Result<(), String> {
        if !visible() {
            return Err("对话窗口已关闭".into());
        }
        let w = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("agent-review.html".into()))
            .title("efto · 确认终端命令")
            .inner_size(720., 540.)
            .min_inner_size(480., 400.)
            .center()
            .on_navigation(|url| {
                url.path() == "/agent-review.html"
                    && matches!(
                        (url.scheme(), url.host_str()),
                        ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost"))
                    )
            })
            .build()
            .map_err(|e| e.to_string())?;
        let deadline = Instant::now() + Duration::from_secs(120);
        let result = loop {
            if Instant::now() >= deadline {
                break Err("等待确认超时".into());
            }
            if finished.load(Ordering::Acquire)
                || cancelled.load(Ordering::Acquire)
                || !visible()
                || app.get_webview_window(&label).is_none()
            {
                break Err("已取消命令".into());
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(true)
                    if Instant::now() < deadline
                        && visible()
                        && app.get_webview_window(&label).is_some() =>
                {
                    break Ok(())
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                _ => break Err("已拒绝执行".into()),
            }
        };
        let _ = w.destroy();
        result
    })();
    let _ = review(&label, Some(false));
    approved
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agent_renewal() {
        for reason in ["拒绝", "等待确认超时"] {
            let cancel = AtomicBool::new(false);
            let mut rounds = 0;
            let result = monitor(
                &cancel,
                |_| {
                    rounds += 1;
                    if rounds == 1 {
                        Ok(())
                    } else {
                        Err(reason.to_string())
                    }
                },
                Duration::from_millis(10),
                |stop| {
                    while !stop.load(Ordering::Acquire) {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    Err("cancelled".into())
                },
            );
            assert!(result.unwrap_err().contains(reason));
            assert_eq!(rounds, 2);
        }
        let (tx, rx) = mpsc::channel();
        let result = monitor(
            &AtomicBool::new(false),
            |done| {
                tx.send(()).unwrap();
                while !done.load(Ordering::Acquire) {
                    std::thread::yield_now();
                }
                Err("已结束".into())
            },
            Duration::from_millis(10),
            move |_| {
                rx.recv_timeout(Duration::from_secs(3)).unwrap();
                Ok(report(&"x".repeat(9000), "error", 3, false))
            },
        )
        .unwrap();
        assert_eq!(result["code"], 3);
        assert_eq!(result["truncated"], true);
        assert_eq!(result["stderr"], "error");
    }
    #[test]
    fn agent_review_is_single_use_and_bound_to_window() {
        // Both window destruction and host exit call stop(None).
        begin("", vec![]);
        let signal = ACTIVE.lock().as_ref().unwrap().cancelled.clone();
        stop(None);
        assert!(signal.load(Ordering::Acquire));
        let old = begin("", vec![]);
        let (tx, result) = mpsc::channel();
        ACTIVE.lock().as_mut().unwrap().running = Some(Running {
            key: "one".into(),
            started: Instant::now(),
            output: AgentOutput::default(),
            result,
        });
        assert!(poll(&old, "wrong").is_err());
        assert_eq!(poll(&old, "one").unwrap()["running"], "one");
        tx.send(Ok(json!({"code":0}))).unwrap();
        assert_eq!(poll(&old, "one").unwrap()["code"], 0);
        assert!(poll(&old, "one").is_err());
        let id = begin("", vec![]);
        for allow in [false, true] {
            let (tx, rx) = mpsc::channel();
            ACTIVE.lock().as_mut().unwrap().review = Some(Review {
                label: "host".into(),
                preview: json!("exact"),
                decision: tx,
            });
            assert!(review("plugin-ui-ai-chat", Some(true)).is_err());
            assert_eq!(review("host", None).unwrap(), "exact");
            assert!(rx.try_recv().is_err());
            review("host", Some(allow)).unwrap();
            assert!(review("host", Some(true)).is_err());
            assert_eq!(rx.recv().unwrap(), allow);
        }
        let (tx, rx) = mpsc::channel();
        ACTIVE.lock().as_mut().unwrap().review = Some(Review {
            label: "pending".into(),
            preview: Value::Null,
            decision: tx,
        });
        stop(Some(&id));
        assert!(rx.recv().is_err());
        assert!(review("pending", Some(true)).is_err());
        assert!(review("host", Some(true)).is_err());
    }
}

#[cfg(test)]
mod integration {
    use super::*;
    use efto_jsrt::{Host, PluginContext, PluginRuntime, StartRequest};
    use std::path::PathBuf;
    #[cfg(windows)]
    const COMMANDS: [&str; 3] = [
        "Get-ChildItem -Name",
        "Get-Content sample.txt",
        "(Get-Content sample.txt).ToUpper()",
    ];
    #[cfg(unix)]
    const COMMANDS: [&str; 3] = [
        "ls",
        "grep needle sample.txt",
        "python3 -c 'print(open(\"sample.txt\").read().upper())'",
    ];
    struct TestHost {
        root: PathBuf,
        dir: tempfile::TempDir,
        done: mpsc::Sender<Value>,
    }
    impl Host for TestHost {
        fn call(
            &self,
            _: &str,
            module: &str,
            method: &str,
            args: &[Value],
        ) -> Result<Value, String> {
            match (module, method) {
                ("module", _) => {
                    efto_jsrt::modules::handle(&self.root, method, args).map_err(|e| e.to_string())
                }
                ("ai", "beginTerminal") => Ok(json!({"id":"test","shell":"bash"})),
                ("ai", "chat") => {
                    let messages = args[0]["messages"].as_array().ok_or("missing messages")?;
                    let n = messages.iter().filter(|m| m["role"] == "assistant").count();
                    let result = messages.last().unwrap()["content"].as_str().unwrap_or("");
                    if !result.contains(
                        ["文件", "sample.txt", "needle", "NEEDLE"]
                            .get(n)
                            .ok_or("too many calls")?,
                    ) {
                        return Err(format!("unexpected tool result {result}"));
                    }
                    let action = match COMMANDS.get(n) {
                        Some(c) => json!({"tool":"terminal","command":c,"purpose":"test"}),
                        None => json!({"answer":"完成"}),
                    };
                    Ok(json!({"content":action.to_string()}))
                }
                ("ai", "terminal") => {
                    if args[0]["command"] == COMMANDS[0] {
                        return Ok(
                            json!({"running":"first","elapsed":61,"stdout":"preview","stderr":"","truncated":false}),
                        );
                    }
                    let command = if args[0]["poll"] == "first" {
                        COMMANDS[0]
                    } else {
                        args[0]["command"].as_str().ok_or("missing command")?
                    };
                    if !COMMANDS.contains(&command) || args[0]["id"] != "test" {
                        return Err("unexpected command".into());
                    }
                    let r = AgentTerminal::prepare(command, self.dir.path().to_owned())?
                        .execute(&AtomicBool::new(false))
                        .map_err(|e| e.to_string())?;
                    Ok(
                        json!({"stdout":r.stdout,"stderr":r.stderr,"code":r.code,"truncated":r.truncated}),
                    )
                }
                ("ui", "postMessage") if args[0] == "done" || args[0] == "error" => {
                    let _ = self.done.send(args[1].clone());
                    Ok(Value::Null)
                }
                _ => Ok(Value::Null),
            }
        }
        fn send_to_ui(&self, _: &str, _: &str, _: &Value) {}
    }

    #[test]
    fn ai_chat_v8_terminal_loop() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../plugins/ai-chat")
            .canonicalize()
            .unwrap();
        let (done, rx) = mpsc::channel();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("sample.txt"), "needle").unwrap();
        let mut rt = PluginRuntime::new(Arc::new(TestHost {
            root: root.clone(),
            dir,
            done,
        }));
        let ctx = PluginContext {
            plugin_id: "ai-chat".into(),
            root: root.display().to_string(),
            version: "1".into(),
            locale: "zh-CN".into(),
            theme: "light".into(),
            host_version: "test".into(),
        };
        rt.start(StartRequest {
            ctx,
            entry: root.join("main.js"),
        })
        .unwrap();
        rt.ui_message(
            "ai-chat",
            "ask",
            json!({"id":"abc","agent":true,"messages":[{"role":"user","content":"文件"}]}),
        )
        .unwrap();
        let reply = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(reply["content"], "完成", "{reply}");
        rt.stop_all();
    }
}
