# 截图选区：鼠标下的窗口与界面元素自动识别

- **Date**: 2026-12-16
- **Status**: done
- **相关**: `docs/specs/2026-12-16-shot-window-control-detect.md`、`crates/app/src/detect.rs`、
  `frontend/screenshot.js`、`docs/architecture.md` §目标识别、`docs/macos-parity-todo.md`

## 为什么这么改

截图时要对齐一个窗口或一个控件，靠手拖四条边反复微调。多数截图工具会在光标移动时高亮
鼠标下的目标、单击即选中。本改动把这条能力做成 `off` / `window` / `smart` 三档，默认
`window`（零 UIA/AX 依赖风险，启动与稳定性优先）。

## 关键决策

- **平台差异只在 `detect.rs`**：前端、设置项、返回结构 `{x,y,w,h,kind,degrade?}` 两端共用。
  Windows 窗口候选从 `WindowFromPoint` 起沿 `GetWindow(hwnd, GW_HWNDNEXT)` 往下找，跳过
  本进程 PID、不可见窗口、桌面 `Progman`/`WorkerW`；矩形优先 `DWMWA_EXTENDED_FRAME_BOUNDS`，
  减掉 Win10+ 的不可见阴影。macOS 窗口用 `CGWindowListCopyWindowInfo` 的 Z 序列表，
  按点包含 + owner PID 过滤；无候选时退回光标所在显示器工作区。
- **坐标口径统一在命令层**：前端传图内物理像素（`clientX*scale+offX`），`commands::shot_detect`
  加 `Shot.origin` 转虚拟桌面物理坐标交给 `detect_at`，返回时再减 `origin` 换回图内物理；
  前端再按 `(x-offX)/scale` 换算 CSS 像素。混合缩放多屏各窗口用自己的 `scale`。
- **控件查询离主链路 + 硬超时**：`smart` 用持久 `shot-detect` 线程 + `recv_timeout(120ms)`；
  超时或永久失败就把 worker 丢弃，并让 `DetectSession` 在本次截图会话降级为 `window`，
  只在首次降级返回 `degrade` 标记，前端提示 3 秒并写 `tracing::warn`，不反复卡、不静默成功。
- **Windows UIA 提 `windows` 0.62 直接依赖**：`windows-sys` 0.59 没导出 `IUIAutomation`；
  该版本已在锁文件（tao/tauri/wry 带入），不新增下载与版本分叉。
  macOS AX 只需补 `AXUIElementCreateSystemWide` / `AXUIElementCopyElementAtPosition` /
  `AXUIElementGetPid` 声明，未授权辅助功能时直接按 `permission` 降级、不弹授权框。
- **前端延迟到 pointerup 再判定单击**：pointerdown 若落在高亮框内先挂起 `detectPending`，
  位移 <3px 才选中高亮目标；≥3px 走 `beginDetectFallback` 回到正常框选/选区内移动。
  选中判定排在"恢复上一个选区"之前（双击复制语义不变）。高亮只画在 `#live` 临时层，
  不进 `compositeOverlay()` 与撤销栈；拖拽/工具/长图模式下到达的过期结果直接丢弃。
- **无效元素判据纯函数化**：`element_usable` 排除同 PID/pid 0、<4×4、≥整屏、与窗口矩形相同，
  再夹紧到桌面；`pick_foreign` 跳过自身 PID 与无效候选，可在无桌面环境下单测。

## 踩过的坑

- `DetectOutcome` 用 `#[serde(flatten)]` 输出 `rect` 字段并可选 `degrade`，JSON 形状是全平铺的
  `{x,y,w,h,kind}` + 可选 `degrade`，前端不要按 `res.rect.x` 取。
- `scripts/check-i18n.js` 会拒绝未登记的动态 key；`'shot.detect.kind.' + kindKey` 改成显式
  `shot.detect.kind.element` / `shot.detect.kind.window` 三元，避免扩守卫白名单。
- 覆盖层自己就在光标下，若不过滤本进程 PID 永远只会识别到自己；钉图/便签同理，统一由
  `pick_foreign` 跳过。

## 验证到什么程度

- `cargo test -p efto-app`：140 通过，含 `detect::tests` 4 项（桌面夹紧、跳过本进程、元素过滤、
  smart→window 降级只返回一次）。
- `cargo test -p efto-core` 含 `shot_detect_mode_normalizes_and_falls_back_to_default`（缺字段默认
  `window`、非法值回落、序列化为小写）。
- `node --check frontend/screenshot.js frontend/settings.js frontend/pin.js frontend/color-picker.js`、
  `node scripts/check-i18n.js`（604 keys）、`node scripts/check-frontend.js`、
  `node scripts/check-shot-geom.js` 通过。
- **没验证**：Windows 真机 GUI（记事本悬停高亮/单击选中/smart 控件/钉图跳过/DWM 边框/多屏混合缩放）
  未在本次自动化环境中执行；macOS 未在真机编译与手测（全部清单见 `docs/macos-parity-todo.md` 该行）。
