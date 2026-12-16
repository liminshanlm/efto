# 长截图自动滚动 + 失败反馈

- **Date**: 2026-12-16
- **Status**: done
- **相关**: `docs/specs/2026-12-16-shot-long-scroll-auto.md`、`docs/architecture.md` §长截图、
  `crates/app/src/screenshot.rs`、`crates/app/src/scroll.rs`、`crates/app/src/commands.rs`、
  `frontend/long-controls.{html,js}`、`docs/macos-parity-todo.md`

## 为什么这么改

手动拖滚动条是长截图里最没价值的劳动，也是拼接失败的主因；失败时用户全程无反馈，只能等超时；
页面到底后还要白等 2.5 秒空闲判据。改为默认自动滚动 + 状态机 + 六条退出路径通知。

## 关键决策

- **状态机抽成平台无关纯结构 `LongPlan`**（`screenshot.rs`）：输入是否有新增行 / 匹配失败 /
  已拼像素 / 发送失败 / 暂停 / 手动，输出动作与 `LongEnd` 原因。四条单测覆盖
  `Scrolling↔Waiting→Done`、`TooFast` 减半重试后转 `Manual`、手动回滚与暂停、发送失败降级。
- **`scroll_delta` 增参数**：`band_h`（自动 48 / 手动 96 行）与 `allow_reverse`，返回
  `ScrollDelta{rows, reverse}`；反向只在误差更小且 `allow_reverse` 时取；带高夹紧到
  `min(band_h, h/3).max(8)`。匹配失败返回 `None` 时保留 `last_frame` 锚点，手动回滚可重接。
- **按钮放到独立控制窗而不是覆盖层**：长图时覆盖层必须 `set_ignore_cursor_events(true)` 才能让
  滚轮落到目标窗口，穿透后覆盖层里的 HTML 按钮收不到点击。新增 308×44 的
  `long-controls.html` 窗口（置顶、不占任务栏，定位在选区右下角内侧），通过
  `screenshot_long_status/pause/manual` 与后台共享的 `LongLive` 状态交互；`Space`/`Esc`
  仍由宿主临时全局热键处理。
- **滚轮注入在 `scroll.rs`**：Windows 先 `SetCursorPos` 到选区中心再 `SendInput` 鼠标滚轮
  （格数 `ceil(step/60)` 夹 1..12），目标窗口用 `WindowFromPoint` 并按 Z 序过滤本进程/不可见/
  `Progman`/`WorkerW` 再用 `IsWindow` 校验；macOS 用 `window_stack_with_ids` 找目标，
  `CGWarpMouseCursorPosition` + `CGEvent::new_scroll_wheel_event2` + `CGEvent::post`。
  实测位移以 `scroll_delta` 为准，不依赖步长转格精度。
- **退出原因进入通知**：`LongEnd` 映射到取消 / 无滚动 / 未检测到可滚动内容 / 没有检测到滚动 /
  保存通知（带到底·长度上限·手动结束·时间步数上限 + 尺寸 + 真实路径 + 复制结果）；
  无滚动或 0 行不产出空图。

## 踩过的坑

- 覆盖层穿透与控制窗的取舍（见上）：不要试图在穿透窗口里放可点击按钮。
- 暂停状态存两份（`LongLive.paused` 与 `LongPlan.paused`）：控制条命令和 `Space` 热键直接改
  `LongLive`，线程每轮先同步回 `LongPlan` 再发布快照，避免互相覆盖。
- 本次编译出现了三条新 warning（未使用 import / `mut` / mac 专用常量 `MSG_PERMISSION`），
  已清理并用 `cfg_attr(not(target_os="macos"), allow(dead_code))` 处理。

## 验证到什么程度

- `cargo test -p efto-app`：147 passed / 0 failed / 1 ignored（含 `long_plan_*` 4 项、
  `scroll_delta_*` 6 项）；`node --check` 五份前端 JS、`check-i18n.js`（615 keys）、
  `check-frontend.js`、`check-shot-geom.js`（8 组）通过。
- **没验证**：Windows 真机 GUI 长图全链路（自动滚动/暂停/切手动/无滚动/回滚/上限/六条通知）、
  `Space` 临时热键注册、控制窗定位与焦点；macOS 未编译未手测（清单见 `docs/macos-parity-todo.md`）。
