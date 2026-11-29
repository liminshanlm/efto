//! 系统状态采集：把平台原始计数换算成 [`SysSnapshot`]。
//!
//! 分工：
//! - 平台侧（[`platform`]）只负责把「当前累计计数 + 瞬时值」读出来；
//! - 本模块持有上一轮基线，做差分、进程 TOP 排序与截断，产出一份可直接给前端的数据。
//!
//! 这里不启动后台线程：采样由前端在窗口可见时逐次调用，窗口隐藏即没有调用，
//! 进程 CPU 占用自然归零。

use std::collections::HashMap;

use efto_core::sysstat::{
    delta_cores, delta_percent, process_cpu_percent, BatteryStatus, DiskUsage, GpuAdapter,
    NetStatus, ProcessUsage, Reading, SysSnapshot,
};

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "win.rs"]
pub mod platform;

/// 每核百分比列表的展示上限：窗口放不下更多。
pub const MAX_CORES_SHOWN: usize = 16;
/// 进程 TOP 条数。
pub const TOP_PROCESSES: usize = 5;

/// 平台采集的瞬时读数。字段为 `None` / `NotApplicable` 表示该平台拿不到。
#[derive(Debug, Default)]
pub struct Instant {
    /// 逻辑核数：即使还没有 CPU 基线也要能报出来
    pub cores_total: usize,
    /// `(busy, total)` 累计计数
    pub cpu: Option<(u64, u64)>,
    /// 每核的 `(busy, total)` 累计计数（需要本进程自己差分，如 macOS）
    pub cpu_cores: Vec<(u64, u64)>,
    /// 平台已算好的每核百分比（如 Windows PDH 计数器直接给百分比）。
    /// 有值时优先用它，不再走差分——否则首两轮必然没有基线。
    pub cpu_core_percents: Option<Vec<f64>>,
    /// `(used, total)` 字节
    pub memory: Option<(u64, u64)>,
    pub disks: Option<Reading<Vec<DiskUsage>>>,
    pub battery: Option<Reading<BatteryStatus>>,
    pub network: Option<Reading<NetStatus>>,
    pub processes: Option<Reading<Vec<ProcSample>>>,
    pub gpus: Option<Reading<Vec<GpuAdapter>>>,
    /// GPU 全局利用率（所有引擎合计）
    pub gpu_utilization: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct ProcSample {
    pub pid: u32,
    pub name: String,
    /// 累计 CPU 时间（纳秒）
    pub cpu_time_ns: u64,
    pub memory_bytes: u64,
}

/// 差分所需的上一轮状态。
#[derive(Debug, Default)]
pub struct Baseline {
    cpu: Option<(u64, u64)>,
    cpu_cores: Vec<(u64, u64)>,
    /// `pid → 累计 CPU 时间`，每轮按当前进程集合裁剪，不无限累积
    processes: HashMap<u32, u64>,
    sampled_at_ms: i64,
    /// 上一轮的 CPU / GPU 结果：本轮差分停摆时沿用它，不用 0 冒充
    last_cpu: Option<Reading<f64>>,
    last_gpu: Option<Reading<f64>>,
    last_processes_cpu: Option<Reading<Vec<ProcessUsage>>>,
}

/// 平台采集入口。
pub fn sample() -> Instant {
    platform::sample()
}

/// 当前毫秒时间戳。
fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 把瞬时读数与基线合成一份快照，并滚动基线。
pub fn compose(base: &mut Baseline, now: Instant) -> SysSnapshot {
    let sampled_at_ms = now_ms();

    // ---------- CPU ----------
    let cpu_percent = match (base.cpu, now.cpu) {
        (Some(prev), Some(cur)) => match delta_percent(prev, cur) {
            Some(v) => Reading::ok(v),
            // 差分停摆：沿用上一轮，没有就报采样中
            None => base.last_cpu.clone().unwrap_or(Reading::Sampling),
        },
        _ => {
            if now.cpu.is_none() {
                Reading::unavailable("当前平台无法读取 CPU 时间")
            } else {
                Reading::Sampling
            }
        }
    };

    let cpu_cores = if let Some(percents) = now.cpu_core_percents.clone() {
        // 平台自己给了每核百分比（PDH），直接用，不走差分
        if percents.is_empty() {
            Reading::Sampling
        } else {
            let mut shown = percents;
            shown.truncate(MAX_CORES_SHOWN);
            Reading::ok(shown)
        }
    } else if now.cpu_cores.is_empty() {
        if now.cpu.is_none() {
            Reading::unavailable("当前平台无法读取每核时间")
        } else {
            Reading::Sampling
        }
    } else if base.cpu_cores.is_empty() {
        Reading::Sampling
    } else {
        let (_, mut cores) = delta_cores(&base.cpu_cores, &now.cpu_cores);
        if cores.is_empty() {
            Reading::Sampling
        } else {
            cores.truncate(MAX_CORES_SHOWN);
            Reading::ok(cores)
        }
    };

    // ---------- 进程 ----------
    let elapsed_ns = if base.sampled_at_ms > 0 {
        ((sampled_at_ms - base.sampled_at_ms).max(0) as u64) * 1_000_000
    } else {
        0
    };
    let mut cpu_times: HashMap<u32, u64> = HashMap::new();
    let (processes_cpu, processes_mem) = match &now.processes {
        None => (
            Reading::unavailable("当前平台无法枚举进程"),
            Reading::unavailable("当前平台无法枚举进程"),
        ),
        Some(Reading::Ok { value: list }) => {
            for p in list {
                cpu_times.insert(p.pid, p.cpu_time_ns);
            }
            let shares = process_cpu_percent(
                &base.processes,
                &cpu_times,
                elapsed_ns,
                now.cores_total.max(1),
            );
            let cpu_top = if shares.is_empty() {
                base.last_processes_cpu.clone().unwrap_or(Reading::Sampling)
            } else {
                Reading::ok(top_by_cpu(list, &shares))
            };
            (cpu_top, Reading::ok(top_by_mem(list, &shares)))
        }
        Some(other) => (
            degrade_process(other),
            degrade_process(other),
        ),
    };

    // ---------- GPU ----------
    let gpus = match now.gpus {
        Some(r) => r,
        None => Reading::unavailable("当前平台无法枚举 GPU"),
    };
    let gpu_utilization = match now.gpu_utilization {
        Some(v) => Reading::ok(v),
        None => match &gpus {
            Reading::Ok { value: list } if !list.is_empty() => {
                Reading::unavailable("当前驱动未提供 GPU 性能计数器")
            }
            Reading::NotApplicable { .. } => Reading::not_applicable("未检测到可用的 GPU 适配器"),
            _ => base.last_gpu.clone().unwrap_or(Reading::Sampling),
        },
    };

    let snap = SysSnapshot {
        sampled_at_ms,
        cpu_percent: cpu_percent.clone(),
        cpu_cores,
        cpu_cores_total: now.cores_total,
        memory_used_bytes: match now.memory {
            Some((used, _)) => Reading::ok(used),
            None => Reading::unavailable("当前平台无法读取内存"),
        },
        memory_total_bytes: match now.memory {
            Some((_, total)) => Reading::ok(total),
            None => Reading::unavailable("当前平台无法读取内存"),
        },
        disks: now
            .disks
            .unwrap_or_else(|| Reading::unavailable("当前平台无法枚举磁盘")),
        battery: now
            .battery
            .unwrap_or_else(|| Reading::unavailable("当前平台无法读取电池")),
        network: now
            .network
            .unwrap_or_else(|| Reading::unavailable("当前平台无法读取网络状态")),
        processes_cpu: processes_cpu.clone(),
        processes_mem,
        gpus,
        gpu_utilization: gpu_utilization.clone(),
    };

    // ---------- 基线滚动 ----------
    if now.cpu.is_some() {
        base.cpu = now.cpu;
    }
    if !now.cpu_cores.is_empty() {
        base.cpu_cores = now.cpu_cores;
    }
    // 只保留本轮仍存在的 pid，避免长期运行后表无限增长
    base.processes = cpu_times;
    base.sampled_at_ms = sampled_at_ms;
    base.last_cpu = Some(cpu_percent);
    base.last_gpu = Some(gpu_utilization);
    base.last_processes_cpu = Some(processes_cpu);

    snap
}

fn top_by_cpu(list: &[ProcSample], shares: &HashMap<u32, f64>) -> Vec<ProcessUsage> {
    let mut rows: Vec<ProcessUsage> = list
        .iter()
        .map(|p| ProcessUsage {
            pid: p.pid,
            name: p.name.clone(),
            cpu_percent: shares.get(&p.pid).copied().unwrap_or(0.0),
            memory_bytes: p.memory_bytes,
        })
        .collect();
    rows.sort_by(|a, b| b.cpu_percent.total_cmp(&a.cpu_percent));
    rows.truncate(TOP_PROCESSES);
    rows
}

fn top_by_mem(list: &[ProcSample], shares: &HashMap<u32, f64>) -> Vec<ProcessUsage> {
    let mut rows: Vec<ProcessUsage> = list
        .iter()
        .map(|p| ProcessUsage {
            pid: p.pid,
            name: p.name.clone(),
            cpu_percent: shares.get(&p.pid).copied().unwrap_or(0.0),
            memory_bytes: p.memory_bytes,
        })
        .collect();
    rows.sort_by(|a, b| b.memory_bytes.cmp(&a.memory_bytes));
    rows.truncate(TOP_PROCESSES);
    rows
}

/// 进程采集失败时，把采集层给的原因透传到两个视图（原因不能丢）。
fn degrade_process(r: &Reading<Vec<ProcSample>>) -> Reading<Vec<ProcessUsage>> {
    match r {
        Reading::Unavailable { reason } => Reading::unavailable(reason.clone()),
        Reading::NotApplicable { reason } => Reading::not_applicable(reason.clone()),
        // `Ok` 不会走到这里：上面已单独分支处理
        Reading::Sampling => Reading::Sampling,
        Reading::Ok { .. } => Reading::unavailable("进程采集结果异常"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instant_with_cpu(busy: u64, total: u64) -> Instant {
        Instant {
            cores_total: 4,
            cpu: Some((busy, total)),
            cpu_cores: vec![(busy / 4, total / 4); 4],
            ..Default::default()
        }
    }

    #[test]
    fn first_snapshot_reports_sampling_not_zero() {
        let mut base = Baseline::default();
        let snap = compose(&mut base, instant_with_cpu(100, 1000));
        assert_eq!(snap.cpu_percent, Reading::Sampling);
        assert_eq!(snap.cpu_cores, Reading::Sampling);
        assert_eq!(snap.cpu_cores_total, 4);
    }

    #[test]
    fn second_snapshot_gives_real_percent() {
        let mut base = Baseline::default();
        compose(&mut base, instant_with_cpu(100, 1000));
        let snap = compose(&mut base, instant_with_cpu(600, 2000));
        // (600-100) / (2000-1000) = 50%
        assert_eq!(snap.cpu_percent, Reading::ok(50.0));
        assert_eq!(snap.cpu_cores, Reading::ok(vec![50.0; 4]));
    }

    #[test]
    fn stalled_cpu_keeps_previous_value_instead_of_zero() {
        let mut base = Baseline::default();
        compose(&mut base, instant_with_cpu(100, 1000));
        compose(&mut base, instant_with_cpu(600, 2000));
        // 第三次计数没变：差分停摆，沿用上一轮的 50%
        let snap = compose(&mut base, instant_with_cpu(600, 2000));
        assert_eq!(snap.cpu_percent, Reading::ok(50.0));
    }

    #[test]
    fn unavailable_platform_reports_reason() {
        let mut base = Baseline::default();
        let snap = compose(&mut base, Instant::default());
        match snap.cpu_percent {
            Reading::Unavailable { reason } => assert!(!reason.is_empty()),
            other => panic!("应为不可用，实际 {other:?}"),
        }
    }

    #[test]
    fn gpu_without_counter_is_unavailable_not_zero() {
        let mut base = Baseline::default();
        let mut now = Instant::default();
        now.gpus = Some(Reading::ok(vec![GpuAdapter {
            name: "Test GPU".into(),
            vram_bytes: Some(8 << 30),
        }]));
        let snap = compose(&mut base, now);
        match snap.gpu_utilization {
            Reading::Unavailable { .. } => {}
            other => panic!("应为不可用，实际 {other:?}"),
        }
    }

    /// 真机自检：连采两次，确认每个读数要么有合理值、要么带原因。
    ///
    /// 这个用例读的是本机真实硬件，不同机器数值必然不同，所以只断言
    /// 「形状正确」（范围、非空、正数），不断言具体数字。
    #[test]
    fn real_sample_is_plausible() {
        let mut base = Baseline::default();
        compose(&mut base, super::sample());
        std::thread::sleep(std::time::Duration::from_millis(250));
        let snap = compose(&mut base, super::sample());

        // 内存总量必须读得到：这一项在任何 Windows / macOS 上都不该失败
        match &snap.memory_total_bytes {
            Reading::Ok { value } => assert!(*value > 0, "内存总量应为正"),
            other => panic!("内存总量不可用: {other:?}"),
        }

        // CPU：两次采样后应给出 0–100 的百分比
        match &snap.cpu_percent {
            Reading::Ok { value } => {
                assert!(
                    (0.0..=100.0).contains(value),
                    "CPU 百分比应在 0–100，实际 {value}"
                );
            }
            other => panic!("CPU 两次采样后仍无值: {other:?}"),
        }

        // 磁盘：至少一个固定卷，且每个卷总量为正
        match &snap.disks {
            Reading::Ok { value } => {
                assert!(!value.is_empty(), "应至少列出一个固定卷");
                for d in value {
                    assert!(d.total_bytes > 0, "{} 总量应为正", d.mount);
                    assert!(d.free_bytes <= d.total_bytes, "{} 可用不应超过总量", d.mount);
                }
            }
            other => panic!("磁盘不可用: {other:?}"),
        }

        // 进程：TOP 列表非空，且按度量降序
        match &snap.processes_mem {
            Reading::Ok { value } => {
                assert!(!value.is_empty(), "进程 TOP 不应为空");
                let mut prev = u64::MAX;
                for p in value {
                    assert!(!p.name.is_empty(), "进程名不应为空");
                    assert!(p.memory_bytes <= prev, "应按内存降序");
                    prev = p.memory_bytes;
                }
            }
            other => panic!("进程不可用: {other:?}"),
        }

        // 每个「不可用 / 不适用」的分组都必须带原因，不能是空字符串
        for (name, reason) in [
            ("battery", reason_of(&snap.battery)),
            ("network", reason_of(&snap.network)),
            ("gpus", reason_of(&snap.gpus)),
        ] {
            if let Some(r) = reason {
                assert!(!r.trim().is_empty(), "{name} 标了不可用却没给原因");
            }
        }
    }

    fn reason_of<T>(r: &Reading<T>) -> Option<String> {
        match r {
            Reading::Unavailable { reason } => Some(reason.clone()),
            Reading::NotApplicable { reason } => Some(reason.clone()),
            _ => None,
        }
    }

    /// 排障用：打印一份完整快照。`cargo test -p efto-app dump_sample -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn dump_sample() {
        let mut base = Baseline::default();
        compose(&mut base, super::sample());
        std::thread::sleep(std::time::Duration::from_millis(600));
        let snap = compose(&mut base, super::sample());
        println!("{}", serde_json::to_string_pretty(&snap).unwrap());
    }
}