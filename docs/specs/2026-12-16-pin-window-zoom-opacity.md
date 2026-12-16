# 钉图窗口：滚轮缩放 + Ctrl+滚轮调透明度

- **Date**: 2026-12-16
- **Status**: done
- **优先级**: P0
- **相关**: `frontend/pin.{html,js}`、`crates/app/src/windows.rs`（`open_pin`）、
  `crates/app/src/commands.rs`（`pin_drag` / `pin_copy`）、`docs/specs/2026-12-16-shot-overlay-i18n.md`

## 背景与问题

钉图窗口是"把一张截图贴在屏幕上对照着看"，但现在的交互只有键盘三个键：

- `frontend/pin.js:55-64`：`+` / `=` 放大 0.1、`-` 缩小 0.1、`0` 复位 1×，范围 0.3–4。
- `frontend/pin.js:43-47`：双击或右键关闭。`Ctrl+C` 复制回剪贴板。

问题在于**缩放是假的**：窗口 `inner_size` 在建窗时就固定成图片原始像素
（`crates/app/src/windows.rs:818`），`resizable(false)`（`:822`），而缩放只改了
`img.style.transform = scale(z)`（`frontend/pin.js:57`）。放大后图片超出可视区被 `overflow:hidden`
裁掉（`frontend/pin.html:13`），缩小后四周留黑底（`pin.html:14` 的 `background:#000`）。
所以"缩放"实际是"裁剪预览"，用户想看清细节时反而看不全。

另外没有透明度调节：把截图钉在屏幕上对照录入数据时，需要调淡一点才能看到底下的界面。

## 目标与非目标

目标：

1. 滚轮缩放：光标在钉图上滚动即缩放，一步一档（沿用现有 0.1 步长与 0.3–4 范围），
   缩放时**窗口尺寸同步变化**，图片永远完整可见、不裁剪。
2. `Ctrl+滚轮` 调窗口透明度，范围 0.2–1.0、步长 0.1，默认 1.0（不透明）。
3. 键盘 `+` / `-` / `0` 保留为滚轮缩放的等价入口；新增 `Ctrl+↑/↓` 为透明度等价入口。
4. 缩放与透明度都是**会话态**：不落盘、不改设置、关掉即忘。

非目标（本次不做）：

- 不做"隐藏/显示全部钉图"（用户已明确本次不做）。
- 不做拖动改大小（现在是整窗拖动 `pin_drag`）、不做旋转/翻转。
- 不做钉图再编辑（在图上继续标注）。钉图窗口只有 `<img>` 与原图 png
  （`frontend/pin.html:36`、`crates/app/src/commands.rs:1527`），再编辑需要把标注文档化交宿主渲染；
  承载该能力的 `2026-12-16-shot-vector-annotation.md` 已判 **rejected**，本次与后续都不提供。
- 不做"贴剪贴板图片/文字"（`F3` 类能力），不在本次范围。
- 不做透明度/缩放的持久化与"每张钉图记住自己的状态"。
- 不改钉图关闭即删 png 的既有语义（`crates/app/src/lib.rs:413-421`）。

## 行为约定

1. **缩放以窗口为轴**：缩放只改窗口的**宽高**，左上角位置不变；缩放后若窗口右下角超出该显示器
   工作区，则把位置往左上夹紧到刚好放得下（不跨屏搬移）。
2. **尺寸换算**：窗口尺寸 = 图片像素尺寸 × zoom，按物理像素四舍五入，最小 16×16。
   原图尺寸由建窗时传入的 `width/height` 记下来（`open_pin` 的入参已经是物理像素）。
   新尺寸通过新增命令 `pin_zoom(id, scale)` 下发，由宿主 `set_size(PhysicalSize)`——不在前端直接
   改窗口（WebView2 里没有改宿主窗口尺寸的能力，且要保持"前端只管画"的分工）。
3. **滚轮语义**：`wheel` 事件（`deltaY < 0` = 上滚 = 放大）。每格滚轮算一档（0.1），
   并在 `preventDefault` 后吞掉事件，避免拖动时触发页面滚动。缩放取整到 0.1 的倍数，避免浮点漂移
   累积（0.1 连续加十次不等于 1.0 的经典问题）。
4. **透明度实现**：钉图窗口建窗时改为 `transparent(true)`，页面 `html,body { background: transparent }`，
   透明度施加在根元素（`document.documentElement.style.opacity`），使图片与窗口一起变淡、
   底下真实界面透出来。窗口阴影（`shadow(true)`）在透明窗口下的表现按平台差异记录
   （Windows 上 `shadow` 与 `transparent` 同时开启可能不生效，见「开放问题」第 2 条）。
5. **数值夹紧**：zoom 夹在 `[0.3, 4]`；opacity 夹在 `[0.2, 1.0]`。到端点继续滚不报错、不变形。
6. **失效保护**：窗口已被关掉（用户双击/右键/Esc 关闭）后迟到的 `pin_zoom` 返回明确错误，
   前端忽略（不弹错误横幅）；`pin_zoom` 找不到窗口时错误文案是"钉图窗口已关闭"。
7. **文案**：新增的提示（缩放百分比、透明度百分比浮层）走词典，见
   `2026-12-16-shot-overlay-i18n.md` 的 `pinw.*` 命名空间。

## 边界与失败态

| 场景 | 表现 |
| --- | --- |
| 缩放到窗口比显示器工作区还大 | 允许（用户可能就是想放大看局部），位置夹紧使左上角仍在工作区内 |
| 缩放到 0.3 倍 | 停在 0.3，窗口 16px 下限保护（极小图也不会变成 0 高） |
| 透明度到 0.2 | 停在 0.2，不继续变淡（避免"钉图看不见了又关不掉"） |
| `pin_zoom` 传非法 scale（NaN/负数/0） | 后端拒绝并返回"缩放值非法"，窗口尺寸不变 |
| 钉图窗口已关闭 | `pin_zoom` 返回"钉图窗口已关闭"，前端忽略 |
| 多屏 / 高 DPI | 尺寸按物理像素下发；位置夹紧用该窗口所在显示器的工作区 |
| 缩放的钉图跨屏拖动后再缩放 | 按**当前**所在显示器工作区夹紧，不搬回原屏 |
| 关闭钉图 | 会话态丢失（缩放与透明度回到 1.0 / 1.0），临时 png 照旧删除 |

## 涉及文件

- `frontend/pin.html`（`background: transparent`；新增缩放/透明度浮层；引入 `i18n.js`）
- `frontend/pin.js`（`wheel` 与 `Ctrl+wheel`；`pin_zoom` 调用与取整；浮层文案；容错）
- `crates/app/src/windows.rs`（`open_pin` 加 `transparent(true)`；窗口尺寸改由 `pin_zoom` 驱动）
- `crates/app/src/commands.rs`（新增 `pin_zoom(id, scale)`：查窗口 → `set_size` → 位置夹紧）
- `crates/app/src/lib.rs`（登记 `pin_zoom` 到 invoke handler）
- `frontend/locales/{zh-CN,en-US}.json`（`pinw.zoom`、`pinw.opacity`、`pinw.closed`）
- `docs/architecture.md`（§内置工具·截图 的钉图一节点补缩放的尺寸语义）
- `docs/help.zh-CN.md` / `docs/help.en-US.md`（钉图交互一行）
- `docs/roadmap.md`（无需改：钉图不在路线图的既有条目里）
- `docs/macos-parity-todo.md`（`transparent` + 阴影 + 尺寸同步在 mac 上需实测）
- `.agents/notes/implemented/feature/2026-12-16-pin-window-zoom-opacity.md`

## 验收标准

1. 钉一张 800×600 的截图后向上滚轮：图片变大且**完整可见**（不被裁），窗口跟着变大；
   向下滚轮变小，四周不出现黑底（窗口背景透明）。
2. 缩放到 4 倍时窗口超出显示器，左上角仍在工作区内；继续上滚无变化。
3. 缩放中反复上下滚，画面上显示的缩放比例与"实际可见图片尺寸"一致（不出现 0.1 累积漂移，
   如显示 1.0 却不是原尺寸）。
4. `Ctrl+滚轮` 能把钉图调淡到底下界面可见，松手保持；调到 0.2 后不再变淡。
5. `+` / `-` / `0` 与滚轮行为一致；`Ctrl+↑` / `Ctrl+↓` 与 `Ctrl+滚轮` 一致。
6. 关闭钉图后临时 png 被删除（沿用现有行为），再钉一张时缩放与透明度都回到默认。
7. 钉图窗口已关闭后触发的迟到的 `pin_zoom` 不产生任何可见错误。
8. 门禁：`cargo test -p efto-app`、`node --check frontend/pin.js`、`node scripts/check-i18n.js` 通过。

## 验证

| # | 验收标准 | 证据 |
| --- | --- | --- |
| 1–3 | 缩放与尺寸同步 | 单测 `pin_window_size_clamps_and_aligns` 通过（0.3/1.0/4.0、越界夹紧、0.1 对齐 1.26→1.3、极小图 ≥16×16）；**GUI 滚轮与窗口尺寸未真机手测** |
| 4 | 透明度 | **未实测（GUI）**：`Ctrl+滚轮`/`Ctrl+↑/↓` 改根元素 opacity 已实现 |
| 5 | 键盘等价 | **未实测（GUI）**：`+`/`-`/`0` 与滚轮等效已实现 |
| 6–7 | 生命周期与容错 | `validate_pin_scale` 单测通过（NaN/0/负值返回「缩放值非法」，1.5 合法）；`pin_zoom` 对已关闭窗口返回错误、临时 png 删除沿用原逻辑；**GUI 未手测** |
| 8 | 门禁 | `cargo test -p efto-app` 147 passed（全量 workspace 亦通过）；`node --check frontend/pin.js`、`node scripts/check-i18n.js` 通过 |

可脱离真机验证的部分：`pin_zoom` 的 scale 取整与夹紧（`[0.3,4]`、0.1 对齐）抽成 `efto-core` 或
`efto-app` 里的纯函数 `pin_window_size(w, h, scale) -> (u32, u32)`，单测覆盖 0.3 / 1.0 / 4.0 /
越界值 / 16px 下限；GUI 只验证"接得上"。

## 开放问题

| # | 问题 | 结论 | 理由 |
| --- | --- | --- | --- |
| 1 | 透明度用窗口 layered 还是 CSS opacity | CSS opacity（窗口 `transparent(true)`） | 跨平台一致、零 Win32 依赖；layered 窗口与 WebView2 子窗口合成的表现要真机试，成本高 |
| 2 | `transparent` + `shadow` 同时开启 | 两者都开，实测不行就退到只开 `transparent` | Windows 上透明窗口加阴影可能不出阴影；观感问题，不影响功能 |
| 3 | 缩放是否保持左上角 | 保持左上角 + 越界夹紧 | 拖到想放的位置后再缩放，位置不该跳走；以中心缩放会让人失去参照 |
| 4 | 缩放步长 | 0.1（沿用键盘现值） | 与现有代码一致，不引入两套手感 |
| 5 | 是否让小图也能放大到 4× | 是 | 截图里的细字（日志、参数）就是要放大看 |
