//! Only the one-shot, host-owned review window can approve its own plan.
use efto_core::exec::AgentTerminal;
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
struct Turn {
    id: String,
    cancelled: Arc<AtomicBool>,
    review: Option<Review>,
}
static ACTIVE: Mutex<Option<Turn>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);

pub fn begin() -> String {
    let id = NEXT.fetch_add(1, Ordering::Relaxed).to_string();
    let mut active = ACTIVE.lock();
    if let Some(old) = active.take() {
        old.cancelled.store(true, Ordering::Release);
    }
    *active = Some(Turn {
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
    let purpose = opts["purpose"]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 1000)
        .ok_or("缺少目的或目的过长")?;
    let attachments = match opts.get("attachments") {
        Some(paths) => serde_json::from_value(paths.clone()).map_err(|_| "附件路径格式错误")?,
        None => Vec::new(),
    };
    let plan = AgentTerminal::prepare(
        opts["command"].as_str().ok_or("缺少命令")?,
        dirs::home_dir().ok_or("无法获取主目录")?,
    )?.with_attachments(attachments)?;
    let label = format!("terminal-review-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let (tx, rx) = mpsc::channel();
    let cancelled = {
        let mut active = ACTIVE.lock();
        let t = active.as_mut().filter(|t| t.id == id).ok_or("任务已停止")?;
        if t.review.is_some() {
            return Err("已有命令等待确认".into());
        }
        t.review = Some(Review {
            label: label.clone(),
            preview: json!({"purpose":purpose,"plan":plan.preview()}),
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
            if cancelled.load(Ordering::Acquire)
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
    approved?;
    let r = plan.execute(&cancelled).map_err(|e| e.to_string())?;
    let cap = |s: &str| s.chars().take(8000).collect::<String>();
    let stdout = cap(&r.stdout);
    let stderr = cap(&r.stderr);
    Ok(
        json!({"code":r.code,"stdout":stdout,"stderr":stderr,"truncated":r.truncated || stdout.len()!=r.stdout.len() || stderr.len()!=r.stderr.len()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agent_review_is_single_use_and_bound_to_window() {
        let id = begin();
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

#[cfg(all(test, unix))]
mod integration {
    use super::*;
    use efto_jsrt::{Host, PluginContext, PluginRuntime, StartRequest};
    use std::path::PathBuf;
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
                    let command = args[0]["command"].as_str().ok_or("missing command")?;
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
