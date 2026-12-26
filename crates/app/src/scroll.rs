//! 长截图自动滚动的目标窗口定位与滚轮注入。
//!
//! 坐标口径与 `detect.rs` 一致：对外使用虚拟桌面**物理像素全局坐标**。
//! - Windows：`SendInput` 注入 `WM_MOUSEWHEEL`，注入前把光标移到选区中心；
//! - macOS：`CGEventPost` 发送像素滚轮事件（需辅助功能权限，由调用方先检查）；
//! - 两端都跳过本进程窗口（覆盖层/钉图/便签本身），失败由调用方计数并降级为手动。

/// 自动滚动目标窗口（句柄封装 + 选区中心，注入前把光标放到这里）。
pub struct ScrollTarget {
    #[cfg(windows)]
    hwnd: windows_sys::Win32::Foundation::HWND,
    #[cfg(target_os = "macos")]
    window_id: u32,
    cx: i32,
    cy: i32,
}

/// 定位物理坐标 `(x, y)` 处最前面的外部可见窗口；找不到返回 `None`。
pub fn target_at(x: i32, y: i32) -> Option<ScrollTarget> {
    #[cfg(windows)]
    {
        platform_target_at(x, y)
    }
    #[cfg(target_os = "macos")]
    {
        platform_target_at(x, y)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (x, y);
        None
    }
}

impl ScrollTarget {
    /// 目标窗口是否还在（被关闭/切走后返回 false）。
    pub fn alive(&self) -> bool {
        #[cfg(windows)]
        {
            !self.hwnd.is_null() && unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(self.hwnd) } != 0
        }
        #[cfg(target_os = "macos")]
        {
            crate::tile::ax::window_stack_with_ids()
                .iter()
                .any(|(id, _, _)| *id == self.window_id)
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            false
        }
    }

    /// 向目标窗口发送向下滚轮 `step_px`（物理像素估算）。
    ///
    /// 滚轮没有"像素"精度：Windows 按约 60px/格换算成轮齿数，macOS 直接发像素事件；
    /// 实际滚动多少由 `screenshot::scroll_delta` 从前后帧测得，不依赖这里的换算精度。
    pub fn scroll_down(&self, step_px: u32) -> Result<(), String> {
        if !self.alive() {
            return Err("目标窗口已关闭".into());
        }
        let step = step_px.max(1);
        #[cfg(windows)]
        {
            platform_scroll_down(self.hwnd, self.cx, self.cy, step)
        }
        #[cfg(target_os = "macos")]
        {
            let _ = self.window_id;
            platform_scroll_down(self.cx, self.cy, step)
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = step;
            Err("当前平台不支持自动滚动".into())
        }
    }
}

// ---------- Windows ----------

#[cfg(windows)]
fn platform_target_at(x: i32, y: i32) -> Option<ScrollTarget> {
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetWindow, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
        WindowFromPoint, GW_HWNDNEXT,
    };

    unsafe fn class_name(hwnd: HWND) -> String {
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if n <= 0 {
            String::new()
        } else {
            String::from_utf16_lossy(&buf[..n as usize])
        }
    }

    let self_pid = std::process::id();
    let mut hwnd = unsafe { WindowFromPoint(POINT { x, y }) };
    for _ in 0..512 {
        if hwnd.is_null() {
            break;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        let visible = unsafe { IsWindowVisible(hwnd) } != 0;
        let class = unsafe { class_name(hwnd) };
        if visible
            && pid != 0
            && pid != self_pid
            && !matches!(class.as_str(), "Progman" | "WorkerW")
        {
            let mut rect: RECT = unsafe { std::mem::zeroed() };
            if unsafe { GetWindowRect(hwnd, &mut rect) } != 0
                && x >= rect.left
                && x < rect.right
                && y >= rect.top
                && y < rect.bottom
            {
                return Some(ScrollTarget { hwnd, cx: x, cy: y });
            }
        }
        hwnd = unsafe { GetWindow(hwnd, GW_HWNDNEXT) };
    }
    None
}

#[cfg(windows)]
fn platform_scroll_down(
    hwnd: windows_sys::Win32::Foundation::HWND,
    cx: i32,
    cy: i32,
    step_px: u32,
) -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEINPUT, MOUSEEVENTF_WHEEL,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetCursorPos, IsWindow};

    // 覆盖层是鼠标穿透的，先把光标放到选区中心，滚轮事件才会落到目标窗口上。
    let _ = unsafe { SetCursorPos(cx, cy) };
    // 一格滚轮约 3 行 ≈ 60px（100% 缩放），按物理像素步长换算成若干格。
    let notches = ((step_px + 59) / 60).clamp(1, 12) as i32;
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: (-notches * 120) as u32,
                dwFlags: MOUSEEVENTF_WHEEL,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let sent = unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) };
    if sent == 1 && unsafe { IsWindow(hwnd) } != 0 {
        Ok(())
    } else {
        Err("发送滚轮事件失败".into())
    }
}

// ---------- macOS ----------

#[cfg(target_os = "macos")]
#[repr(C)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[cfg(target_os = "macos")]
extern "C" {
    fn CGWarpMouseCursorPosition(point: CGPoint) -> i32;
}

#[cfg(target_os = "macos")]
fn platform_target_at(x: i32, y: i32) -> Option<ScrollTarget> {
    let scale = crate::tile::ax::display_scale();
    let pt_x = x as f64 / scale;
    let pt_y = y as f64 / scale;
    let self_pid = std::process::id() as i32;
    for (id, pid, r) in crate::tile::ax::window_stack_with_ids() {
        if pid == 0 || pid == self_pid || r.width <= 0 || r.height <= 0 {
            continue;
        }
        let contains = pt_x >= r.x as f64
            && pt_x < (r.x + r.width) as f64
            && pt_y >= r.y as f64
            && pt_y < (r.y + r.height) as f64;
        if contains {
            return Some(ScrollTarget {
                window_id: id,
                cx: x,
                cy: y,
            });
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn platform_scroll_down(cx: i32, cy: i32, step_px: u32) -> Result<(), String> {
    use objc2_core_graphics::{
        CGEvent, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGScrollEventUnit,
    };

    // 覆盖层鼠标穿透；把光标放到选区中心（物理 → 点），像素滚动事件才会落到目标窗口。
    let scale = crate::tile::ax::display_scale();
    let pt = CGPoint {
        x: cx as f64 / scale,
        y: cy as f64 / scale,
    };
    let _ = unsafe { CGWarpMouseCursorPosition(pt) };
    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState);
    let Some(ev) = CGEvent::new_scroll_wheel_event2(
        source.as_deref(),
        CGScrollEventUnit::Pixel,
        1,
        -(step_px as i32),
        0,
        0,
    ) else {
        return Err("创建滚轮事件失败".into());
    };
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&ev));
    Ok(())
}
