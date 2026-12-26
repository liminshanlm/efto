//! 启动器性能探针：默认关闭；开启后只把「匿名会话编号 + 分段名 + 毫秒数 + 成功标志」
//! 追加进 `~/.efto/perf/samples.jsonl`，不采集查询词、路径或参数，也不上传。
//!
//! 开关：`settings.json` 的 `perf_probe_enabled`，或环境变量 `EFTO_PERF_PROBE=1`
//! （基准脚本用后者，避免改用户设置）。关闭时一条样本都不写、也不创建样本文件。

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use parking_lot::Mutex;

use efto_core::bench::{samples_to_jsonl, Sample};

/// 内存里保留的最近样本数上限：探针长跑开启时只 push 不淘汰会无上限增长。
/// 落盘仍是每次 `record` 追加（报告数据不丢），这里只约束进程内存。
const MAX_BUFFERED_SAMPLES: usize = 512;

/// 进程启动时刻：用于「进程入口 → 缓存可搜索」分段。越早打点越准。
pub fn mark_process_start() {
    let _ = PROCESS_START.get_or_init(Instant::now);
}

static PROCESS_START: once_cell::sync::OnceCell<Instant> = once_cell::sync::OnceCell::new();

pub fn process_start() -> Instant {
    *PROCESS_START.get_or_init(Instant::now)
}

fn env_enabled() -> bool {
    matches!(
        std::env::var("EFTO_PERF_PROBE").ok().as_deref(),
        Some("1") | Some("true") | Some("TRUE") | Some("on")
    )
}

pub fn samples_path() -> PathBuf {
    efto_core::fsutil::data_root().join("perf").join("samples.jsonl")
}

pub struct PerfProbe {
    /// 运行时开关：settings.perf_probe_enabled 生效后的值
    enabled: bool,
    seq: AtomicU64,
    samples: Mutex<Vec<Sample>>,
    /// 样本文件路径；None 用默认 `~/.efto/perf/samples.jsonl`（测试注入临时目录）
    path: Option<PathBuf>,
}

impl PerfProbe {
    pub fn new(settings_enabled: bool) -> Self {
        Self {
            enabled: settings_enabled || env_enabled(),
            seq: AtomicU64::new(1),
            samples: Mutex::new(Vec::new()),
            path: None,
        }
    }

    /// 显式指定开关（基准脚本的 `--probe on|off`）：忽略设置文件与环境变量。
    pub fn forced(enabled: bool) -> Self {
        Self {
            enabled,
            seq: AtomicU64::new(1),
            samples: Mutex::new(Vec::new()),
            path: None,
        }
    }

    /// 测试用：把样本写到指定路径，避免碰用户 `~/.efto`。
    #[cfg(test)]
    pub fn with_path(enabled: bool, path: PathBuf) -> Self {
        Self {
            enabled,
            seq: AtomicU64::new(1),
            samples: Mutex::new(Vec::new()),
            path: Some(path),
        }
    }

    fn file_path(&self) -> PathBuf {
        self.path.clone().unwrap_or_else(samples_path)
    }

    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on || env_enabled();
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// 新会话编号：自增匿名序号，不含时间与输入。
    pub fn new_session(&self) -> String {
        format!("s{}", self.seq.fetch_add(1, Ordering::Relaxed))
    }

    /// 记一条样本。探针关闭时什么都不做（也不建文件）。
    pub fn record(&self, session: &str, name: &str, ms: f64, ok: bool) {
        if !self.enabled {
            return;
        }
        let sample = Sample {
            session: session.to_string(),
            name: name.to_string(),
            ms: if ok { ms.max(0.0) } else { 0.0 },
            ok,
        };
        {
            let mut buf = self.samples.lock();
            if buf.len() >= MAX_BUFFERED_SAMPLES {
                // 淘汰最旧的一半：摊还 O(1)，不每次搬整个数组
                let drop_n = buf.len() - MAX_BUFFERED_SAMPLES / 2;
                buf.drain(..drop_n);
            }
            buf.push(sample.clone());
        }
        let line = samples_to_jsonl(&[sample]);
        let path = self.file_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            let _ = f.write_all(line.as_bytes());
        }
    }

    /// 只读汇总：读 samples.jsonl 做报告（探针关闭也允许读已有样本，用于回归对比）。
    pub fn load_samples(path: &std::path::Path) -> Vec<Sample> {
        let mut out = Vec::new();
        let Ok(text) = std::fs::read_to_string(path) else {
            return out;
        };
        for line in text.lines() {
            let t = line.trim();
            if t.is_empty() {
                continue;
            }
            if let Ok(s) = serde_json::from_str::<Sample>(t) {
                out.push(s);
            }
        }
        out
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_probe_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("perf").join("samples.jsonl");
        let probe = PerfProbe::with_path(false, path.clone());
        probe.record("s1", "input_to_frame", 12.0, true);
        assert!(probe.samples.lock().is_empty());
        assert!(!path.exists(), "探针关闭时不得创建样本文件");
    }

    #[test]
    fn enabled_probe_appends_jsonl_without_query_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("perf").join("samples.jsonl");
        let probe = PerfProbe::with_path(true, path.clone());
        probe.record("s1", "wake_focus", 4.5, true);
        probe.record("s1", "input_to_frame", 9.0, true);
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        let v: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(v["session"], "s1");
        assert_eq!(v["name"], "wake_focus");
        assert!(v.get("query").is_none());
    }

    #[test]
    fn session_ids_are_anonymous_and_increasing() {
        let probe = PerfProbe::new(false);
        let a = probe.new_session();
        let b = probe.new_session();
        assert_eq!(a, "s1");
        assert_eq!(b, "s2");
        assert!(!a.contains('/') && !a.contains(' '));
    }
}
