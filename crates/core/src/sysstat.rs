//! 系统状态采集的**纯数据层**：类型、换算、差分、健康阈值。
//!
//! 这里不碰任何平台 API，只负责把采集层喂进来的原始计数换算成界面要显示的形态，
//! 因此可以在任意平台单测。平台采集在 `efto-app` 的 `sysstat` 模块里。

use serde::{Deserialize, Serialize};

/// 一次快照里的单项：拿到值，或拿到明确原因。
///
/// 采集失败**不能**退化成 0——0% 与「读不到」在界面上必须是两件事（硬性约定 3）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Reading<T> {
    /// 正常读数
    Ok { value: T },
    /// 需要两次采样才有基线（CPU / GPU / 进程 CPU）
    Sampling,
    /// 该平台/该机器不适用，例如台式机没有电池
    NotApplicable { reason: String },
    /// 拿不到，需要让用户知道原因
    Unavailable { reason: String },
}

impl<T> Reading<T> {
    pub fn ok(value: T) -> Self {
        Self::Ok { value }
    }

    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self::Unavailable {
            reason: reason.into(),
        }
    }

    pub fn not_applicable(reason: impl Into<String>) -> Self {
        Self::NotApplicable {
            reason: reason.into(),
        }
    }

    pub fn value(&self) -> Option<&T> {
        match self {
            Self::Ok { value } => Some(value),
            _ => None,
        }
    }
}

/// 一个磁盘卷。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiskUsage {
    /// 盘符（`C:`）或挂载点（`/`）
    pub mount: String,
    /// 卷标；为空时界面回退到 `mount`
    pub label: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

impl DiskUsage {
    pub fn used_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.free_bytes)
    }

    /// 已用百分比；总量为 0 时返回 `None`（不给假百分比）。
    pub fn used_percent(&self) -> Option<f64> {
        percent(self.used_bytes(), self.total_bytes)
    }
}

/// 电池。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatteryState {
    Charging,
    Discharging,
    Full,
    /// 接电但系统没说是充电还是充满
    AcUnknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatteryStatus {
    /// 0–100
    pub percent: u8,
    pub state: BatteryState,
    /// 剩余分钟数；系统没估出来时为 `None`
    pub minutes_left: Option<u32>,
}

/// 一块网络接口。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetInterface {
    pub name: String,
    /// `ethernet` / `wifi` / `other`
    pub kind: String,
    /// IPv4 / IPv6 地址，可能多条
    pub addresses: Vec<String>,
    pub up: bool,
    /// 仅 Wi-Fi 可能有
    pub ssid: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetStatus {
    pub interfaces: Vec<NetInterface>,
    /// 是否存在默认路由
    pub has_default_route: bool,
}

/// 一个进程的两个度量。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessUsage {
    pub pid: u32,
    pub name: String,
    /// CPU 百分比（已按核数归一，与任务管理器同口径）
    pub cpu_percent: f64,
    pub memory_bytes: u64,
}

/// 一个 GPU 适配器。利用率是全局合计，不挂在单个适配器上——
/// 多适配器时按 LUID 拆分需要驱动侧配合，拿不准就不假装分得清。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GpuAdapter {
    pub name: String,
    /// 显存总量；拿不到时 `None`
    pub vram_bytes: Option<u64>,
}

/// 一次完整快照。字段顺序即界面分组顺序。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SysSnapshot {
    /// 采集时刻（毫秒时间戳，供前端判断数据新鲜度）
    pub sampled_at_ms: i64,
    /// 总体 CPU 百分比
    pub cpu_percent: Reading<f64>,
    /// 每核百分比；核数过多时由采集层截断
    pub cpu_cores: Reading<Vec<f64>>,
    /// 逻辑核数
    pub cpu_cores_total: usize,
    pub memory_used_bytes: Reading<u64>,
    pub memory_total_bytes: Reading<u64>,
    pub disks: Reading<Vec<DiskUsage>>,
    pub battery: Reading<BatteryStatus>,
    pub network: Reading<NetStatus>,
    pub processes_cpu: Reading<Vec<ProcessUsage>>,
    pub processes_mem: Reading<Vec<ProcessUsage>>,
    pub gpus: Reading<Vec<GpuAdapter>>,
    /// GPU 全局利用率（所有 GPU 引擎合计）
    pub gpu_utilization: Reading<f64>,
}

impl SysSnapshot {
    /// 全部指标都失败的快照（采集线程未启动或已停止时用）。
    pub fn all_unavailable(reason: &str) -> Self {
        let r = || Reading::<f64>::unavailable(reason);
        Self {
            sampled_at_ms: 0,
            cpu_percent: r(),
            cpu_cores: Reading::unavailable(reason),
            cpu_cores_total: 0,
            memory_used_bytes: Reading::unavailable(reason),
            memory_total_bytes: Reading::unavailable(reason),
            disks: Reading::unavailable(reason),
            battery: Reading::unavailable(reason),
            network: Reading::unavailable(reason),
            processes_cpu: Reading::unavailable(reason),
            processes_mem: Reading::unavailable(reason),
            gpus: Reading::unavailable(reason),
            gpu_utilization: Reading::unavailable(reason),
        }
    }
}

/// `part / total` 的百分比，总量为 0 时给 `None`。
pub fn percent(part: u64, total: u64) -> Option<f64> {
    if total == 0 {
        return None;
    }
    Some((part as f64 / total as f64) * 100.0).map(|v| (v * 10.0).round() / 10.0)
}

/// 时间片差分：两次累计计数器之间，`busy` 占比。
///
/// `prev` / `cur` 都是 `(busy, total)` 的累计值。累计值回绕或相同（采样间隔太短）时返回
/// `None`，由调用方保留上一次结果——不能拿 0 冒充。
pub fn delta_percent(prev: (u64, u64), cur: (u64, u64)) -> Option<f64> {
    let busy = cur.0.checked_sub(prev.0)?;
    let total = cur.1.checked_sub(prev.1)?;
    if total == 0 {
        return None;
    }
    Some(((busy as f64 / total as f64) * 1000.0).round() / 10.0)
}

/// 多核各自差分并求总体；某个核的差分停摆时跳过该核（不塞 0）。
pub fn delta_cores(prev: &[(u64, u64)], cur: &[(u64, u64)]) -> (Option<f64>, Vec<f64>) {
    let mut cores = Vec::new();
    let mut busy_sum = 0u64;
    let mut total_sum = 0u64;
    for (p, c) in prev.iter().zip(cur.iter()) {
        let busy = c.0.saturating_sub(p.0);
        let total = c.1.saturating_sub(p.1);
        if total == 0 {
            continue;
        }
        busy_sum += busy;
        total_sum += total;
        cores.push(((busy as f64 / total as f64) * 1000.0).round() / 10.0);
    }
    let overall = if total_sum == 0 {
        None
    } else {
        Some(((busy_sum as f64 / total_sum as f64) * 1000.0).round() / 10.0)
    };
    (overall, cores)
}

/// 切片的 CPU 时间差分 → 各进程 CPU 占比（按核数归一，与任务管理器同口径）。
///
/// `prev` 是上一轮的 `pid → 累计 CPU 时间（纳秒或 100ns，调用方保证同单位）`，
/// `elapsed` 是两轮之间的墙钟时长（同单位）。
pub fn process_cpu_percent(
    prev: &std::collections::HashMap<u32, u64>,
    cur: &std::collections::HashMap<u32, u64>,
    elapsed: u64,
    cores: usize,
) -> std::collections::HashMap<u32, f64> {
    let mut out = std::collections::HashMap::new();
    if elapsed == 0 || cores == 0 {
        return out;
    }
    for (pid, now) in cur {
        let Some(before) = prev.get(pid) else {
            // 上一轮没有这个进程：没有基线，跳过而不是按 0 计算
            continue;
        };
        let delta = now.saturating_sub(*before);
        let ratio = delta as f64 / elapsed as f64 / cores as f64 * 100.0;
        out.insert(*pid, (ratio * 10.0).round() / 10.0);
    }
    out
}

/// 人类可读字节数：`1.0 GB`。
///
/// 用 1024 进制，与 Windows 资源管理器、macOS 活动监视器的「内存」列一致。
pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    // 10 GB 以上不留小数，读起来更安静
    if value >= 10.0 || unit == 0 {
        format!("{:.0} {}", value, UNITS[unit])
    } else {
        format!("{:.1} {}", value, UNITS[unit])
    }
}

/// 剩余时间：`2 小时 05 分` / `45 分`。
pub fn human_minutes(minutes: u32) -> String {
    if minutes >= 60 {
        format!("{} 小时 {:02} 分", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} 分")
    }
}

/// 指标的健康分档，前端按它决定进度条颜色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    Normal,
    Warn,
    Critical,
}

/// 百分比 → 健康档：<75 正常、75–89 警告、≥90 危险。
pub fn health(percent: f64) -> Health {
    if percent >= 90.0 {
        Health::Critical
    } else if percent >= 75.0 {
        Health::Warn
    } else {
        Health::Normal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_guards_zero_total() {
        assert_eq!(percent(1, 0), None);
        assert_eq!(percent(0, 100), Some(0.0));
        assert_eq!(percent(50, 100), Some(50.0));
        // 三分之一保留一位小数
        assert_eq!(percent(1, 3), Some(33.3));
    }

    #[test]
    fn delta_percent_needs_a_baseline() {
        assert_eq!(delta_percent((10, 100), (60, 200)), Some(50.0));
        // 计数器回绕：cur < prev
        assert_eq!(delta_percent((100, 200), (10, 100)), None);
        // 间隔太短，总时间没变
        assert_eq!(delta_percent((10, 100), (10, 100)), None);
    }

    #[test]
    fn delta_cores_skips_stalled_core() {
        let prev = vec![(0, 100), (50, 100), (0, 0)];
        let cur = vec![(50, 200), (50, 100), (0, 0)];
        let (overall, cores) = delta_cores(&prev, &cur);
        // 第二核没变化、第三核没数据，都不参与
        assert_eq!(cores, vec![50.0]);
        assert_eq!(overall, Some(50.0));
    }

    #[test]
    fn process_cpu_percent_skips_new_processes() {
        let mut prev = std::collections::HashMap::new();
        prev.insert(1u32, 0u64);
        let mut cur = std::collections::HashMap::new();
        cur.insert(1u32, 1_000_000_000); // 1 秒 CPU 时间
        cur.insert(2u32, 5_000_000_000); // 新进程，没有基线
        let out = process_cpu_percent(&prev, &cur, 2_000_000_000, 1);
        assert_eq!(out.get(&1), Some(&50.0));
        assert!(!out.contains_key(&2));
    }

    #[test]
    fn human_bytes_uses_1024_and_drops_noise() {
        assert_eq!(human_bytes(0), "0 B");
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(1024), "1.0 KB");
        assert_eq!(human_bytes(1536), "1.5 KB");
        assert_eq!(human_bytes(10 * 1024 * 1024 * 1024), "10 GB");
        assert_eq!(human_bytes(1024u64.pow(4)), "1.0 TB");
    }

    #[test]
    fn human_minutes_splits_hours() {
        assert_eq!(human_minutes(45), "45 分");
        assert_eq!(human_minutes(125), "2 小时 05 分");
    }

    #[test]
    fn health_thresholds() {
        assert_eq!(health(0.0), Health::Normal);
        assert_eq!(health(74.9), Health::Normal);
        assert_eq!(health(75.0), Health::Warn);
        assert_eq!(health(89.9), Health::Warn);
        assert_eq!(health(90.0), Health::Critical);
    }

    #[test]
    fn disk_used_percent_uses_free() {
        let d = DiskUsage {
            mount: "C:".into(),
            label: "系统".into(),
            total_bytes: 200,
            free_bytes: 50,
        };
        assert_eq!(d.used_bytes(), 150);
        assert_eq!(d.used_percent(), Some(75.0));

        let empty = DiskUsage {
            mount: "Z:".into(),
            label: String::new(),
            total_bytes: 0,
            free_bytes: 0,
        };
        assert_eq!(empty.used_percent(), None);
    }
}