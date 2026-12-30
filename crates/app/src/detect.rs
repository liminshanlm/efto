//! 截图选区：鼠标下的窗口/界面元素自动识别（Windows + macOS）。
//!
//! 坐标口径：本模块对外（[`detect_at`]）以及平台 API 都使用虚拟桌面**物理像素全局坐标**
//! （Windows 屏幕坐标 / macOS Quartz 点 × 主屏 scale）。截图命令层负责把图内坐标换算成
//! 全局坐标（加上 `Shot` 原点）并在返回时再减回去。
//!
//! 分层：
//! - 窗口识别：两端都必定可用，走 Win32 `GetTopWindow` / `CGWindowListCopyWindowInfo`；
//! - 控件识别（`smart`）：Windows 走 UIA `ElementFromPoint`，macOS 走 AX
//!   `AXUIElementCopyElementAtPosition`；单次查询硬超时 [`ELEMENT_TIMEOUT_MS`]，失败/超时
//!   后由 [`DetectSession`] 把本会话降级为 `window`，不反复卡住拖选。

use std::time::Duration;

use efto_core::config::ShotDetectMode;
use serde::Serialize;

/// 控件查询硬超时（毫秒）。超时后本次截图会话降级为 `window`。
pub const ELEMENT_TIMEOUT_MS: u64 = 120;

/// 物理像素矩形（全局坐标）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn from_bounds(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            x: left,
            y: top,
            w: (right - left).max(0),
            h: (bottom - top).max(0),
        }
    }

    pub fn right(&self) -> i32 {
        self.x.saturating_add(self.w)
    }

    pub fn bottom(&self) -> i32 {
        self.y.saturating_add(self.h)
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

/// 识别到的目标类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DetectKind {
    Window,
    Element,
    None,
}

/// 返回给前端的识别矩形（物理像素全局坐标）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DetectRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub kind: DetectKind,
}

impl DetectRect {
    fn none() -> Self {
        Self {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            kind: DetectKind::None,
        }
    }

    fn from_rect(rect: Rect, kind: DetectKind) -> Self {
        Self {
            x: rect.x,
            y: rect.y,
            w: rect.w.max(0) as u32,
            h: rect.h.max(0) as u32,
            kind,
        }
    }
}

/// 识别降级原因；首次降级时返回给前端显示一次提示。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DegradeReason {
    /// 单次控件查询超过硬超时。
    Timeout,
    /// macOS 未授予辅助功能权限。
    Permission,
    /// COM / AX / 识别线程初始化失败等永久失败。
    Failed,
}

/// 识别入口结果：矩形 + 本次触发的新降级（只有首次那一回有）。
#[derive(Debug, Clone, Serialize)]
pub struct DetectOutcome {
    #[serde(flatten)]
    pub rect: DetectRect,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub degrade: Option<DegradeReason>,
}

impl DetectOutcome {
    pub fn none() -> Self {
        Self {
            rect: DetectRect::none(),
            degrade: None,
        }
    }
}

/// 一次截图会话内的降级状态机：`smart` 失败一次后本会话退回 `window`，
/// 重新开始截图（或调用 [`DetectSession::reset`]）才会恢复。
#[derive(Debug, Default, Clone)]
pub struct DetectSession {
    degraded: bool,
}

impl DetectSession {
    pub fn reset(&mut self) {
        self.degraded = false;
    }

    /// 当前有效模式：已降级的 `smart` 退回 `window`；`off` / `window` 原样。
    pub fn effective_mode(&self, requested: ShotDetectMode) -> ShotDetectMode {
        match requested {
            ShotDetectMode::Smart if self.degraded => ShotDetectMode::Window,
            other => other,
        }
    }

    /// 标记降级。只有首次降级返回 `Some(reason)`（用于 `#hint` 提示一次），之后返回 `None`。
    pub fn degrade(&mut self, reason: DegradeReason) -> Option<DegradeReason> {
        if self.degraded {
            None
        } else {
            self.degraded = true;
            Some(reason)
        }
    }
}

/// 把候选矩形夹进虚拟桌面；完全在外或退化（零面积）返回 `None`。
pub fn clamp_rect_to(desktop: Rect, rect: Rect) -> Option<Rect> {
    let x0 = rect.x.max(desktop.x);
    let y0 = rect.y.max(desktop.y);
    let x1 = rect.right().min(desktop.right());
    let y1 = rect.bottom().min(desktop.bottom());
    if x1 <= x0 || y1 <= y0 {
        None
    } else {
        Some(Rect {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        })
    }
}

/// 从 Z 序候选里选第一个不属于本进程、面积有效的窗口。
/// 候选列表由平台后端按"包含光标点且可见"筛好后传入。
pub fn pick_foreign(candidates: &[(usize, Rect)], self_pid: usize) -> Option<Rect> {
    candidates
        .iter()
        .find(|(pid, r)| *pid != self_pid && *pid != 0 && r.w > 0 && r.h > 0)
        .map(|(_, r)| *r)
}

/// 校验 `smart` 拿到的控件是否可用：排除本进程/过小（<4×4）/整屏/与窗口等大的结果，
/// 再夹进虚拟桌面；不可用返回 `None`（调用方退回窗口矩形）。
pub fn element_usable(
    elem: Option<(usize, Rect)>,
    self_pid: usize,
    window: Rect,
    desktop: Rect,
) -> Option<Rect> {
    let (pid, rect) = elem?;
    if pid == self_pid || pid == 0 {
        return None;
    }
    if rect.w < 4 || rect.h < 4 {
        return None;
    }
    if rect.w >= desktop.w && rect.h >= desktop.h {
        return None;
    }
    if rect == window {
        return None;
    }
    clamp_rect_to(desktop, rect)
}

/// 控件探测结果（工作线程 → 调用线程）。
#[derive(Debug)]
pub enum ElementProbeResult {
    /// `Some((owner_pid, rect))` 命中控件；`None` 表示没有命中。
    Element(Option<(usize, Rect)>),
    /// macOS 未授予辅助功能权限。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    PermissionDenied,
    /// 初始化/查询失败（原因用于日志）。
    Failed(String),
    /// 超过 [`ELEMENT_TIMEOUT_MS`] 未返回。
    TimedOut,
}

/// 识别一次鼠标下的目标。
///
/// `x/y` 与返回值都是虚拟桌面物理像素全局坐标。`requested` 为设置里的模式；
/// 若本会话已降级，`smart` 会按 `window` 处理。
pub fn detect_at(
    x: i32,
    y: i32,
    requested: ShotDetectMode,
    session: &mut DetectSession,
) -> DetectOutcome {
    let effective = session.effective_mode(requested);
    if effective == ShotDetectMode::Off {
        return DetectOutcome::none();
    }
    let desktop = match crate::screenshot::virtual_desktop_rect() {
        Ok((dx, dy, dw, dh)) if dw > 0 && dh > 0 => Rect {
            x: dx,
            y: dy,
            w: dw,
            h: dh,
        },
        _ => return DetectOutcome::none(),
    };
    if !desktop.contains(x, y) {
        return DetectOutcome::none();
    }
    let self_pid = std::process::id() as usize;
    let Some(window_raw) = platform_window(x, y, self_pid) else {
        return DetectOutcome::none();
    };
    let Some(window) = clamp_rect_to(desktop, window_raw) else {
        return DetectOutcome::none();
    };

    let mut rect = window;
    let mut kind = DetectKind::Window;
    let mut degrade = None;

    if effective == ShotDetectMode::Smart {
        match probe_element(x, y) {
            ElementProbeResult::Element(elem) => {
                if let Some(el) = element_usable(elem, self_pid, window, desktop) {
                    rect = el;
                    kind = DetectKind::Element;
                }
            }
            ElementProbeResult::TimedOut => {
                if let Some(reason) = session.degrade(DegradeReason::Timeout) {
                    tracing::warn!(
                        "截图控件识别超时（>{}ms），本次截图会话降级为窗口识别",
                        ELEMENT_TIMEOUT_MS
                    );
                    degrade = Some(reason);
                }
            }
            ElementProbeResult::PermissionDenied => {
                if let Some(reason) = session.degrade(DegradeReason::Permission) {
                    tracing::warn!("截图控件识别缺少辅助功能权限，本次截图会话降级为窗口识别");
                    degrade = Some(reason);
                }
            }
            ElementProbeResult::Failed(err) => {
                if let Some(reason) = session.degrade(DegradeReason::Failed) {
                    tracing::warn!(
                        "截图控件识别不可用（{err}），本次截图会话降级为窗口识别"
                    );
                    degrade = Some(reason);
                }
            }
        }
    }

    DetectOutcome {
        rect: DetectRect::from_rect(rect, kind),
        degrade,
    }
}

/// 查询一次控件（可能慢，内部有 120ms 硬超时与专用工作线程）。
fn probe_element(x: i32, y: i32) -> ElementProbeResult {
    #[cfg(target_os = "macos")]
    {
        // 未授权直接降级，不触发系统授权弹窗、不卡在 AX 调用上。
        if !crate::permissions::accessibility_trusted() {
            return ElementProbeResult::PermissionDenied;
        }
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        worker::probe(x, y)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (x, y);
        ElementProbeResult::Failed("当前平台不支持控件识别".into())
    }
}

// ---------- 工作线程：持久线程 + 单次硬超时 ----------

#[cfg(any(windows, target_os = "macos"))]
mod worker {
    use super::*;
    use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
    use std::sync::{Mutex, OnceLock};
    use std::thread;

    struct Worker {
        req_tx: Sender<(i32, i32)>,
        res_rx: Receiver<ElementProbeResult>,
    }

    static WORKER: OnceLock<Mutex<Option<Worker>>> = OnceLock::new();

    fn slot() -> &'static Mutex<Option<Worker>> {
        WORKER.get_or_init(|| Mutex::new(None))
    }

    fn spawn_worker() -> Option<Worker> {
        let (req_tx, req_rx) = channel::<(i32, i32)>();
        let (res_tx, res_rx) = channel::<ElementProbeResult>();
        thread::Builder::new()
            .name("shot-detect".into())
            .spawn(move || {
                let mut state = match platform_probe_init() {
                    Ok(state) => state,
                    Err(err) => {
                        for _ in req_rx {
                            if res_tx.send(ElementProbeResult::Failed(err.clone())).is_err() {
                                break;
                            }
                        }
                        return;
                    }
                };
                for (x, y) in req_rx {
                    let result = platform_probe_element(&mut state, x, y);
                    if res_tx.send(result).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Worker { req_tx, res_rx })
    }

    pub fn probe(x: i32, y: i32) -> ElementProbeResult {
        let mut guard = slot().lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = spawn_worker();
        }
        let Some(worker) = guard.as_ref() else {
            return ElementProbeResult::Failed("无法启动控件识别线程".into());
        };
        if worker.req_tx.send((x, y)).is_err() {
            // 工作线程已退出（例如上次失败后被丢弃），换新线程重试一次。
            *guard = spawn_worker();
            let Some(worker) = guard.as_ref() else {
                return ElementProbeResult::Failed("无法启动控件识别线程".into());
            };
            if worker.req_tx.send((x, y)).is_err() {
                *guard = None;
                return ElementProbeResult::Failed("控件识别线程不可用".into());
            }
        }
        let result = match guard
            .as_ref()
            .expect("worker 刚刚已确保存在")
            .res_rx
            .recv_timeout(Duration::from_millis(ELEMENT_TIMEOUT_MS))
        {
            Ok(result) => result,
            Err(RecvTimeoutError::Timeout) => ElementProbeResult::TimedOut,
            Err(RecvTimeoutError::Disconnected) => {
                ElementProbeResult::Failed("控件识别线程已退出".into())
            }
        };
        if matches!(&result, ElementProbeResult::TimedOut | ElementProbeResult::Failed(_)) {
            // 丢弃卡住/失效的 worker，避免后续请求排在一次卡死的调用后面。
            *guard = None;
        }
        result
    }
}

// ---------- Windows 后端（Win32 窗口 + UIA 控件） ----------

#[cfg(windows)]
fn click_through_layer(style: u32) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{WS_EX_LAYERED, WS_EX_TRANSPARENT};
    let mask = WS_EX_LAYERED | WS_EX_TRANSPARENT;
    style & mask == mask
}

#[cfg(all(test, windows))]
#[test]
fn skip_click_through_overlays_but_keep_interactive_popups() {
    assert!(click_through_layer(0x082800a8));
    assert!(click_through_layer(0x080800a0));
    assert!(!click_through_layer(0x00080008)); // layered + topmost
    assert!(!click_through_layer(0x20));
}

#[cfg(windows)]
fn platform_window(x: i32, y: i32, self_pid: usize) -> Option<Rect> {
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetWindow, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
        GetTopWindow, GetWindowLongW, IsIconic, GWL_EXSTYLE, GW_HWNDNEXT,
    };

    unsafe fn window_class(hwnd: HWND) -> String {
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if n <= 0 {
            String::new()
        } else {
            String::from_utf16_lossy(&buf[..n as usize])
        }
    }

    /// 窗口矩形优先 DWM 扩展边框（去掉 Win10+ 不可见阴影边框），失败退回 GetWindowRect。
    unsafe fn window_rect(hwnd: HWND) -> Option<Rect> {
        let mut rect: RECT = unsafe { std::mem::zeroed() };
        let hr = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                &mut rect as *mut RECT as *mut core::ffi::c_void,
                std::mem::size_of::<RECT>() as u32,
            )
        };
        if hr < 0 || rect.right <= rect.left || rect.bottom <= rect.top {
            rect = unsafe { std::mem::zeroed() };
            if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
                return None;
            }
        }
        if rect.right <= rect.left || rect.bottom <= rect.top {
            return None;
        }
        Some(Rect::from_bounds(rect.left, rect.top, rect.right, rect.bottom))
    }

    /// 桌面本身（Progman/WorkerW 或没有其它窗口）返回光标所在显示器的工作区。
    unsafe fn monitor_work_area(x: i32, y: i32) -> Option<Rect> {
        use windows_sys::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        };
        let monitor = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
        if monitor.is_null() {
            return None;
        }
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
            return None;
        }
        let rc = info.rcWork;
        let rect = Rect::from_bounds(rc.left, rc.top, rc.right, rc.bottom);
        if rect.w > 0 && rect.h > 0 {
            Some(rect)
        } else {
            None
        }
    }

    // 从桌面顶层开始，避免 WebView 子窗口把 GW_HWNDNEXT 限制在兄弟控件内。
    let mut hwnd = unsafe { GetTopWindow(std::ptr::null_mut()) };
    if hwnd.is_null() {
        return unsafe { monitor_work_area(x, y) };
    }
    let mut candidates: Vec<(usize, Rect)> = Vec::new();
    // 覆盖层/钉图/便签都在本进程且盖在目标之上：沿 Z 序往下找第一个异进程可见窗口。
    for _ in 0..512 {
        if hwnd.is_null() {
            break;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        let visible = pid != 0
            && pid as usize != self_pid
            && unsafe {
                IsWindowVisible(hwnd) != 0
                    && IsIconic(hwnd) == 0
                    && !click_through_layer(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32)
            };
        if visible && !matches!(unsafe { window_class(hwnd) }.as_str(), "Progman" | "WorkerW") {
            if let Some(rect) = unsafe { window_rect(hwnd) } {
                if rect.contains(x, y) {
                    let mut cloaked = 0u32;
                    let hr = unsafe {
                        DwmGetWindowAttribute(
                            hwnd,
                            windows_sys::Win32::Graphics::Dwm::DWMWA_CLOAKED as u32,
                            (&mut cloaked as *mut u32).cast(),
                            std::mem::size_of::<u32>() as u32,
                        )
                    };
                    if hr < 0 || cloaked == 0 {
                        candidates.push((pid as usize, rect));
                    }
                    if pick_foreign(&candidates, self_pid).is_some() {
                        break;
                    }
                }
            }
        }
        hwnd = unsafe { GetWindow(hwnd, GW_HWNDNEXT) };
    }
    if let Some(rect) = pick_foreign(&candidates, self_pid) {
        return Some(rect);
    }
    unsafe { monitor_work_area(x, y) }
}

#[cfg(windows)]
pub struct PlatformProbe {
    automation: windows::Win32::UI::Accessibility::IUIAutomation,
    should_uninit: bool,
}

#[cfg(windows)]
impl Drop for PlatformProbe {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: 与 probe_init 里成功的 CoInitializeEx 成对。
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

#[cfg(windows)]
fn platform_probe_init() -> Result<PlatformProbe, String> {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};

    // SAFETY: COM 初始化仅作用于本工作线程；成对释放由 PlatformProbe::drop 负责。
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let should_uninit = hr.is_ok();
        let automation: IUIAutomation =
            match CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) {
                Ok(a) => a,
                Err(e) => {
                    if should_uninit {
                        windows::Win32::System::Com::CoUninitialize();
                    }
                    return Err(format!("初始化 UIA 失败: {e}"));
                }
            };
        Ok(PlatformProbe {
            automation,
            should_uninit,
        })
    }
}

#[cfg(windows)]
fn platform_probe_element(state: &mut PlatformProbe, x: i32, y: i32) -> ElementProbeResult {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Accessibility::IUIAutomationElement;

    let probe = || -> windows::core::Result<Option<(usize, Rect)>> {
        let pt = POINT { x, y };
        // SAFETY: state.automation 是本线程初始化的有效 UIA 实例。
        let el: IUIAutomationElement = unsafe { state.automation.ElementFromPoint(pt)? };
        // SAFETY: el 是有效 UIA 元素。
        let pid = unsafe { el.CurrentProcessId()? };
        // SAFETY: el 是有效 UIA 元素。
        let rc = unsafe { el.CurrentBoundingRectangle()? };
        let rect = Rect::from_bounds(rc.left, rc.top, rc.right, rc.bottom);
        if rect.w <= 0 || rect.h <= 0 {
            return Ok(None);
        }
        Ok(Some((pid.max(0) as usize, rect)))
    };
    match probe() {
        Ok(elem) => ElementProbeResult::Element(elem),
        Err(e) => ElementProbeResult::Failed(format!("UIA 查询失败: {e}")),
    }
}

// ---------- macOS 后端（CGWindow 窗口 + AX 控件） ----------

#[cfg(target_os = "macos")]
pub struct PlatformProbe;

#[cfg(target_os = "macos")]
fn platform_probe_init() -> Result<PlatformProbe, String> {
    if !crate::permissions::accessibility_trusted() {
        return Err("缺少辅助功能权限".into());
    }
    Ok(PlatformProbe)
}

#[cfg(target_os = "macos")]
fn scale_tile_rect(r: crate::tile::Rect, scale: f64) -> Rect {
    let x = (r.x as f64 * scale).round() as i32;
    let y = (r.y as f64 * scale).round() as i32;
    let w = (r.width as f64 * scale).round().max(1.0) as i32;
    let h = (r.height as f64 * scale).round().max(1.0) as i32;
    Rect { x, y, w, h }
}

#[cfg(target_os = "macos")]
fn platform_window(x: i32, y: i32, self_pid: usize) -> Option<Rect> {
    let scale = crate::tile::ax::display_scale();
    let pt_x = x as f64 / scale;
    let pt_y = y as f64 / scale;
    let mut candidates: Vec<(usize, Rect)> = Vec::new();
    for (pid, r) in crate::tile::ax::window_stack() {
        let contains = pt_x >= r.x as f64
            && pt_x < (r.x + r.width) as f64
            && pt_y >= r.y as f64
            && pt_y < (r.y + r.height) as f64;
        if contains {
            candidates.push((pid.max(0) as usize, scale_tile_rect(r, scale)));
        }
    }
    if let Some(rect) = pick_foreign(&candidates, self_pid) {
        return Some(rect);
    }
    // 没有覆盖光标的窗口（桌面本身）：返回该点所在显示器的工作区。
    for (id, r) in crate::tile::ax::displays() {
        let contains = pt_x >= r.x as f64
            && pt_x < (r.x + r.width) as f64
            && pt_y >= r.y as f64
            && pt_y < (r.y + r.height) as f64;
        if contains {
            let area = crate::tile::ax::work_area(id).unwrap_or(r);
            return Some(scale_tile_rect(area, scale));
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn platform_probe_element(_state: &mut PlatformProbe, x: i32, y: i32) -> ElementProbeResult {
    let scale = crate::tile::ax::display_scale();
    let pt_x = x as f64 / scale;
    let pt_y = y as f64 / scale;
    match crate::tile::ax::element_bounds_at(pt_x, pt_y) {
        Some((pid, r)) => ElementProbeResult::Element(Some((
            pid.max(0) as usize,
            scale_tile_rect(r, scale),
        ))),
        None => ElementProbeResult::Element(None),
    }
}

// ---------- 其余平台：无截图能力，不实现识别 ----------

#[cfg(not(any(windows, target_os = "macos")))]
fn platform_window(_x: i32, _y: i32, _self_pid: usize) -> Option<Rect> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP: Rect = Rect {
        x: -1920,
        y: 0,
        w: 3840,
        h: 1080,
    };

    #[test]
    fn clamp_rect_to_desktop_intersects_and_drops_degenerate() {
        // 部分越界 → 裁到桌面内
        let r = clamp_rect_to(
            DESKTOP,
            Rect {
                x: -2000,
                y: 100,
                w: 200,
                h: 50,
            },
        )
        .unwrap();
        assert_eq!(
            r,
            Rect {
                x: -1920,
                y: 100,
                w: 120,
                h: 50
            }
        );
        // 跨屏窗口整体保留
        let wide = Rect {
            x: -100,
            y: 10,
            w: 300,
            h: 300,
        };
        assert_eq!(clamp_rect_to(DESKTOP, wide), Some(wide));
        // 完全在外
        assert_eq!(
            clamp_rect_to(
                DESKTOP,
                Rect {
                    x: 3000,
                    y: 0,
                    w: 100,
                    h: 100
                }
            ),
            None
        );
        // 零面积 / 负尺寸
        assert_eq!(
            clamp_rect_to(
                DESKTOP,
                Rect {
                    x: 0,
                    y: 0,
                    w: 0,
                    h: 100
                }
            ),
            None
        );
        assert_eq!(
            clamp_rect_to(
                DESKTOP,
                Rect {
                    x: 0,
                    y: 0,
                    w: -5,
                    h: 10
                }
            ),
            None
        );
        // 桌面本身
        assert_eq!(clamp_rect_to(DESKTOP, DESKTOP), Some(DESKTOP));
    }

    #[test]
    fn pick_foreign_skips_self_and_invalid_candidates() {
        let self_pid = 4242;
        let candidates = vec![
            (
                self_pid,
                Rect {
                    x: 0,
                    y: 0,
                    w: 100,
                    h: 100,
                },
            ),
            (
                self_pid,
                Rect {
                    x: 0,
                    y: 0,
                    w: 50,
                    h: 50,
                },
            ),
            (
                777,
                Rect {
                    x: 0,
                    y: 0,
                    w: 0,
                    h: 50,
                },
            ),
            (
                0,
                Rect {
                    x: 0,
                    y: 0,
                    w: 80,
                    h: 80,
                },
            ),
            (
                777,
                Rect {
                    x: 10,
                    y: 20,
                    w: 300,
                    h: 200,
                },
            ),
            (
                888,
                Rect {
                    x: 0,
                    y: 0,
                    w: 1000,
                    h: 1000,
                },
            ),
        ];
        assert_eq!(
            pick_foreign(&candidates, self_pid),
            Some(Rect {
                x: 10,
                y: 20,
                w: 300,
                h: 200
            })
        );
        // 全部是自身窗口 → 没有可识别目标
        let only_self = vec![(self_pid, DESKTOP)];
        assert_eq!(pick_foreign(&only_self, self_pid), None);
        assert_eq!(pick_foreign(&[], self_pid), None);
    }

    #[test]
    fn element_usable_filters_self_tiny_screen_and_window_sized() {
        let desktop = Rect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        };
        let window = Rect {
            x: 100,
            y: 100,
            w: 800,
            h: 600,
        };
        let self_pid = 10;
        let outer_pid = 20;

        // 正常控件
        let el = Rect {
            x: 200,
            y: 150,
            w: 120,
            h: 32,
        };
        assert_eq!(
            element_usable(Some((outer_pid, el)), self_pid, window, desktop),
            Some(el)
        );
        // 本进程 / PID 0
        assert_eq!(
            element_usable(Some((self_pid, el)), self_pid, window, desktop),
            None
        );
        assert_eq!(
            element_usable(Some((0, el)), self_pid, window, desktop),
            None
        );
        // 过小 (<4×4)
        let tiny = Rect {
            x: 200,
            y: 150,
            w: 3,
            h: 32,
        };
        assert_eq!(
            element_usable(Some((outer_pid, tiny)), self_pid, window, desktop),
            None
        );
        // 整屏
        assert_eq!(
            element_usable(Some((outer_pid, desktop)), self_pid, window, desktop),
            None
        );
        // 与窗口等大
        assert_eq!(
            element_usable(Some((outer_pid, window)), self_pid, window, desktop),
            None
        );
        // 部分越界 → 夹进桌面
        let partial = Rect {
            x: -50,
            y: 10,
            w: 200,
            h: 200,
        };
        assert_eq!(
            element_usable(Some((outer_pid, partial)), self_pid, window, desktop),
            Some(Rect {
                x: 0,
                y: 10,
                w: 150,
                h: 200
            })
        );
        assert_eq!(element_usable(None, self_pid, window, desktop), None);
    }

    #[test]
    fn detect_session_degrades_smart_to_window_once() {
        let mut session = DetectSession::default();
        assert_eq!(session.effective_mode(ShotDetectMode::Smart), ShotDetectMode::Smart);
        assert_eq!(
            session.effective_mode(ShotDetectMode::Off),
            ShotDetectMode::Off
        );
        assert_eq!(
            session.effective_mode(ShotDetectMode::Window),
            ShotDetectMode::Window
        );

        // 首次降级返回原因（用于提示一次）
        assert_eq!(
            session.degrade(DegradeReason::Timeout),
            Some(DegradeReason::Timeout)
        );
        // 之后 smart 退回 window，且不再重复提示
        assert_eq!(
            session.effective_mode(ShotDetectMode::Smart),
            ShotDetectMode::Window
        );
        assert_eq!(session.degrade(DegradeReason::Failed), None);
        // off 不受降级影响
        assert_eq!(
            session.effective_mode(ShotDetectMode::Off),
            ShotDetectMode::Off
        );

        // 重新开始截图后恢复 smart
        session.reset();
        assert_eq!(session.effective_mode(ShotDetectMode::Smart), ShotDetectMode::Smart);
        assert_eq!(
            session.degrade(DegradeReason::Permission),
            Some(DegradeReason::Permission)
        );
    }
}
