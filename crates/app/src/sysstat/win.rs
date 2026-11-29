//! Windows 采集实现：CPU / 内存 / 磁盘 / 电池 / 网络 / 进程 / GPU。
//!
//! 全部走系统自带的 Win32 / IP Helper / DXGI / PDH，不引入 WMI 与厂商 SDK：
//! WMI 需要 COM 初始化且每次查询开销明显，装不下 1s 的刷新节拍。
//!
//! 每个函数只回答两件事：读到了什么，或者为什么读不到。读不到就返回 `None` /
//! `Unavailable`，由上层 [`super::compose`] 决定如何展示——任何一层都不许用 0 顶替。

use std::ffi::c_void;
use std::mem::{size_of, zeroed};

use efto_core::sysstat::{BatteryState, BatteryStatus, DiskUsage, GpuAdapter, NetInterface, NetStatus, Reading};

use super::{Instant, ProcSample};

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetAdaptersAddresses, GetIpForwardTable2, GAA_FLAG_SKIP_ANYCAST,
    GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH, MIB_IPFORWARD_TABLE2,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6};
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::ProcessStatus::{
    K32EnumProcesses, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, GetSystemTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// 固定盘判定：`DRIVE_FIXED`。
const DRIVE_FIXED: u32 = 3;
/// 一个批次最多枚举的进程数。
const MAX_PIDS: usize = 4096;

pub fn sample() -> Instant {
    let (cpu, _) = cpu_times();
    let core_percents = cpu_core_percents();
    Instant {
        // 核数以 PDH 实际给出的核心数优先，它与逻辑核一致
        cores_total: if core_percents.is_empty() {
            core_count()
        } else {
            core_percents.len()
        },
        cpu,
        cpu_cores: Vec::new(),
        cpu_core_percents: Some(core_percents),
        memory: memory(),
        disks: Some(disks()),
        battery: Some(battery()),
        network: Some(network()),
        processes: Some(processes()),
        gpus: Some(gpus()),
        gpu_utilization: gpu_utilization(),
    }
}

fn core_count() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(0)
}

// ---------------------------------------------------------------- CPU

/// 系统总 CPU 时间。
///
/// `GetSystemTimes` 给的是「idle / kernel / user」三个累计值，其中 kernel 已包含 idle，
/// 所以 busy = kernel + user - idle，total = kernel + user。
fn cpu_times() -> (Option<(u64, u64)>, Vec<(u64, u64)>) {
    let mut idle: FILETIME = unsafe { zeroed() };
    let mut kernel: FILETIME = unsafe { zeroed() };
    let mut user: FILETIME = unsafe { zeroed() };
    let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
    if ok == 0 {
        return (None, Vec::new());
    }
    let idle = ft(&idle);
    let kernel = ft(&kernel);
    let user = ft(&user);
    let busy = kernel.saturating_add(user).saturating_sub(idle);
    let total = kernel.saturating_add(user);
    (Some((busy, total)), Vec::new())
}

fn ft(t: &FILETIME) -> u64 {
    ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
}

// ---------------------------------------------------------------- 内存

fn memory() -> Option<(u64, u64)> {
    let mut status: MEMORYSTATUSEX = unsafe { zeroed() };
    status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok == 0 {
        return None;
    }
    let total = status.ullTotalPhys;
    let free = status.ullAvailPhys;
    Some((total.saturating_sub(free), total))
}

// ---------------------------------------------------------------- 磁盘

fn disks() -> Reading<Vec<DiskUsage>> {
    let mask = unsafe { GetLogicalDrives() };
    if mask == 0 {
        return Reading::unavailable("无法枚举盘符");
    }
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        let drive_type = unsafe { GetDriveTypeW(wide.as_ptr()) };
        if drive_type != DRIVE_FIXED {
            continue;
        }
        let mut free_available: u64 = 0;
        let mut total: u64 = 0;
        let mut total_free: u64 = 0;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free_available,
                &mut total,
                &mut total_free,
            )
        };
        if ok == 0 || total == 0 {
            // 单卷读不到不影响其他卷
            continue;
        }
        let mut label_buf = [0u16; 128];
        let label = unsafe {
            let ok = GetVolumeInformationW(
                wide.as_ptr(),
                label_buf.as_mut_ptr(),
                label_buf.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            );
            if ok == 0 {
                String::new()
            } else {
                let end = label_buf.iter().position(|c| *c == 0).unwrap_or(0);
                String::from_utf16_lossy(&label_buf[..end])
            }
        };
        out.push(DiskUsage {
            mount: format!("{letter}:"),
            label,
            total_bytes: total,
            free_bytes: total_free,
        });
    }
    if out.is_empty() {
        Reading::unavailable("未找到固定磁盘卷")
    } else {
        Reading::ok(out)
    }
}

// ---------------------------------------------------------------- 电池

fn battery() -> Reading<BatteryStatus> {
    let mut status: SYSTEM_POWER_STATUS = unsafe { zeroed() };
    let ok = unsafe { GetSystemPowerStatus(&mut status) };
    if ok == 0 {
        return Reading::unavailable("读取电源状态失败");
    }
    // BATTERY_FLAG_NO_BATTERY = 128：台式机。必须先判这个，否则会被下面的
    // 「电量未知」拦下，把「没有电池」说成「读不到电量」——两件事不一样。
    if status.BatteryFlag & 128 != 0 {
        return Reading::not_applicable("未检测到电池");
    }
    // 255 = 未知
    if status.BatteryLifePercent == 255 {
        return Reading::unavailable("系统未报告电池电量");
    }
    let state = if status.BatteryFlag & 8 != 0 {
        // BATTERY_FLAG_CHARGING
        BatteryState::Charging
    } else if status.ACLineStatus == 1 {
        if status.BatteryLifePercent >= 100 {
            BatteryState::Full
        } else {
            BatteryState::AcUnknown
        }
    } else {
        BatteryState::Discharging
    };
    // BatteryLifeTime = u32::MAX 表示系统没估出来
    let minutes_left = if status.BatteryLifeTime == u32::MAX {
        None
    } else {
        Some(status.BatteryLifeTime / 60)
    };
    Reading::ok(BatteryStatus {
        percent: status.BatteryLifePercent,
        state,
        minutes_left,
    })
}

// ---------------------------------------------------------------- 网络

fn network() -> Reading<NetStatus> {
    let mut interfaces = Vec::new();
    let mut buf: Vec<u8> = vec![0u8; 16 * 1024];
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    loop {
        let mut size = buf.len() as u32;
        let rc = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC as u32,
                flags,
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
                &mut size,
            )
        };
        // ERROR_BUFFER_OVERFLOW = 111
        if rc == 111 {
            buf = vec![0u8; size as usize];
            continue;
        }
        if rc != 0 {
            return Reading::unavailable(format!("枚举网卡失败（错误码 {rc}）"));
        }
        let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !cur.is_null() {
            let a = unsafe { &*cur };
            // 只要已启用的硬件网卡：IfType 6 = 以太网，71 = Wi-Fi
            let kind = match a.IfType {
                6 => "ethernet",
                71 => "wifi",
                _ => {
                    cur = a.Next;
                    continue;
                }
            };
            let name = pwstr_to_string(a.FriendlyName);
            if name.is_empty() {
                cur = a.Next;
                continue;
            }
            // 纯虚拟网卡（WSL / Hyper-V / 各类 VPN 隧道）不是物理网卡，不参与展示。
            // 判据是 `IfType` 加上适配器描述里出现虚拟化关键字——只按名字会漏掉中文别名。
            if is_virtual_adapter(&name, &pwstr_to_string(a.Description)) {
                cur = a.Next;
                continue;
            }
            let mut addresses = Vec::new();
            let mut addr = a.FirstUnicastAddress;
            while !addr.is_null() {
                let sock = unsafe { (*addr).Address.lpSockaddr };
                if !sock.is_null() {
                    let family = unsafe { (*sock).sa_family };
                    if family == AF_INET as u16 {
                        let v4 = unsafe { &*(sock as *const SOCKADDR_IN) };
                        // S_addr 是网络字节序，转成点分十进制
                        let o = unsafe { v4.sin_addr.S_un.S_addr }.to_ne_bytes();
                        addresses.push(format!("{}.{}.{}.{}", o[0], o[1], o[2], o[3]));
                    } else if family == AF_INET6 as u16 {
                        let v6 = unsafe { &*(sock as *const SOCKADDR_IN6) };
                        let bytes = unsafe { v6.sin6_addr.u.Byte };
                        // 只收全局/唯一本地地址，跳过链路本地 fe80::
                        if !(bytes[0] == 0xfe && (bytes[1] & 0xc0) == 0x80) {
                            addresses.push(format_ipv6(&bytes));
                        }
                    }
                }
                addr = unsafe { (*addr).Next };
            }
            // OperStatus 1 = IfOperStatusUp
            interfaces.push(NetInterface {
                name,
                kind: kind.into(),
                addresses,
                up: a.OperStatus == 1,
                ssid: None,
            });
            cur = a.Next;
        }
        break;
    }

    // 默认路由：v2 表里有一条 destination prefix 长度 0 的即存在
    let has_default_route = default_route_exists();
    if interfaces.is_empty() {
        Reading::unavailable("未找到已启用的物理网卡")
    } else {
        Reading::ok(NetStatus {
            interfaces,
            has_default_route,
        })
    }
}

/// 是不是虚拟/隧道网卡。按适配器描述判断，因为中文系统的「以太网 4」看不出类型，
/// 而描述里一定带驱动名（Hyper-V / WSL / TAP / VPN 等）。
fn is_virtual_adapter(friendly: &str, description: &str) -> bool {
    const HINTS: [&str; 9] = [
        "Hyper-V",
        "WSL",
        "Virtual",
        "VMware",
        "VirtualBox",
        "TAP-",
        "Tunnel",
        "Loopback",
        "Pseudo",
    ];
    let hay = format!("{friendly} {description}").to_lowercase();
    HINTS.iter().any(|h| hay.contains(&h.to_lowercase()))
}

fn format_ipv6(bytes: &[u8; 16]) -> String {
    let mut groups = [0u16; 8];
    for (i, g) in groups.iter_mut().enumerate() {
        *g = u16::from_be_bytes([bytes[i * 2], bytes[i * 2 + 1]]);
    }
    // 找最长连续 0 段折叠成 ::
    let (mut best_start, mut best_len) = (usize::MAX, 0usize);
    let (mut start, mut len) = (0usize, 0usize);
    for (i, g) in groups.iter().enumerate() {
        if *g == 0 {
            if len == 0 {
                start = i;
            }
            len += 1;
            if len > best_len {
                best_start = start;
                best_len = len;
            }
        } else {
            len = 0;
        }
    }
    if best_len < 2 {
        return groups
            .iter()
            .map(|g| format!("{g:x}"))
            .collect::<Vec<_>>()
            .join(":");
    }
    let head = groups[..best_start]
        .iter()
        .map(|g| format!("{g:x}"))
        .collect::<Vec<_>>()
        .join(":");
    let tail = groups[best_start + best_len..]
        .iter()
        .map(|g| format!("{g:x}"))
        .collect::<Vec<_>>()
        .join(":");
    format!("{head}::{tail}")
}

fn default_route_exists() -> bool {
    let mut table: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
    let rc = unsafe { GetIpForwardTable2(AF_UNSPEC, &mut table) };
    if rc != 0 || table.is_null() {
        return false;
    }
    let rows = unsafe {
        std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize)
    };
    let mut found = false;
    for row in rows {
        // 默认路由的前缀长度为 0（::/0 或 0.0.0.0/0）
        if row.DestinationPrefix.PrefixLength == 0 {
            found = true;
            break;
        }
    }
    unsafe { FreeMibTable(table as *const c_void) };
    found
}

/// 以 NUL 结尾的宽字符串指针 → `String`（指针为空时给空串）。
fn pwstr_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    // SAFETY: 调用方保证 ptr 指向以 NUL 结尾的宽字符串
    while unsafe { *ptr.add(len) } != 0 {
        len += 1;
    }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len) })
}

// ---------------------------------------------------------------- 进程

fn processes() -> Reading<Vec<ProcSample>> {
    let mut pids = vec![0u32; MAX_PIDS];
    let mut needed: u32 = 0;
    let ok = unsafe {
        K32EnumProcesses(
            pids.as_mut_ptr(),
            (pids.len() * size_of::<u32>()) as u32,
            &mut needed,
        )
    };
    if ok == 0 {
        return Reading::unavailable("枚举进程失败（可能被安全策略阻止）");
    }
    let count = (needed as usize / size_of::<u32>()).min(pids.len());
    let mut out = Vec::with_capacity(count);
    for &pid in &pids[..count] {
        if pid == 0 {
            continue;
        }
        let Some(p) = read_process(pid) else {
            // 受保护进程（System / 其他用户）读不到，跳过而不是塞 0
            continue;
        };
        out.push(p);
    }
    if out.is_empty() {
        Reading::unavailable("未读到任何进程信息（权限不足）")
    } else {
        Reading::ok(out)
    }
}

fn read_process(pid: u32) -> Option<ProcSample> {
    let handle: HANDLE = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let result = (|| {
        let mut creation: FILETIME = unsafe { zeroed() };
        let mut exit: FILETIME = unsafe { zeroed() };
        let mut kernel: FILETIME = unsafe { zeroed() };
        let mut user: FILETIME = unsafe { zeroed() };
        let ok = unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) };
        if ok == 0 {
            return None;
        }
        let cpu_100ns = ft(&kernel).saturating_add(ft(&user));
        let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { zeroed() };
        counters.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let ok = unsafe { K32GetProcessMemoryInfo(handle, &mut counters, counters.cb) };
        let memory_bytes = if ok == 0 {
            0
        } else {
            counters.WorkingSetSize as u64
        };
        Some(ProcSample {
            pid,
            name: process_name(pid, handle),
            // 100ns → ns
            cpu_time_ns: cpu_100ns.saturating_mul(100),
            memory_bytes,
        })
    })();
    unsafe { CloseHandle(handle) };
    result
}

/// 进程名：用 `QueryFullProcessImageNameW` 取完整路径再取末段。
///
/// 之前用 `K32GetModuleBaseNameW`，它要求目标进程有 `PROCESS_VM_READ`；而本工具只申请
/// `PROCESS_QUERY_LIMITED_INFORMATION`（受保护进程只肯给这个），于是几乎每个进程都拿不到
/// 名字、退成 `pid N`。`QueryFullProcessImageNameW` 在这个权限级别下可用。
fn process_name(pid: u32, handle: HANDLE) -> String {
    use windows_sys::Win32::System::Threading::QueryFullProcessImageNameW;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) };
    if ok == 0 || len == 0 {
        return format!("pid {pid}");
    }
    let path = String::from_utf16_lossy(&buf[..len as usize]);
    path.rsplit(['\\', '/'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(&path)
        .to_string()
}

// ---------------------------------------------------------------- GPU

/// 适配器型号与显存：DXGI 枚举（不需要驱动厂商支持）。
fn gpus() -> Reading<Vec<GpuAdapter>> {
    // DXGI/D3D 采集需要在 app 里发 COM 调用；这里只读注册表里的显示适配器信息，
    // 显存取 `HardwareInformation.qwMemorySize`（驱动写入的 DWORD/QWORD）。
    match read_display_adapters() {
        Some(list) if !list.is_empty() => Reading::ok(list),
        Some(_) => Reading::not_applicable("未检测到显示适配器"),
        None => Reading::unavailable("读取显示适配器信息失败"),
    }
}

/// 显示适配器型号与显存。
///
/// 走注册表显示类键（`{4d36e968-…}\000N`）而不是 DXGI：DXGI 要 COM 初始化与设备创建，
/// 在每个托盘窗口都跑一遍代价偏高，而型号与显存本来就在注册表里。
///
/// **过滤规则**（这三条都是实测踩出来的，缺一条就会出现幽灵显卡）：
/// 1. 必须有 `DriverDesc`；
/// 2. `ConfigFlags` 带 `CONFIGFLAG_REMOVED`(0x0001) 的是驱动残留，设备已不在；
/// 3. 虚拟显示器驱动（Remote Display / Todesk / RayLink 之类）不是物理显卡。
fn read_display_adapters() -> Option<Vec<GpuAdapter>> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE,
        KEY_READ, REG_DWORD, REG_QWORD, REG_SZ,
    };

    /// `ConfiguredFlags & CONFIGFLAG_REMOVED`：设备已被移除（驱动残留）。
    const CONFIGFLAG_REMOVED: u32 = 0x0000_0001;

    /// 读一个字符串值（REG_SZ）。
    ///
    /// # Safety
    /// `key` 必须是已打开的有效句柄。
    unsafe fn read_string(key: HKEY, name: &str) -> Option<String> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut ty: u32 = 0;
        let mut size: u32 = 0;
        let rc = RegQueryValueExW(
            key,
            wide.as_ptr(),
            std::ptr::null_mut(),
            &mut ty,
            std::ptr::null_mut(),
            &mut size,
        );
        if rc != ERROR_SUCCESS || ty != REG_SZ || size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let rc = RegQueryValueExW(
            key,
            wide.as_ptr(),
            std::ptr::null_mut(),
            &mut ty,
            buf.as_mut_ptr(),
            &mut size,
        );
        if rc != ERROR_SUCCESS {
            return None;
        }
        let wide: Vec<u16> = buf
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let end = wide.iter().position(|c| *c == 0).unwrap_or(wide.len());
        Some(String::from_utf16_lossy(&wide[..end]))
    }

    /// 读一个 DWORD 值。
    ///
    /// # Safety
    /// `key` 必须是已打开的有效句柄。
    unsafe fn read_dword(key: HKEY, name: &str) -> Option<u32> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut ty: u32 = 0;
        let mut value: u32 = 0;
        let mut size = size_of::<u32>() as u32;
        let rc = RegQueryValueExW(
            key,
            wide.as_ptr(),
            std::ptr::null_mut(),
            &mut ty,
            &mut value as *mut u32 as *mut u8,
            &mut size,
        );
        if rc != ERROR_SUCCESS || ty != REG_DWORD {
            return None;
        }
        Some(value)
    }

    /// 读显存大小：优先 QWORD，回退 DWORD。
    ///
    /// # Safety
    /// `key` 必须是已打开的有效句柄。
    unsafe fn read_vram(key: HKEY) -> Option<u64> {
        let name = "HardwareInformation.qwMemorySize";
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut ty: u32 = 0;
        let mut value: u64 = 0;
        let mut size = size_of::<u64>() as u32;
        let rc = RegQueryValueExW(
            key,
            wide.as_ptr(),
            std::ptr::null_mut(),
            &mut ty,
            &mut value as *mut u64 as *mut u8,
            &mut size,
        );
        if rc == ERROR_SUCCESS && ty == REG_QWORD && value > 0 {
            return Some(value);
        }
        // 32 位驱动写的是 DWORD（单位仍是字节）
        let mut value32: u32 = 0;
        let mut size = size_of::<u32>() as u32;
        let rc = RegQueryValueExW(
            key,
            wide.as_ptr(),
            std::ptr::null_mut(),
            &mut ty,
            &mut value32 as *mut u32 as *mut u8,
            &mut size,
        );
        if rc == ERROR_SUCCESS && value32 > 0 {
            return Some(value32 as u64);
        }
        None
    }

    let class_path: Vec<u16> = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut root: HKEY = std::ptr::null_mut();
    let rc = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, class_path.as_ptr(), 0, KEY_READ, &mut root) };
    if rc != ERROR_SUCCESS || root.is_null() {
        return None;
    }

    let mut out: Vec<GpuAdapter> = Vec::new();
    // 注册表只记录了「装过哪些驱动」，`Enum\PCI` 里连已拔掉的设备实例都保留，
    // 因此无法据此判断适配器是否在用（实测换显卡后的旧驱动配置仍在）。
    // 这里改为按描述去重（见下方循环），同名适配器只保留一条。
    let mut index = 0u32;
    loop {
        let mut name_buf = [0u16; 256];
        let mut name_len = name_buf.len() as u32;
        let rc = unsafe {
            RegEnumKeyExW(
                root,
                index,
                name_buf.as_mut_ptr(),
                &mut name_len,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        // ERROR_NO_MORE_ITEMS = 259
        if rc == 259 {
            break;
        }
        if rc != ERROR_SUCCESS {
            break;
        }
        index += 1;
        let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        // 只处理 0000、0001… 这类实例键
        if sub_name.is_empty() || !sub_name.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let sub_path: Vec<u16> = sub_name
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut sub: HKEY = std::ptr::null_mut();
        let rc = unsafe { RegOpenKeyExW(root, sub_path.as_ptr(), 0, KEY_READ, &mut sub) };
        if rc != ERROR_SUCCESS || sub.is_null() {
            continue;
        }
        let desc = unsafe { read_string(sub, "DriverDesc") }.unwrap_or_default();
        let vram = unsafe { read_vram(sub) };
        let flags = unsafe { read_dword(sub, "ConfigFlags") }.unwrap_or(0);
        unsafe { RegCloseKey(sub) };
        if desc.is_empty() {
            continue;
        }
        // 驱动残留：设备已经不在系统里，只剩注册表配置
        if flags & CONFIGFLAG_REMOVED != 0 {
            continue;
        }
        // 软件渲染与虚拟显示器不算物理显卡
        const VIRTUAL_HINTS: [&str; 5] = [
            "Basic Render",
            "Basic Display",
            "Remote Display",
            "Virtual Display",
            "Indirect Display",
        ];
        if VIRTUAL_HINTS.iter().any(|h| desc.contains(h)) {
            continue;
        }
        // 同名适配器只留一条：换过显卡后注册表会留下多份配置，逐个展示只会让人困惑。
        // 显存取第一条有值的，避免先遇到一条没有显存的记录就把整卡显示成「未知」。
        if let Some(existing) = out.iter_mut().find(|g: &&mut GpuAdapter| g.name == desc) {
            if existing.vram_bytes.is_none() {
                existing.vram_bytes = vram;
            }
            continue;
        }
        out.push(GpuAdapter {
            name: desc,
            vram_bytes: vram,
        });
    }
    unsafe { RegCloseKey(root) };
    Some(out)
}

/// GPU 利用率：所有 GPU 引擎实例合计。
///
/// 单个引擎实例的百分比是 0–100，多个引擎（3D / Copy / VideoDecode…）相加会超过 100，
/// 因此求和后截断——这与任务管理器「GPU 总利用率」口径一致。
fn gpu_utilization() -> Option<f64> {
    let items = pdh::values(pdh::Slot::Gpu, "\\GPU Engine(*)\\Utilization Percentage")?;
    let total: f64 = items.iter().map(|(_, v)| *v).sum();
    Some((total.min(100.0) * 10.0).round() / 10.0)
}

/// 每核 CPU 利用率百分比：`\Processor Information(*)\% Processor Time` 按实例给每核。
///
/// 实例名形如 `0,0`（处理器组 0、核 0）、`1,0`，另有 `_Total` 需要剔除。
/// PDH 这个计数器本身就输出 0–100 的百分比，不需要再差分；但首轮采集（`primed`
/// 之前）PDH 还没有基线，`pdh::values` 会返回 `None`，此函数随之返回空数组，
/// 由上层报「采样中」——不能用总数除核数伪造每核曲线。
fn cpu_core_percents() -> Vec<f64> {
    let Some(items) = pdh::values(
        pdh::Slot::CpuCores,
        "\\Processor Information(*)\\% Processor Time",
    ) else {
        return Vec::new();
    };
    ordered_core_percents(&items)
}

/// 把 PDH 的 `(实例名, 百分比)` 整理成按核编号排序的百分比数组。
///
/// 单列成纯函数是为了能测：实例名是字符串，`0,10` / `0,11` 会排在 `0,1` 之后、
/// `0,2` 之前；直接按字符串顺序画图就是错位的柱状图（实测踩过）。
/// `_Total` 与 `0,_Total` 两种汇总项都不是核，必须剔除。
fn ordered_core_percents(items: &[(String, f64)]) -> Vec<f64> {
    let mut cores: Vec<(u32, u32, f64)> = items
        .iter()
        .filter_map(|(name, v)| {
            let (g, i) = name.split_once(',')?;
            if i.contains("Total") || g.contains("Total") {
                return None;
            }
            Some((g.trim().parse().ok()?, i.trim().parse().ok()?, *v))
        })
        .collect();
    cores.sort_by_key(|(g, i, _)| (*g, *i));
    cores
        .into_iter()
        .map(|(_, _, pct)| (pct.clamp(0.0, 100.0) * 10.0).round() / 10.0)
        .collect()
}

/// PDH 封装：一个查询句柄 + 一个英文计数器，按实例取格式化后的数值。
///
/// 计数器路径一律用英文名（PDH 的对象/计数器标识是英文，只有实例名随系统本地化），
/// 所以走 `PdhAddEnglishCounterW`，不受界面语言影响。
mod pdh {
    use std::ffi::c_void;
    use std::sync::Mutex;

    use once_cell::sync::Lazy;

    type Query = *mut c_void;
    type Counter = *mut c_void;

    #[link(name = "pdh")]
    extern "system" {
        fn PdhOpenQueryW(data_source: *const u16, user_data: usize, query: *mut Query) -> u32;
        fn PdhAddEnglishCounterW(
            query: Query,
            path: *const u16,
            user_data: usize,
            counter: *mut Counter,
        ) -> u32;
        fn PdhCollectQueryData(query: Query) -> u32;
        fn PdhGetFormattedCounterArrayW(
            counter: Counter,
            format: u32,
            buffer_size: *mut u32,
            item_count: *mut u32,
            buffer: *mut c_void,
        ) -> u32;
    }

    const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
    const PDH_MORE_DATA: u32 = 0x8000_07D2;
    /// 计数器值有效。
    const PDH_CSTATUS_VALID_DATA: u32 = 0x0000_0000;

    #[repr(C)]
    struct ItemDouble {
        name: *mut u16,
        value: CounterValueDouble,
    }

    #[repr(C)]
    struct CounterValueDouble {
        status: u32,
        value: f64,
    }

    struct State {
        query: Query,
        counter: Counter,
        primed: bool,
    }

    // SAFETY: 句柄只在 `Mutex` 锁内使用，不跨线程解引用。
    unsafe impl Send for State {}

    /// 两路计数器各持一个查询：GPU 与每核 CPU 的采样互不影响。
    #[derive(Clone, Copy)]
    pub enum Slot {
        Gpu,
        CpuCores,
    }

    static GPU: Lazy<Mutex<Option<State>>> = Lazy::new(|| Mutex::new(None));
    static CPU: Lazy<Mutex<Option<State>>> = Lazy::new(|| Mutex::new(None));

    /// 取该路计数器本轮的实例值。失败或还没有基线时返回 `None`。
    pub fn values(slot: Slot, path: &str) -> Option<Vec<(String, f64)>> {
        let cell = match slot {
            Slot::Gpu => &GPU,
            Slot::CpuCores => &CPU,
        };
        let mut guard = cell.lock().ok()?;
        if guard.is_none() {
            *guard = open(path);
        }
        let state = guard.as_mut()?;

        let rc = unsafe { PdhCollectQueryData(state.query) };
        if rc != 0 {
            return None;
        }
        if !state.primed {
            // 计数器需要两次采集才有值
            state.primed = true;
            return None;
        }

        let mut size: u32 = 0;
        let mut count: u32 = 0;
        let rc = unsafe {
            PdhGetFormattedCounterArrayW(
                state.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                std::ptr::null_mut(),
            )
        };
        if rc != PDH_MORE_DATA && rc != 0 {
            return None;
        }
        // 实例为空是正常的（例如没有 GPU 引擎），不是错误
        if size == 0 || count == 0 {
            return Some(Vec::new());
        }
        let mut buf = vec![0u8; size as usize];
        let rc = unsafe {
            PdhGetFormattedCounterArrayW(
                state.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                buf.as_mut_ptr() as *mut c_void,
            )
        };
        if rc != 0 {
            return None;
        }
        let items = unsafe {
            std::slice::from_raw_parts(buf.as_ptr() as *const ItemDouble, count as usize)
        };
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            // 无效/未就绪的实例直接跳过，不用 0 冒充
            if item.value.status != PDH_CSTATUS_VALID_DATA {
                continue;
            }
            let name = if item.name.is_null() {
                String::new()
            } else {
                let mut len = 0usize;
                // SAFETY: PDH 保证实例名以 NUL 结尾
                while unsafe { *item.name.add(len) } != 0 {
                    len += 1;
                }
                String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(item.name, len) })
            };
            out.push((name, item.value.value));
        }
        Some(out)
    }

    fn open(path: &str) -> Option<State> {
        let mut query: Query = std::ptr::null_mut();
        let rc = unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) };
        if rc != 0 || query.is_null() {
            return None;
        }
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let mut counter: Counter = std::ptr::null_mut();
        let rc = unsafe { PdhAddEnglishCounterW(query, wide.as_ptr(), 0, &mut counter) };
        if rc != 0 || counter.is_null() {
            // 挂不上计数器（驱动不支持该计数器）就当作不可用
            return None;
        }
        Some(State {
            query,
            counter,
            primed: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PDH 实例名是字符串序：`0,10` 会排在 `0,1` 之后。必须按数字重排，
    /// 否则 12 核机器上画出来的每核柱状图是错位的（实测现象：看起来每核都一样）。
    #[test]
    fn core_percents_are_sorted_numerically() {
        let items: Vec<(String, f64)> = vec![
            ("0,0".into(), 10.0),
            ("0,1".into(), 20.0),
            ("0,10".into(), 30.0),
            ("0,11".into(), 40.0),
            ("0,2".into(), 50.0),
            ("0,_Total".into(), 99.0),
            ("_Total".into(), 98.0),
        ];
        assert_eq!(
            ordered_core_percents(&items),
            vec![10.0, 20.0, 50.0, 30.0, 40.0],
            "应按 0,1,2,10,11 的数字序排列，且剔除两种 _Total"
        );
    }

    #[test]
    fn core_percents_clamps_and_rounds() {
        let items: Vec<(String, f64)> = vec![
            ("0,0".into(), 120.0),
            ("0,1".into(), -5.0),
            ("0,2".into(), 33.33333),
        ];
        assert_eq!(ordered_core_percents(&items), vec![100.0, 0.0, 33.3]);
    }

    #[test]
    fn core_percents_skips_malformed_names() {
        let items: Vec<(String, f64)> = vec![
            ("garbage".into(), 50.0),
            ("0,-".into(), 50.0),
            ("0,1".into(), 25.0),
        ];
        assert_eq!(ordered_core_percents(&items), vec![25.0]);
    }
}