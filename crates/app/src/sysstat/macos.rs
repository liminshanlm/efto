//! macOS 采集实现：CPU / 内存 / 磁盘 / 电池 / 网络 / 进程 / GPU。
//!
//! 平台接口优先用 Mach / BSD 原生调用（`host_processor_info`、`host_statistics64`、
//! `getmntinfo`、`sysctl`）；只有电池、网卡清单这类没有稳定 C API 的项才调用系统自带命令。
//! 与 Windows 侧同一约定：读不到就返回 `None` / `Unavailable`，禁用 0 顶替。
//!
//! **本文件的采集接缝未在 macOS 真机上验证**（交付环境为 Windows），逐项验证步骤写在
//! `docs/macos-parity-todo.md` 的「系统状态」一行。

use std::mem::size_of;
use std::process::Command;

use efto_core::sysstat::{
    BatteryState, BatteryStatus, DiskUsage, GpuAdapter, NetInterface, NetStatus, Reading,
};

use super::{Instant, ProcSample};

pub fn sample() -> Instant {
    let (cpu, cpu_cores) = cpu_times();
    Instant {
        cores_total: cpu_cores.len().max(1),
        cpu,
        cpu_cores,
        cpu_core_percents: None,
        memory: memory(),
        disks: Some(disks()),
        battery: Some(battery()),
        network: Some(network()),
        processes: Some(processes()),
        gpus: Some(gpus()),
        gpu_utilization: gpu_utilization(),
    }
}

/// 跑一条系统命令并取 stdout；失败返回 `Err(原因)`。
///
/// 只用于采集系统信息（pmset / networksetup / ifconfig / ps / system_profiler），
/// 参数全是固定字面量，没有用户输入参与拼接。
fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd)
        .args(args)
        .output()
        .map_err(|e| format!("无法执行 {cmd}：{e}"))?;
    if !out.status.success() {
        return Err(format!("{cmd} 退出码 {}", out.status.code().unwrap_or(-1)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

// ---------------------------------------------------------------- Mach 绑定

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct VmStatistics64 {
    free_count: u32,
    active_count: u32,
    inactive_count: u32,
    wire_count: u32,
    zero_fill_count: u64,
    reactivations: u64,
    pageins: u64,
    pageouts: u64,
    faults: u64,
    cow_faults: u64,
    lookups: u64,
    hits: u64,
    purges: u64,
    purgeable_count: u32,
    speculative_count: u32,
    decompressions: u64,
    compressions: u64,
    swapins: u64,
    swapouts: u64,
    compressor_page_count: u32,
    throttled_count: u32,
    external_page_count: u32,
    internal_page_count: u32,
    total_uncompressed_pages_in_compressor: u64,
}

extern "C" {
    fn host_statistics64(host: u32, flavor: i32, info: *mut i32, count: *mut u32) -> i32;
    fn host_processor_info(
        host: u32,
        flavor: i32,
        out_processor_count: *mut u32,
        out_processor_info: *mut *mut i32,
        out_processor_info_count: *mut u32,
    ) -> i32;
    fn vm_deallocate(task: u32, address: usize, size: usize) -> i32;
    fn mach_host_self() -> u32;
    fn mach_task_self() -> u32;
    fn sysconf(name: i32) -> i64;
}

const HOST_VM_INFO64: i32 = 4;
const HOST_PROCESSOR_INFO: i32 = 2;
const PROCESSOR_CPU_LOAD_INFO: i32 = 2;
const HW_PAGESIZE: i32 = 29;
const CTL_HW: i32 = 6;
const HW_MEMSIZE: i32 = 24;

/// 每个 CPU 的累计计数（user / system / idle / nice 四元组）。
const CPU_STATE_USER: usize = 0;
const CPU_STATE_SYSTEM: usize = 1;
const CPU_STATE_IDLE: usize = 2;
const CPU_STATE_NICE: usize = 3;
const CPU_STATE_MAX: usize = 4;

fn total_physical_memory() -> u64 {
    let mut value: u64 = 0;
    let mut size = size_of::<u64>();
    let name: [i32; 2] = [CTL_HW, HW_MEMSIZE];
    // SAFETY: sysctl 签名固定，缓冲区与长度匹配
    let rc = unsafe {
        sysctl(
            name.as_ptr(),
            2,
            &mut value as *mut u64 as *mut u8,
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc == 0 {
        value
    } else {
        0
    }
}

extern "C" {
    fn sysctl(
        name: *const i32,
        namelen: u32,
        oldp: *mut u8,
        oldlenp: *mut usize,
        newp: *mut u8,
        newlen: usize,
    ) -> i32;
}

// ---------------------------------------------------------------- CPU

/// 总体与每核的 `(busy, total)` 累计计数。
fn cpu_times() -> (Option<(u64, u64)>, Vec<(u64, u64)>) {
    let mut count: u32 = 0;
    let mut info: *mut i32 = std::ptr::null_mut();
    let mut info_count: u32 = 0;
    // SAFETY: 按系统文档传入 flavor 与出参指针
    let rc = unsafe {
        host_processor_info(
            mach_host_self(),
            HOST_PROCESSOR_INFO,
            &mut count,
            &mut info,
            &mut info_count,
        )
    };
    if rc != 0 || info.is_null() || count == 0 {
        return (None, Vec::new());
    }
    let data = unsafe { std::slice::from_raw_parts(info, info_count as usize) };
    let mut cores = Vec::with_capacity(count as usize);
    let mut busy_sum = 0u64;
    let mut total_sum = 0u64;
    for i in 0..count as usize {
        let base = i * CPU_STATE_MAX;
        if base + CPU_STATE_MAX > data.len() {
            break;
        }
        let user = data[base + CPU_STATE_USER] as u64;
        let system = data[base + CPU_STATE_SYSTEM] as u64;
        let nice = data[base + CPU_STATE_NICE] as u64;
        let idle = data[base + CPU_STATE_IDLE] as u64;
        let busy = user + system + nice;
        let total = busy + idle;
        busy_sum += busy;
        total_sum += total;
        cores.push((busy, total));
    }
    // SAFETY: vm_deallocate 归还 host_processor_info 分配的缓冲区
    unsafe {
        vm_deallocate(
            mach_task_self(),
            info as usize,
            info_count as usize * size_of::<i32>(),
        );
    }
    (Some((busy_sum, total_sum)), cores)
}

// ---------------------------------------------------------------- 内存

/// 已用 = active + wired + compressed；free 不计入已用。
fn memory() -> Option<(u64, u64)> {
    // SAFETY: 按系统文档传入正确 flavor 与缓冲区大小
    unsafe {
        let mut stats = VmStatistics64::default();
        let mut count = (size_of::<VmStatistics64>() / size_of::<i32>()) as u32;
        let rc = host_statistics64(
            mach_host_self(),
            HOST_VM_INFO64,
            &mut stats as *mut VmStatistics64 as *mut i32,
            &mut count,
        );
        if rc != 0 {
            return None;
        }
        let page = sysconf(HW_PAGESIZE);
        if page <= 0 {
            return None;
        }
        let page = page as u64;
        let used = (stats.active_count as u64
            + stats.wire_count as u64
            + stats.compressor_page_count as u64)
            * page;
        let total = total_physical_memory();
        if total == 0 {
            return None;
        }
        Some((used.min(total), total))
    }
}

// ---------------------------------------------------------------- 磁盘

#[repr(C)]
struct StatFs {
    f_bsize: u32,
    f_iosize: i32,
    f_blocks: u64,
    f_bfree: u64,
    f_bavail: u64,
    f_files: u64,
    f_ffree: u64,
    f_fsid: [i32; 2],
    f_owner: u32,
    f_type: i32,
    f_flags: u32,
    f_fssubtype: u32,
    f_fstypename: [u8; 16],
    f_mntonname: [u8; 1024],
    f_mntfromname: [u8; 1024],
    f_reserved: [u32; 8],
}

const MNT_LOCAL: u32 = 0x0000_1000;
const MNT_DONTBROWSE: u32 = 0x0010_0000;

extern "C" {
    fn getmntinfo(mntbufp: *mut *mut StatFs, flags: i32) -> i32;
}

fn disks() -> Reading<Vec<DiskUsage>> {
    let mut buf: *mut StatFs = std::ptr::null_mut();
    // SAFETY: getmntinfo 返回的数组由系统持有，进程生命周期内有效
    let count = unsafe { getmntinfo(&mut buf, MNT_LOCAL as i32) };
    if count <= 0 || buf.is_null() {
        return Reading::unavailable("无法枚举挂载卷");
    }
    let entries = unsafe { std::slice::from_raw_parts(buf, count as usize) };
    let mut out = Vec::new();
    for e in entries {
        // 只保留本地、可浏览的卷；系统隐藏卷（/System/Volumes/...）不显示
        if e.f_flags & MNT_LOCAL == 0 || e.f_flags & MNT_DONTBROWSE != 0 {
            continue;
        }
        let mount = cstr_field(&e.f_mntonname);
        if mount.is_empty() {
            continue;
        }
        let total = e.f_blocks.saturating_mul(e.f_bsize as u64);
        if total == 0 {
            continue;
        }
        let free = e.f_bavail.saturating_mul(e.f_bsize as u64);
        out.push(DiskUsage {
            mount: mount.clone(),
            label: if mount == "/" {
                "Macintosh HD".into()
            } else {
                mount
            },
            total_bytes: total,
            free_bytes: free,
        });
    }
    if out.is_empty() {
        Reading::unavailable("未找到本地卷")
    } else {
        Reading::ok(out)
    }
}

fn cstr_field(buf: &[u8]) -> String {
    let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

// ---------------------------------------------------------------- 电池

fn battery() -> Reading<BatteryStatus> {
    // 走 `pmset -g batt`，与 lock_screen 的 pmset 用法一致，避免为 IOKit 拉一堆绑定。
    // 桌面 Mac 没有电池时输出 "AC Power"，此时报「未检测到电池」。
    let text = match run("pmset", &["-g", "batt"]) {
        Ok(t) => t,
        Err(e) => return Reading::unavailable(format!("读取电池失败：{e}")),
    };
    if !text.contains("InternalBattery") {
        return Reading::not_applicable("未检测到电池");
    }
    match parse_pmset_batt(&text) {
        Some(status) => Reading::ok(status),
        None => Reading::unavailable("系统未报告电池电量"),
    }
}

/// 解析 `pmset -g batt` 的电池行，形如
/// `-InternalBattery-0 (id=20381795)\t100%; charged; 0:00 remaining present: true`。
/// 百分比 token 带尾分号（`100%;`）；状态取第二个分号段整段匹配，
/// 避免 `discharging` 包含 `charging` 子串的误判。
fn parse_pmset_batt(text: &str) -> Option<BatteryStatus> {
    let percent = text
        .split_whitespace()
        .find_map(|w| w.trim_end_matches(';').strip_suffix('%').and_then(|p| p.parse::<u8>().ok()))?;
    let state = match text.split(';').nth(1).map(str::trim).unwrap_or("") {
        "charging" | "finishing charge" => BatteryState::Charging,
        "charged" => BatteryState::Full,
        "discharging" => BatteryState::Discharging,
        _ => BatteryState::AcUnknown,
    };
    // "2:05 remaining" / "(no estimate)"
    let minutes_left = text
        .split_whitespace()
        .find_map(|w| {
            let (h, m) = w.split_once(':')?;
            let h: u32 = h.parse().ok()?;
            let m: u32 = m.parse().ok()?;
            Some(h * 60 + m)
        })
        .filter(|_| state == BatteryState::Discharging);
    Some(BatteryStatus {
        percent,
        state,
        minutes_left,
    })
}

// ---------------------------------------------------------------- 网络

fn network() -> Reading<NetStatus> {
    // `networksetup -listallhardwareports` 给接口名与类型，再用 `ifconfig` 取地址。
    let ports = match run("networksetup", &["-listallhardwareports"]) {
        Ok(t) => t,
        Err(e) => return Reading::unavailable(format!("枚举网卡失败：{e}")),
    };
    let mut interfaces = Vec::new();
    let mut kind: Option<&'static str> = None;
    for line in ports.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Hardware Port: ") {
            kind = Some(if rest.contains("Wi-Fi") || rest.contains("AirPort") {
                "wifi"
            } else if rest.contains("Ethernet") {
                "ethernet"
            } else {
                "other"
            });
        } else if let Some(rest) = line.strip_prefix("Device: ") {
            if let Some(k) = kind {
                let device = rest.trim();
                if !device.is_empty() {
                    push_interface(&mut interfaces, k, device);
                }
            }
            kind = None;
        }
    }

    let has_default_route = run("route", &["-n", "get", "default"])
        .map(|t| t.contains("gateway:"))
        .unwrap_or(false);

    if interfaces.is_empty() {
        Reading::unavailable("未找到已启用的物理网卡")
    } else {
        Reading::ok(NetStatus {
            interfaces,
            has_default_route,
        })
    }
}

fn push_interface(out: &mut Vec<NetInterface>, kind: &str, device: &str) {
    let output = run("ifconfig", &[device]).unwrap_or_default();
    let mut addresses = Vec::new();
    let mut up = false;
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.contains("status: active") {
            up = true;
        }
        if let Some(rest) = trimmed.strip_prefix("inet ") {
            if let Some(addr) = rest.split_whitespace().next() {
                addresses.push(addr.to_string());
            }
        }
        // 链路本地 fe80:: 不展示
        if let Some(rest) = trimmed.strip_prefix("inet6 ") {
            if let Some(addr) = rest.split_whitespace().next() {
                if !addr.starts_with("fe80") {
                    addresses.push(addr.to_string());
                }
            }
        }
    }
    let mut ssid = None;
    if kind == "wifi" {
        if let Ok(t) = run("networksetup", &["-getairportnetwork", device]) {
            ssid = parse_airport_network(&t);
        }
    }
    out.push(NetInterface {
        name: device.to_string(),
        kind: kind.to_string(),
        addresses,
        up,
        ssid,
    });
}

/// `networksetup -getairportnetwork <dev>` → `Current Wi-Fi Network: X`；
/// 未关联或读不到时输出别的行，按 None 处理。
fn parse_airport_network(text: &str) -> Option<String> {
    let name = text.trim().strip_prefix("Current Wi-Fi Network: ")?;
    (!name.is_empty()).then(|| name.to_string())
}

// ---------------------------------------------------------------- 进程

fn processes() -> Reading<Vec<ProcSample>> {
    // ps 一次拿全量：pid、累计 CPU 时间、常驻内存（KB）、命令名
    let out = match run("ps", &["-axo", "pid=,time=,rss=,comm="]) {
        Ok(t) => t,
        Err(e) => return Reading::unavailable(format!("枚举进程失败：{e}")),
    };
    let mut list = Vec::new();
    for line in out.lines() {
        let mut parts = line.split_whitespace();
        let (Some(pid), Some(time), Some(rss)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let Ok(pid) = pid.parse::<u32>() else {
            continue;
        };
        // ps 的 time 形如 1:23.45 或 12:34:56
        let seconds = parse_ps_time(time);
        let rss_kb = rss.parse::<u64>().unwrap_or(0);
        let comm = parts.collect::<Vec<_>>().join(" ");
        let name = comm
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("?")
            .to_string();
        list.push(ProcSample {
            pid,
            name,
            cpu_time_ns: seconds.saturating_mul(1_000_000_000),
            memory_bytes: rss_kb.saturating_mul(1024),
        });
    }
    if list.is_empty() {
        Reading::unavailable("未读到任何进程信息")
    } else {
        Reading::ok(list)
    }
}

/// `1:23.45` → 83；`12:34:56` → 45296。
fn parse_ps_time(s: &str) -> u64 {
    let mut secs = 0u64;
    for part in s.split(':') {
        let v: f64 = part.parse().unwrap_or(0.0);
        secs = secs * 60 + v as u64;
    }
    secs
}

// ---------------------------------------------------------------- GPU

fn gpus() -> Reading<Vec<GpuAdapter>> {
    // system_profiler 的 JSON 输出带型号；显存只有独显机型才有
    let out = match run("system_profiler", &["-json", "SPDisplaysDataType"]) {
        Ok(t) => t,
        Err(e) => return Reading::unavailable(format!("读取显示适配器失败：{e}")),
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&out) else {
        return Reading::unavailable("显示适配器输出无法解析");
    };
    let mut list = Vec::new();
    if let Some(items) = json.get("SPDisplaysDataType").and_then(|v| v.as_array()) {
        for item in items {
            let name = item
                .get("sppci_model")
                .or_else(|| item.get("_name"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if name.is_empty() {
                continue;
            }
            let vram = item
                .get("spdisplays_vram")
                .and_then(|v| v.as_str())
                .and_then(parse_vram);
            list.push(GpuAdapter {
                name,
                vram_bytes: vram,
            });
        }
    }
    if list.is_empty() {
        Reading::not_applicable("未检测到显示适配器")
    } else {
        Reading::ok(list)
    }
}

/// `"8 GB"` / `"1536 MB"` → 字节
fn parse_vram(s: &str) -> Option<u64> {
    let mut parts = s.split_whitespace();
    let value: f64 = parts.next()?.replace(',', "").parse().ok()?;
    let unit = parts.next().unwrap_or("MB").to_uppercase();
    let factor = match unit.as_str() {
        "GB" => 1024u64.pow(3),
        "MB" => 1024u64.pow(2),
        "KB" => 1024,
        _ => 1,
    };
    Some((value * factor as f64) as u64)
}

/// GPU 利用率：Apple Silicon 无公开接口；Intel 核显可读 IOAccelerator 的
/// `PerformanceStatistics`，但需要 IOAccelerator 绑定。这里统一按「不可用」上报，
/// 不猜数字。
fn gpu_utilization() -> Option<f64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ps_time_parsing() {
        assert_eq!(parse_ps_time("0:01.50"), 1);
        assert_eq!(parse_ps_time("1:23.00"), 83);
        assert_eq!(parse_ps_time("1:02:03"), 3723);
    }

    #[test]
    fn vram_parsing() {
        assert_eq!(parse_vram("8 GB"), Some(8 * 1024 * 1024 * 1024));
        assert_eq!(parse_vram("1536 MB"), Some(1536 * 1024 * 1024));
        assert_eq!(parse_vram("n/a"), None);
    }

    #[test]
    fn pmset_battery_parsing() {
        // 真机抓取的 pmset -g batt 原文（MacBook, macOS 14）
        let charged = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=20381795)\t100%; charged; 0:00 remaining present: true";
        let b = parse_pmset_batt(charged).unwrap();
        assert_eq!(b.percent, 100);
        assert_eq!(b.state, BatteryState::Full);
        assert_eq!(b.minutes_left, None);

        // "discharging" 包含 "charging" 子串，不能误判成充电
        let discharging = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=20381795)\t80%; discharging; 2:05 remaining present: true";
        let b = parse_pmset_batt(discharging).unwrap();
        assert_eq!(b.percent, 80);
        assert_eq!(b.state, BatteryState::Discharging);
        assert_eq!(b.minutes_left, Some(125));

        let charging = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=20381795)\t42%; charging; 1:20 remaining present: true";
        let b = parse_pmset_batt(charging).unwrap();
        assert_eq!(b.percent, 42);
        assert_eq!(b.state, BatteryState::Charging);

        assert!(parse_pmset_batt("Now drawing from 'AC Power'").is_none());
    }

    #[test]
    fn airport_network_parsing() {
        assert_eq!(
            parse_airport_network("Current Wi-Fi Network: SLM_WIFI_5G\n").as_deref(),
            Some("SLM_WIFI_5G")
        );
        assert_eq!(
            parse_airport_network("You are not associated with an AirPort network.\n"),
            None
        );
        assert_eq!(parse_airport_network("Current Wi-Fi Network: \n"), None);
    }
}