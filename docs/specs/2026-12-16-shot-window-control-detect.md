# 截图选区：鼠标下的窗口与界面元素自动识别（Windows + macOS）

- **Date**: 2026-12-16
- **Status**: done
- **优先级**: P1
- **相关**: `frontend/screenshot.{html,js}`、`crates/app/src/screenshot.rs`、`crates/app/src/windows.rs`、
  `crates/app/src/ax.rs`、`crates/core/src/config.rs`、`docs/specs/2026-12-16-shot-selection-handles.md`

## 背景与问题

框选一块"正好是一个窗口"或"正好是一个按钮"的区域，现在全靠手拖。要截一个对话框，
得目视对齐四条边；要截 DCS 里的一个操作面板，得反复微调。多数截图工具（含 sniplite）
都会在光标移动时自动识别鼠标下的窗口/控件并高亮，单击即选中。

efto 目前完全没有这个能力：`frontend/screenshot.js` 全程只认手拖（`pointerdown` 落锚点 →
`pointermove` 改 `sel`），后端 `crates/app/src/screenshot.rs` 只有抓屏与裁剪，
连 `WindowFromPoint` 都没调用过。

难点有四个，必须在 spec 里定死，否则实现会跑偏：

1. **覆盖层自己挡在光标下**。截图时 efto 的覆盖层铺满整个虚拟桌面，`WindowFromPoint` 会返回它自己。
2. **DPI 混合缩放**。覆盖层是每屏一个窗口（`crates/app/src/windows.rs:550-571`），
   前端坐标是 CSS 像素，`WindowFromPoint` 要物理像素，二者已经有一套映射（`overlay_mapping`，
   `crates/app/src/commands.rs:1019-1047`）。
3. **控件识别可能卡住**。UIA（Windows）/ AX（macOS）在个别应用上单次查询可达数百毫秒，
   直接在主链路上调用会让拖选变卡。
4. **两个平台是两套 API**。Windows 走 Win32 + UIA，macOS 走 CoreGraphics + AX，
   本 spec 要求**两端都实现**，不是先做 Windows。

## 目标与非目标

目标：

1. 光标在覆盖层上移动且**没有在拖拽、没有激活工具**时，自动识别鼠标下的目标并画一个高亮框；
   单击（不拖动）即把该目标设为选区。
2. 三级识别模式，设置项可切（默认见「开放问题」第 2 条）：
   - `off`：关闭识别，行为与现在完全一致；
   - `window`：只识别顶层窗口；
   - `smart`：先试界面元素，拿不到或超时就退回窗口。
3. **Windows 与 macOS 同批实现**，两端共用前端、共用设置项、共用返回结构；
   平台差异只落在 `detect.rs` 的两份后端实现里。
4. 识别结果统一落在**虚拟桌面物理像素**坐标系，由前端按既有映射换算回 CSS 像素，
   多屏/混合缩放一致。
5. 控件查询有硬超时（120ms）；一次超时就把本次会话降级为 `window` 模式并在日志里记一条，
   不再反复卡。切回 `smart` 需要重新开始截图。
6. 识别耗时只在"没在拖拽"时发生，且限频 80ms 一次，不影响拖选跟手感。

非目标（本次不做）：

- 不做"窗口列表选择器"（下拉列出所有窗口让用户挑），只做鼠标下的目标。
- 不做选区吸附（拖到接近窗口边界时自动贴边）。本次是"选中整个目标"，不是"帮助对齐"。
- 不做 OCR/文字块级识别（那是 OCR 的事）。
- 不记录用户选过哪些窗口，不做"常用窗口"。
- 不改选区手柄/微调（见 `2026-12-16-shot-selection-handles.md`），但两者要能共存：
  识别出的选区同样支持八向缩放与方向键微调。
- 不做 Linux（无对应截图实现，`screenshot.rs` 在此平台本就报错）。

## 行为约定

### 触发与前端表现

1. **触发条件**：`pointermove` 在覆盖层上、`!dragging && !moving && !resizing && !tool && !longMode`
   且距上次查询 ≥ 80ms 时，向宿主发一次 `shot_detect(x, y, mode)`（`x/y` 为**该点在图内的物理像素**，
   与 `sel` 用同一套换算：`px = clientX * scale + offX`）。
2. **节流与超时的关系**：节流只管"发起间隔"；**上一次查询未返回就跳过本次**（不排队）。
   这条替代了"80ms 节流 + 120ms 超时"可能的叠加。
3. **前端表现**：高亮框用 1px `#78a2ff` 描边 + 虚线 `setLineDash([4,3])`
   （与实线选区边框区分）；`#hint` 显示 `宽 × 高 · 窗口|元素`。
4. **单击选中**：`pointerdown` 命中已被高亮的目标且 `pointerup` 前位移 < 3px，即把选区设为该目标
   （CSS 像素），显示工具栏；这条要排在"恢复上一个选区"之前
   （现有逻辑在 `frontend/screenshot.js:831-834`）。
5. **拖拽优先**：一旦位移 ≥ 3px，立即放弃识别结果并进入正常框选；拖拽期间不查询。
6. **悬停高亮不参与合成**：高亮框只画在临时层（见 `2026-12-16-shot-dirty-rect-redraw.md`），
   既不影响 `compositeOverlay()` 的结果，也不进撤销栈。

### Windows 后端

7. `WindowFromPoint` → 若进程 ID 等于本进程（覆盖层、钉图、便签、插件窗口都是我们的），
   用 `GetWindow(hwnd, GW_HWNDNEXT)` 沿 Z 序往下找第一个不属于本进程且可见的窗口。
8. 窗口矩形优先 `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)`（去掉 Win10+ 的不可见边框），
   失败退回 `GetWindowRect`（`Win32_Graphics_Dwm` 已在依赖里，`tile.rs` 已在用）。
9. `smart` 再试控件：`IUIAutomation::ElementFromPoint`，取 `CurrentBoundingRectangle`，
   排除同 PID 元素；元素矩形小于 4×4 或等于整屏时视为无用结果，退回窗口矩形。
10. **UIA 依赖要加**：`windows-sys` 0.59 **没有**导出 `IUIAutomation` / `ElementFromPoint`
    （实测命中 0 次），需把锁文件里已在的 `windows` 0.62.2 提为直接依赖（由 tao/tauri/wry 带入，
    不新增下载、不产生版本分叉），开 `Win32_UI_Accessibility` + `Win32_System_Com` feature。
    备选：退回 MSAA（`AccessibleObjectFromPoint`，`windows-sys` 加 `Win32_UI_Accessibility` 即可，
    零新 crate），但现代应用（Electron/WPF/UWP）暴露的控件信息极少。见「开放问题」第 3 条。

### macOS 后端

11. 窗口：`CGWindowListCopyWindowInfo(.optionOnScreenOnly, .excludeDesktopElements)` 取在屏窗口列表，
    按 Z 序（返回顺序即前后序）找第一个包含该点、且 owner PID 不等于本进程的窗口。
    **该 API 已在 `crates/app/src/ax.rs:609-621` 的 `window_bounds()` 里用过**，
    本次扩成同时取 `kCGWindowOwnerPID` 与 `kCGWindowBounds`。
12. 控件：`AXUIElementCreateSystemWide()` + `AXUIElementCopyElementAtPosition(systemwide, x, y, &elem)`，
    取 `kAXPositionAttribute` + `kAXSizeAttribute`；拿不到就退回窗口矩形。
    `ApplicationServices` 框架已在 `crates/app/src/ax.rs:238` 链接，只需补这两个符号的声明。
13. **权限**：AX 查询需要「辅助功能」授权。未授权时**直接降级为 `window`**（CGWindow 不需要该权限），
    并在 `#hint` 提示一次"控件识别需要辅助功能权限"。
    用现有 `crates/app/src/permissions.rs:9` 的 `accessibility_trusted()` 判据，不新写一套。
14. macOS 没有 DWM 扩展边框概念：用 `kCGWindowBounds` 即可（它已是可见窗口的区域）。

### 跨平台统一

15. 返回结构统一为 `{ x, y, w, h, kind }`，`kind ∈ { window, element, none }`，坐标是虚拟桌面物理像素。
16. 矩形一律夹进虚拟桌面矩形；Windows 用 `EnumDisplayMonitors` 的并集（已有
    `crates/app/src/screenshot.rs:403-443`），macOS 用 `displays()` 的并集
    （已有 `crates/app/src/screenshot.rs:595-614`）。
17. 设置项 `shot_detect_mode: "off" | "window" | "smart"`，归一函数丢弃非法值回落默认。
    设置页在「截图」页（`2026-12-16-shot-output-settings.md`）加一段三选一。
18. **失败可见**：首次超时降级时 `#hint` 追加一句"控件识别不可用，已退回窗口识别"（3 秒后消失），
    并写 `tracing::warn`。查询永久失败（COM/AX 初始化失败）同样降级，不静默。

## 边界与失败态

| 场景 | 表现 |
| --- | --- |
| 光标下是本进程窗口（覆盖层/钉图/便签） | 跳过，识别其下第一个外部窗口 |
| 光标下是桌面本身 | 返回该显示器工作区，`kind = window` |
| 有窗口但没有可用控件 | 退回窗口矩形 |
| 控件查询 > 120ms（两端） | 退回窗口矩形；该次会话降级为 `window` 并提示一次 |
| 控件矩形为 0 面积 / 整屏 | 视为无用，退回窗口矩形 |
| Windows：目标窗口有 DWM 阴影 | 用扩展边框，避免框比窗口大一圈 |
| macOS：未授予辅助功能 | `smart` 降级为 `window`（CGWindow 不需该权限），提示一次，不反复弹授权 |
| macOS：目标窗口跨屏 | 矩形夹进虚拟桌面，可整体选中 |
| 混合缩放多屏 | 后端只认物理像素，前端按各窗口自己的 `scale` 换算 |
| 全屏独占应用在前台 | 覆盖层拿不到焦点时本就截不到，识别自然无结果；不额外处理 |
| 用户正在拖拽/已激活工具/长图模式 | 不查询、不显示高亮（不干扰） |
| `shot_detect_mode = off` | 不发起任何后端调用 |
| Linux | 截图能力本身不可用，识别不实现 |

## 涉及文件

- `crates/app/src/detect.rs`（新增：`detect_at(x, y, mode) -> DetectRect` 的平台无关外壳 +
  矩形夹紧 + 降级状态机；Win32 与 AX 两个后端各自 `#[cfg]` 实现）
- `crates/app/src/commands.rs`（`shot_detect` 命令：物理坐标校验、调用 `detect_at`、返回 `kind`；
  会话态降级标记）
- `crates/app/src/lib.rs`（登记 `shot_detect`）
- `crates/app/src/screenshot.rs`（导出虚拟桌面矩形与夹紧函数供 detect 复用）
- `crates/app/src/ax.rs`（补 `AXUIElementCreateSystemWide` / `AXUIElementCopyElementAtPosition` 声明；
  扩 `window_bounds()` 取 owner PID）
- `crates/app/Cargo.toml`（Windows：`windows` 0.62 提为直接依赖，或 `windows-sys` 加
  `Win32_UI_Accessibility` 走 MSAA；macOS：无需新依赖，`objc2-core-graphics` 已有）
- `crates/core/src/config.rs`（`ShotDetectMode` 枚举 + 字段 + 归一 + 单测）
- `frontend/screenshot.html` / `screenshot.js`（限频查询、高亮绘制、单击选中、拖拽优先、降级提示）
- `frontend/settings.html` / `settings.js` / `locales/{zh-CN,en-US}.json`（三选一设置项与提示文案）
- `docs/architecture.md`（新增一小节：识别链路、两端后端、坐标口径、超时与降级）
- `docs/help.zh-CN.md` / `docs/help.en-US.md`（截图条目补"自动识别窗口/控件，单击选中"；
  注明 macOS 需辅助功能权限才能识别控件）
- `docs/macos-parity-todo.md`（登记为"已同步（代码侧）"，附 mac 真机验证清单）
- `.agents/notes/implemented/feature/2026-12-16-shot-window-control-detect.md`

## 验收标准

1. **Windows**：默认设置下光标移到记事本窗口上出现虚线高亮框，`#hint` 显示尺寸与"窗口"。
2. **Windows**：单击不拖动即选中整窗；再拖空白处可正常重新框选。
3. **Windows**（`smart`）：光标移到一个标准控件（记事本菜单项或设置页复选框）上，
   高亮框贴合该控件而不是整窗。
4. **macOS**：同样的三条在 Finder / 系统设置窗口上成立（`window` 模式必定可用；
   `smart` 需授予辅助功能）。
5. 设置改成「仅窗口」时同一控件上高亮整窗；改成「关闭」时不出现任何高亮（两端一致）。
6. 光标在钉图/便签窗口上时，高亮的是它们**下面**的那个窗口（两端一致）。
7. 混合缩放双屏（2x + 1x）下在两块屏各识别一次，高亮框与目标边缘对齐，无缩放漂移（两端）。
8. 拖拽过程中不出现高亮、不发起查询；松手后恢复。
9. 超时场景触发后退回窗口识别，`#hint` 出现降级提示，日志有 `tracing::warn`，
   且不出现"每次移动都卡"。
10. macOS 未授予辅助功能时 `smart` 自动降级为 `window`，提示一次，不重复弹授权框。
11. 带 DWM 阴影的窗口（Windows）：高亮框与可见窗口边界对齐。
12. 门禁：`cargo test -p efto-app`（含 `detect` 的夹紧/跳过本进程/降级状态机纯逻辑单测）、
    `node --check frontend/screenshot.js`、`node scripts/check-frontend.js`、
    `node scripts/check-i18n.js` 通过；macOS 侧至少 `cargo build` 通过。

## 验证

| # | 验收标准 | 证据 |
| --- | --- | --- |
| 1–3 | Windows 识别与单击选中 | 未做 GUI 实机手测（自动化环境无真机桌面）；代码路径：`detect.rs::platform_window`/`platform_probe_element`、`screenshot.js::queryDetect`/`detectPending`/`beginDetectFallback`；单测 `cargo test -p efto-app detect` 4 项通过 |
| 4 | macOS 三条 | 未在 mac 编译与手测（清单见 `docs/macos-parity-todo.md`）；代码侧已实现 CGWindow + AX |
| 5 | 三种模式（两端） | 未做 GUI 手测；`config.rs::shot_detect_mode_normalizes_and_falls_back_to_default` 通过（缺省/非法回落、序列化），设置页 `#shotDetectSeg` 三选一与保存已接入、`check-i18n.js`/`check-frontend.js` 通过；前端 `detectMode==='off'` 直接跳过调用 |
| 6 | 排除本进程窗口（两端） | `detect.rs::pick_foreign_skips_self_and_invalid_candidates`、`element_usable_filters_self_tiny_screen_and_window_sized` 通过；两端窗口/元素后端均以 self pid 过滤，GUI 手测未做 |
| 7 | 混合缩放（两端） | 未做双屏手测；前端换算沿用既有 `offX/offY/scale`，后端矩形为虚拟桌面物理像素并夹紧 |
| 8 | 拖拽不干扰 | 代码层：`queryDetect` 在 `!dragging && !moving && !resizing && !cur && !tool && !longMode` 才发起，过期返回丢弃；位移 ≥3px 走 `beginDetectFallback`；未做 GUI 手测 |
| 9 | 超时降级 | `detect_session_degrades_smart_to_window_once` 通过（仅首次返回 `degrade`）；worker `recv_timeout(120ms)` 超时丢弃并 `tracing::warn`；入口 `showDetectDegrade` 提示 3 秒。真实超时窗口未手测 |
| 10 | mac 未授权降级 | 代码侧 `platform_probe_element` 查 `accessibility_trusted()` 未授权返回 `PermissionDenied`，前端 `reason==='permission'` 显示 `shot.detect.permission`、不弹授权；未在 mac 手测 |
| 11 | DWM 扩展边框 | 代码侧 `dwm_frame_rect` 优先 `DWMWA_EXTENDED_FRAME_BOUNDS`、失败退回 `GetWindowRect`；未做 GUI 手测 |
| 12 | 门禁 | `cargo test -p efto-app` 140 passed / 0 failed、`cargo test -p efto-core` 通过；`node --check frontend/screenshot.js`、`node scripts/check-frontend.js`、`node scripts/check-i18n.js`（604 keys）、`node scripts/check-shot-geom.js` 通过；macOS `cargo build` 未执行（无 mac 环境） |

可脱离真机桌面单测的部分（两端通用）：`clamp_rect_to(desktop, rect)`、
"跳过本进程窗口"的决策（把候选序列抽成纯函数 `pick_foreign(candidates, pid)`）、
模式解析与降级状态机。真机只验证 Win32/UIA 与 CGWindow/AX 是否接通。

## 开放问题

| # | 问题 | 结论 | 理由 |
| --- | --- | --- | --- |
| 1 | 两端是否都做 | **都做**（用户已定） | 只做一端会让同一功能在两个平台行为不一致 |
| 2 | 默认模式 | `window` | 零新依赖、两端都必定可用；`smart` 作为可选，开了才产生 UIA/AX 依赖与超时风险（与 `AGENTS.md` 第 12 条"启动速度与稳定性第一"一致） |
| 3 | Windows 用 UIA 还是 MSAA | UIA，提 `windows` 0.62 为直接依赖 | 版本已在锁文件（不新增下载）；MSAA 在现代应用上几乎拿不到控件。若你要求零新依赖则退 MSAA，功能打折 |
| 4 | 高亮框样式 | 虚线 + 尺寸提示 | 必须与实线选区区分，否则分不清"候选还是已选" |
| 5 | 单击选中 vs 双击选中 | 单击 | 与用户肌肉记忆一致；双击仍是"复制"（现有语义） |
| 6 | 是否做吸附 | 不做 | 吸附会与"选中整个目标"冲突 |
| 7 | 识别是否也用于取色器 | 不做 | 取色只需要像素，不需要矩形 |
