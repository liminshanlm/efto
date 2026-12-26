//! 启动器主窗口的定位与焦点恢复（纯逻辑，无平台 API，可单测）。
//!
//! 规则（`docs/specs/2026-12-26-monitor-focus.md`）：
//! - 定位模式：`current`（沿用现状，默认）/ `pointer`（跟随指针）/ `foreground`（跟随前台窗口）
//!   / `fixed`（固定显示器，按 `fixed_monitor` 编号，从 0 起）。
//! - 坐标一律是**物理像素**虚拟桌面坐标（可为负，例如主屏在右侧时左侧屏 x 为负）。
//! - 按目标屏的**工作区**（去掉任务栏）与 **DPI 缩放**换算窗口大小，并限制窗口边界不越出工作区；
//!   窗口比工作区还大时以左上角对齐工作区左上角（保证标题/输入框可见）。
//! - 固定屏失联（拔掉）时临时回退主屏，不修改用户偏好；重新连接后按 `fixed_monitor` 恢复。

use serde::{Deserialize, Serialize};

/// 窗口定位模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MonitorPlacement {
    /// 沿用现状（默认）：窗口保持在系统/上次摆放的位置
    #[default]
    Current,
    /// 跟随鼠标指针所在显示器
    Pointer,
    /// 跟随唤起前的前台窗口所在显示器
    Foreground,
    /// 固定显示器（按 `fixed_monitor` 编号，从 0 起）
    Fixed,
}

impl MonitorPlacement {
    /// 从设置字符串解析；不认识的值回落 `current`（默认值，避免升级改变已有习惯）。
    pub fn from_raw(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "pointer" => MonitorPlacement::Pointer,
            "foreground" => MonitorPlacement::Foreground,
            "fixed" => MonitorPlacement::Fixed,
            _ => MonitorPlacement::Current,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            MonitorPlacement::Current => "current",
            MonitorPlacement::Pointer => "pointer",
            MonitorPlacement::Foreground => "foreground",
            MonitorPlacement::Fixed => "fixed",
        }
    }
}

/// 一块显示器的物理像素几何。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    /// 显示器在虚拟桌面里的编号（稳定标识用；拔插后可能变化，所以偏好按"编号"而不是句柄存）
    pub index: usize,
    /// 显示器矩形（物理像素，全局坐标，可为负）
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// 工作区（去掉任务栏/停靠栏；物理像素）
    pub work_x: i32,
    pub work_y: i32,
    pub work_width: i32,
    pub work_height: i32,
    /// DPI 缩放（1.0 = 100%，1.5 = 150%）
    pub scale: f64,
    /// 是否主显示器
    pub primary: bool,
}

impl Monitor {
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.width && py >= self.y && py < self.y + self.height
    }
}

/// 主窗口该落在哪里。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// 屏幕物理坐标（窗口左上角）
    pub x: i32,
    pub y: i32,
    /// 目标显示器编号（诊断/日志用）
    pub monitor_index: usize,
    /// 固定屏失联、临时回退到主屏时为 true（不修改用户偏好）
    pub fell_back: bool,
}

/// 窗口逻辑尺寸（DPI 无关）。主窗口配置是 520×320 逻辑像素。
pub const WINDOW_LOGICAL_WIDTH: f64 = 520.0;
pub const WINDOW_LOGICAL_HEIGHT: f64 = 320.0;

/// 把逻辑尺寸按目标屏 DPI 换算成物理尺寸。
pub fn physical_size(scale: f64) -> (i32, i32) {
    let s = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    (
        (WINDOW_LOGICAL_WIDTH * s).round().max(1.0) as i32,
        (WINDOW_LOGICAL_HEIGHT * s).round().max(1.0) as i32,
    )
}

/// 在给定工作区里居中放置窗口，并限制边界不越出工作区。
///
/// - 窗口比工作区宽/高：左/上对齐工作区（保证输入框可见），不越出右侧/下侧；
/// - 工作区坐标可为负（副屏在左/上方），计算全程用 i64 防溢出。
pub fn clamp_into_work_area(work: (i32, i32, i32, i32), win_w: i32, win_h: i32) -> (i32, i32) {
    let (wx, wy, ww, wh) = (work.0 as i64, work.1 as i64, work.2.max(0) as i64, work.3.max(0) as i64);
    let (w, h) = (win_w.max(1) as i64, win_h.max(1) as i64);
    let x = if w >= ww { wx } else { wx + (ww - w) / 2 };
    let y = if h >= wh { wy } else { wy + (wh - h) / 2 };
    let max_x = wx + (ww - w).max(0);
    let max_y = wy + (wh - h).max(0);
    (x.clamp(wx, max_x) as i32, y.clamp(wy, max_y) as i32)
}

/// 选目标显示器：
/// - `Current` → None（调用方保持现状，不移动窗口）
/// - `Pointer` / `Foreground` → 给定点所在的显示器；不在任何显示器上时退回主显示器；
/// - `Fixed` → 编号 `fixed` 的显示器；不存在（拔掉）时回退主显示器并标 `fell_back`。
pub fn pick_monitor(
    mode: MonitorPlacement,
    monitors: &[Monitor],
    pointer: Option<(i32, i32)>,
    foreground: Option<(i32, i32)>,
    fixed: usize,
) -> Option<(Monitor, bool)> {
    if monitors.is_empty() {
        return None;
    }
    let primary = monitors
        .iter()
        .find(|m| m.primary)
        .unwrap_or(&monitors[0])
        .clone();
    let by_point = |pt: Option<(i32, i32)>| -> Monitor {
        pt.and_then(|(px, py)| monitors.iter().find(|m| m.contains(px, py)).cloned())
            .unwrap_or_else(|| primary.clone())
    };
    match mode {
        MonitorPlacement::Current => None,
        MonitorPlacement::Pointer => Some((by_point(pointer), false)),
        MonitorPlacement::Foreground => Some((by_point(foreground), false)),
        MonitorPlacement::Fixed => match monitors.iter().find(|m| m.index == fixed) {
            Some(m) => Some((m.clone(), false)),
            None => Some((primary, true)),
        },
    }
}

/// 计算目标位置：结合模式与输入，返回 `None` 表示不移动窗口（沿用现状）。
pub fn compute_placement(
    mode: MonitorPlacement,
    monitors: &[Monitor],
    pointer: Option<(i32, i32)>,
    foreground: Option<(i32, i32)>,
    fixed: usize,
) -> Option<Placement> {
    let (mon, fell_back) = pick_monitor(mode, monitors, pointer, foreground, fixed)?;
    let (w, h) = physical_size(mon.scale);
    let work = (mon.work_x, mon.work_y, mon.work_width, mon.work_height);
    let (x, y) = clamp_into_work_area(work, w, h);
    Some(Placement {
        x,
        y,
        monitor_index: mon.index,
        fell_back,
    })
}

/// 焦点恢复的判定（spec 边界与失败态）：只在**主动取消**且焦点仍是启动器时才恢复原窗口。
///
/// `action`：取消 / 启动 / 用户切走；`focus_still_ours`：隐藏那一刻焦点是否还在启动器；
/// `target_pid`：唤起前记录的前台进程（0 = 没有记录）。
pub fn should_restore_focus(action: FocusAction, focus_still_ours: bool, target_pid: u32) -> bool {
    if target_pid == 0 {
        return false;
    }
    matches!(action, FocusAction::Cancelled) && focus_still_ours
}

/// 触发隐藏的动作来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusAction {
    /// 用户按 Esc / 再次按热键取消（主动取消）
    Cancelled,
    /// 启动/打开了某个条目（不抢回焦点）
    Launched,
    /// 用户点到别处（失焦隐藏）或其它非取消路径
    Other,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(index: usize, x: i32, y: i32, w: i32, h: i32, scale: f64, primary: bool) -> Monitor {
        Monitor {
            index,
            x,
            y,
            width: w,
            height: h,
            work_x: x,
            work_y: y,
            work_width: w,
            work_height: h - 40,
            scale,
            primary,
        }
    }

    /// 双屏：主屏 1920x1080@100% 在 (0,0)，左副屏 2560x1440@150% 在 (-2560,0)（负坐标）。
    fn dual() -> Vec<Monitor> {
        vec![
            mon(0, 0, 0, 1920, 1080, 1.0, true),
            mon(1, -2560, 0, 2560, 1440, 1.5, false),
        ]
    }

    #[test]
    fn physical_size_scales_with_dpi() {
        assert_eq!(physical_size(1.0), (520, 320));
        assert_eq!(physical_size(1.5), (780, 480));
        assert_eq!(physical_size(2.0), (1040, 640));
        // 非法缩放按 1.0 处理
        assert_eq!(physical_size(0.0), (520, 320));
        assert_eq!(physical_size(f64::NAN), (520, 320));
    }

    #[test]
    fn clamp_centers_in_work_area_and_never_leaves_it() {
        // 单屏 1920x1040 工作区，窗口 520x320 → 居中
        let (x, y) = clamp_into_work_area((0, 0, 1920, 1040), 520, 320);
        assert_eq!(x, (1920 - 520) / 2);
        assert_eq!(y, (1040 - 320) / 2);
        // 负坐标的副屏：窗口仍落在该工作区内
        let (x, y) = clamp_into_work_area((-2560, 0, 2560, 1400), 780, 480);
        assert!(x >= -2560 && x <= -2560 + 2560 - 780, "x={x}");
        assert!(y >= 0 && y <= 1400 - 480, "y={y}");
        // 窗口比工作区大：左/上对齐，不越出右侧
        let (x, y) = clamp_into_work_area((100, 50, 300, 200), 520, 320);
        assert_eq!((x, y), (100, 50));
    }

    #[test]
    fn each_mode_picks_expected_monitor() {
        let mons = dual();
        // current：不移动
        assert!(compute_placement(MonitorPlacement::Current, &mons, Some((100, 100)), Some((100, 100)), 0).is_none());
        // pointer 在主屏
        let p = compute_placement(MonitorPlacement::Pointer, &mons, Some((100, 100)), None, 0).unwrap();
        assert_eq!(p.monitor_index, 0);
        assert!(!p.fell_back);
        // pointer 在负坐标副屏（150%）
        let p = compute_placement(MonitorPlacement::Pointer, &mons, Some((-100, 100)), None, 0).unwrap();
        assert_eq!(p.monitor_index, 1);
        assert!(!p.fell_back);
        // 副屏按 150% 换算：工作区 2560x1400，窗口 780x480 → 居中
        assert_eq!(p.x, -2560 + (2560 - 780) / 2);
        assert_eq!(p.y, (1400 - 480) / 2);
        // foreground 跟随前台窗口所在屏
        let p = compute_placement(MonitorPlacement::Foreground, &mons, None, Some((-10, 10)), 0).unwrap();
        assert_eq!(p.monitor_index, 1);
        // pointer 悬空（不在任何显示器上）→ 退回主屏
        let p = compute_placement(MonitorPlacement::Pointer, &mons, Some((99999, 99999)), None, 0).unwrap();
        assert_eq!(p.monitor_index, 0);
    }

    #[test]
    fn fixed_monitor_falls_back_to_primary_and_returns_when_back() {
        let mons = dual();
        // 固定副屏（编号 1）→ 命中
        let p = compute_placement(MonitorPlacement::Fixed, &mons, None, None, 1).unwrap();
        assert_eq!(p.monitor_index, 1);
        assert!(!p.fell_back);
        // 拔掉副屏：只剩主屏 → 回退主屏并标记 fell_back
        let only_primary = vec![mon(0, 0, 0, 1920, 1080, 1.0, true)];
        let p = compute_placement(MonitorPlacement::Fixed, &only_primary, None, None, 1).unwrap();
        assert_eq!(p.monitor_index, 0);
        assert!(p.fell_back, "固定屏失联应标回退（不修改用户偏好）");
        // 主屏被拔掉只剩副屏：primary 字段为 false 时取第一块
        let only_second = vec![mon(1, -2560, 0, 2560, 1440, 1.5, false)];
        let p = compute_placement(MonitorPlacement::Fixed, &only_second, None, None, 0).unwrap();
        assert_eq!(p.monitor_index, 1);
        assert!(p.fell_back);
        // 重新连接后（偏好仍是 1）恢复原屏
        let p = compute_placement(MonitorPlacement::Fixed, &mons, None, None, 1).unwrap();
        assert_eq!(p.monitor_index, 1);
        assert!(!p.fell_back, "重新连接后应恢复偏好屏");
    }

    #[test]
    fn single_screen_behaves_like_current() {
        let mons = vec![mon(0, 0, 0, 1920, 1080, 1.0, true)];
        // 单屏 pointer/foreground 都落在主屏，位置与居中一致
        let p = compute_placement(MonitorPlacement::Pointer, &mons, Some((5, 5)), None, 0).unwrap();
        let q = compute_placement(MonitorPlacement::Foreground, &mons, None, Some((5, 5)), 0).unwrap();
        assert_eq!((p.x, p.y), (q.x, q.y));
        assert_eq!(p.monitor_index, 0);
    }

    #[test]
    fn placement_never_overflows_on_extreme_coordinates() {
        // 极大负坐标（多屏摆很远）：i64 中间运算不溢出，结果仍落回工作区
        let m = mon(1, -100_000, -50_000, 1920, 1080, 1.5, false);
        let (x, y) = clamp_into_work_area(
            (m.work_x, m.work_y, m.work_width, m.work_height),
            physical_size(m.scale).0,
            physical_size(m.scale).1,
        );
        assert!(x >= -100_000 && x <= -100_000 + 1920 - 780, "{x}");
        assert!(y >= -50_000 && y <= -50_000 + 1040 - 480, "{y}");
    }

    #[test]
    fn focus_restores_only_on_cancelled_with_our_focus_and_known_target() {
        assert!(should_restore_focus(FocusAction::Cancelled, true, 4242));
        // 用户主动切走（失焦隐藏）：不抢回
        assert!(!should_restore_focus(FocusAction::Other, true, 4242));
        assert!(!should_restore_focus(FocusAction::Other, false, 4242));
        // 启动新应用：不抢回
        assert!(!should_restore_focus(FocusAction::Launched, true, 4242));
        assert!(!should_restore_focus(FocusAction::Launched, false, 4242));
        // 焦点已不属于启动器
        assert!(!should_restore_focus(FocusAction::Cancelled, false, 4242));
        // 没有记录原窗口
        assert!(!should_restore_focus(FocusAction::Cancelled, true, 0));
    }

    #[test]
    fn placement_string_roundtrip_and_unknown_falls_back_to_current() {
        for m in [
            MonitorPlacement::Current,
            MonitorPlacement::Pointer,
            MonitorPlacement::Foreground,
            MonitorPlacement::Fixed,
        ] {
            assert_eq!(MonitorPlacement::from_raw(m.as_str()), m);
        }
        assert_eq!(MonitorPlacement::from_raw("weird"), MonitorPlacement::Current);
        assert_eq!(MonitorPlacement::from_raw("  Pointer "), MonitorPlacement::Pointer);
        assert_eq!(MonitorPlacement::default(), MonitorPlacement::Current);
    }
}
