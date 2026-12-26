//! 主窗口多显示器定位：把 tauri 的显示器信息转成 `core::placement` 的纯几何，
//! 在 `show_main` 前计算目标位置。
//!
//! 只动主窗口：截图覆盖层、钉图、便签与独立插件窗口都仍走各自的定位逻辑。
//! 焦点恢复只在「主动取消且焦点仍属启动器」时进行（判定见 `core::placement::should_restore_focus`）。

use tauri::WebviewWindow;

use efto_core::config::Settings;
use efto_core::placement::{
    compute_placement, should_restore_focus, FocusAction, Monitor, MonitorPlacement, Placement,
};

/// 把 `WebviewWindow::available_monitors()` 的结果转成 core 的几何，标出主显示器。
///
/// tauri 的 `Monitor` 没有 "is_primary" 字段，用 `primary_monitor()` 的位置匹配；
/// 匹配不上时把第一块标为主显示器（保证 `pick_monitor` 永远有主屏兜底）。
pub fn collect_monitors(w: &WebviewWindow) -> Vec<Monitor> {
    let primary = w.primary_monitor().ok().flatten();
    let primary_pos = primary.as_ref().map(|m| {
        (
            m.position().x,
            m.position().y,
            m.size().width,
            m.size().height,
        )
    });
    let list = w.available_monitors().unwrap_or_default();
    let mut out: Vec<Monitor> = Vec::new();
    for (i, m) in list.iter().enumerate() {
        let pos = m.position();
        let size = m.size();
        let wa = m.work_area();
        let wpos = wa.position;
        let wsize = wa.size;
        let is_primary = match primary_pos {
            Some((px, py, pw, ph)) => {
                pos.x == px
                    && pos.y == py
                    && size.width as u32 == pw
                    && size.height as u32 == ph
            }
            None => i == 0,
        };
        out.push(Monitor {
            index: i,
            x: pos.x,
            y: pos.y,
            width: size.width as i32,
            height: size.height as i32,
            work_x: wpos.x,
            work_y: wpos.y,
            work_width: wsize.width as i32,
            work_height: wsize.height as i32,
            scale: m.scale_factor(),
            primary: is_primary,
        });
    }
    if !out.iter().any(|m| m.primary) {
        if let Some(first) = out.first_mut() {
            first.primary = true;
        }
    }
    out
}

/// 当前鼠标指针位置（物理像素，虚拟桌面坐标）。
pub fn cursor_pos(w: &WebviewWindow) -> Option<(i32, i32)> {
    let p = w.cursor_position().ok()?;
    Some((p.x.round() as i32, p.y.round() as i32))
}

/// 唤起前记录的前台窗口：它的 (pid, 中心点坐标)。没有记录返回 None。
///
/// 用 `winproc::info` 拿窗口矩形；拿不到矩形时只给 pid（定位退回主屏，但焦点恢复仍可用）。
pub fn foreground_target() -> Option<(u32, Option<(i32, i32)>)> {
    let info = crate::winproc::foreground()?;
    if info.pid == std::process::id() {
        return None;
    }
    let center = window_center(info.hwnd);
    Some((info.pid, center))
}

/// 窗口中心点（物理像素）。取不到返回 None（调用方退回主屏）。
fn window_center(hwnd: isize) -> Option<(i32, i32)> {
    let rect = crate::winproc::window_rect(hwnd)?;
    Some((
        (rect.0 + rect.2) / 2,
        (rect.1 + rect.3) / 2,
    ))
}

/// 计算主窗口该来的位置；返回 None 表示保持现状（`current` 模式或读不到显示器）。
pub fn plan_main_placement(
    w: &WebviewWindow,
    settings: &Settings,
    foreground: Option<(i32, i32)>,
) -> Option<Placement> {
    let monitors = collect_monitors(w);
    compute_placement(
        settings.monitor_placement,
        &monitors,
        cursor_pos(w),
        foreground,
        settings.fixed_monitor,
    )
}

/// 应用定位结果：移动主窗口。固定屏失联时只记日志，不改用户设置。
pub fn apply_placement(w: &WebviewWindow, p: Placement, fixed_mode: bool) {
    let _ = w.set_position(tauri::PhysicalPosition::new(p.x, p.y));
    if p.fell_back && fixed_mode {
        tracing::warn!(
            "固定显示器不可用，已临时回退到主显示器（偏好保持不变，重新连接后自动恢复）"
        );
    }
}

/// 焦点恢复：按动作来源与"焦点是否仍属启动器"决定是否把前台还给唤起前的窗口。
///
/// 返回 true 表示做了恢复尝试。
pub fn maybe_restore_focus(action: FocusAction, focus_still_ours: bool, target_pid: u32) -> bool {
    if !should_restore_focus(action, focus_still_ours, target_pid) {
        return false;
    }
    let Some(info) = crate::winproc::info_by_pid(target_pid) else {
        return false;
    };
    // 原窗口已失效（`info` 拿不到）时什么都不做，不抢焦点
    match crate::winproc::activate(&info) {
        Ok(_) => true,
        Err(e) => {
            tracing::debug!("取消后恢复原窗口焦点失败（不影响隐藏）：{e}");
            false
        }
    }
}

/// 解析设置里的定位模式（供调用方判断是不是 fixed，决定回退日志）。
pub fn is_fixed_mode(s: &Settings) -> bool {
    s.monitor_placement == MonitorPlacement::Fixed
}

#[cfg(test)]
mod tests {
    use super::*;
    use efto_core::placement::FocusAction;

    /// 焦点恢复的判定在 core 侧有完整单测，这里确认 app 侧入口直接用它，
    /// 且"没有目标/焦点不属我们"时一律不尝试恢复（不抢焦点）。
    #[test]
    fn restore_focus_never_attempts_without_target_pid() {
        assert!(!maybe_restore_focus(FocusAction::Cancelled, true, 0));
        assert!(!maybe_restore_focus(FocusAction::Launched, true, 123));
        assert!(!maybe_restore_focus(FocusAction::Other, true, 123));
        assert!(!maybe_restore_focus(FocusAction::Cancelled, false, 123));
    }

    #[test]
    fn fixed_mode_helper_matches_setting() {
        let mut s = Settings::default();
        assert!(!is_fixed_mode(&s));
        s.monitor_placement = MonitorPlacement::Fixed;
        assert!(is_fixed_mode(&s));
    }
}
