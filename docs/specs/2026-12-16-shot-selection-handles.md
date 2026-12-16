# 截图选区：八向缩放手柄 + 方向键微调

- **Date**: 2026-12-16
- **Status**: done
- **优先级**: P0
- **相关**: `frontend/screenshot.{html,js}`、`docs/architecture.md` §内置工具·选区改大小、
  `docs/specs/2026-12-16-shot-dirty-rect-redraw.md`
  （脏矩形需要 `resizeBox` / `unionRect` 这类几何纯函数，本 spec 是它的前置）

## 背景与问题

现在选区改大小只支持**右/下边框与右下角**：`frontend/screenshot.js:657-669` 的 `resizeEdgeAt`
只返回 `'e' | 's' | 'se'`，`docs/architecture.md:268-272` 把这个限制写成了既定行为
（"拖动只改宽高、原点不动（左/上边框不参与）"）。

两个实际麻烦：

1. **框选偏了要重来**。想往上/往左扩一点，左/上边框拖不动，只能重新框一遍；重框会丢掉已画好的标注
   （标注按选区裁剪显示，新选区的原点变了，标注就错位）。
2. **差一两个像素修不了**。键盘只处理 `Esc / Enter / Ctrl+Z / Ctrl+Y / Ctrl+S / 1-8`
   （`frontend/screenshot.js:849-874`），没有任何微调入口，只能靠鼠标抖。

## 目标与非目标

目标：

1. 选区支持 **8 个手柄**（4 角 + 4 边）缩放；拖左/上边会改原点，已提交标注按同一位移量整体平移。
2. **方向键微调**：方向键（含 `W A S D`）平移选区 1px，按住 `Shift` 为 10px 一步，夹紧在窗口内。
3. 这两项逻辑抽成**零依赖纯函数**（`frontend/screenshot-geom.js`），可用 Node 直跑断言，
   不依赖真机桌面。

非目标（本次不做）：

- 不做 `Shift` 约束正方形/45°（另见 `2026-12-16-shot-tools-line-number.md` 里直线工具自身的吸附）。
- 不做滚轮调笔触粗细（保持现有的「粗细」按钮三档切换）。
- 不做选区旋转（需要旋转矩阵与标注坐标系重建，另立需求）。
- 不做选区吸附到窗口/控件边界。
- 不改标注数据结构、不改合成与提交路径：标注仍是前端内存数组 + 一次性合成 PNG 交宿主。
  承载标注文档化的 `2026-12-16-shot-vector-annotation.md` 已判 rejected，本次不改那条链路。
- 不改长图的选区行为（长图选区固定，手柄/方向键都不参与）。
- 不做"拖动已画好的标注改位置/改端点"（依赖标注文档化，随已 rejected 的方案一起去掉）。

## 行为约定

1. **手柄命中**：8 个手柄各有一条以角或边中点为中心、半径 6 CSS px 的命中区
   （沿用 `RESIZE_GRIP = 6`，`frontend/screenshot.js:51`）；角优先于边。
   命中区与"选区内拖动整体移动"重叠时**先判手柄再判移动**（沿用现有 `pointerdown` 的顺序，
   `frontend/screenshot.js:709-719`）。
2. **伸缩语义**（`resizeBox(initial, handle, dx, dy)`）：
   - 拖右/下边只改 `w` / `h`（现有行为）。
   - 拖左边：`x` 与 `w` 同时变，右边界不动；拖上边同理（`y` / `h` 变，下边界不动）。
   - 四个角各改两个方向。
   - 越过对边时**翻转**（交换两侧边界）而不是塌成 0，翻转后继续跟手。
3. **夹紧**：任何方向都夹在覆盖层窗口内，宽高不小于 `MIN_SEL = 3`。
   翻转中的中间态也满足下限（不出现"越界瞬间变成 1px 再跳回"）。
4. **缩放时的标注**：左/上边（含两个含左或含上的角）拖动会改原点，已提交标注按原点位移量整体平移
   （复用 `shiftShape`，`frontend/screenshot.js:675-690`）。只改宽高时标注不平移、不缩放，
   仍按选区裁剪——与现有 `docs/architecture.md:271-272` 一致。
5. **方向键微调**：无激活标注工具且有选区时，方向键与 `W A S D` 平移选区 1px，`Shift` 同时按下为 10px。
   标注随选区平移（同第 4 条）。方向键在文本输入框打开时不生效
   （现有 `keydown` 顶部已有 `if (textInput.style.display === 'block') return;`，`:850`）。
6. **光标反馈**：8 个方向各自的 resize 光标（`nwse` / `nesw` / `ew` / `ns`），
   与现有 `edgeCursor`（`:671-673`）的三态扩展成八态。
7. **提示文案**：`#hint` 与帮助文档写清"拖四个边、四个角改大小；方向键微调 1 像素（Shift 10 像素）"。
   文案走词典（见 `2026-12-16-shot-overlay-i18n.md`）。

## 边界与失败态

| 场景 | 表现 |
| --- | --- |
| 拖动左边界越过右边界 | 翻转成新方向继续跟手，不塌成 0 |
| 拖到窗口外 | 夹在窗口内，宽高不小于 3px |
| 方向键把选区顶到屏幕边缘 | 停在边缘；继续按无效果，不越界 |
| 选区小于 3px 时按方向键 | 照常平移（不因过小而失效） |
| 激活了标注工具 | 手柄与方向键都不参与（指针在选区内就是画标注），与现状一致 |
| 文本输入框打开时按方向键 | 由输入框消费（移动光标），不移动选区 |
| 长图模式 | 选区固定；手柄、方向键都不参与 |
| 多屏混合缩放（macOS 每屏一个覆盖层） | 微调与缩放以本窗 CSS 像素为单位，跨屏边界仍夹在本窗口内 |

## 涉及文件

- `frontend/screenshot-geom.js`（新增：`hitHandle(rect, x, y, grip)` → `'nw'|'n'|…|null`、
  `resizeBox(rect, handle, dx, dy, bounds)`、`nudge(rect, dx, dy, bounds)`；
  零依赖、同时导出浏览器全局与 `module.exports`，沿用 `lib/fmt-*.js` 的双导出约定）
- `frontend/screenshot.js`（`resizeEdgeAt` / `edgeCursor` 换 8 态；`pointermove` 分支按 handle 走；
  `keydown` 加方向键与 `W A S D`；引用 `screenshot-geom.js`）
- `frontend/screenshot.html`（引 `<script src="screenshot-geom.js">`；提示文案补一句）
- `frontend/locales/{zh-CN,en-US}.json`（`shot.hint` 改写）
- `scripts/check-shot-geom.js`（新增：`scripts/check-*.js` 家族的 Node 直跑断言，
  覆盖 8 方向 / 翻转 / 夹紧 / 微调 4 组）
- `scripts/verify.ps1`（把 `check-shot-geom.js` 加进前端守卫那一段，紧跟 `check-frontend.js`）
- `docs/architecture.md`（§选区改大小 改写为 8 手势，补方向键微调）
- `docs/help.zh-CN.md` / `docs/help.en-US.md`（截图条目补这几条）
- `docs/macos-parity-todo.md`（同一份前端，登记待 mac 手测多屏/Retina 下的翻转与夹紧）
- `.agents/notes/implemented/feature/2026-12-16-shot-selection-handles.md`

## 验收标准

1. 选区出现后，四个边与四个角都能拖动改大小；光标在各方向显示对应的 resize 形状。
2. 拖左/上边（或含左/含上的角）时选区向该方向长大，且**标注随之平移**，不出现错位。
3. 拖动左边界越过右边界时选区翻转，不消失；松手后选区可用（能复制、能继续改）。
4. 无激活工具时方向键平移 1px、`Shift` + 方向键 10px、`W A S D` 等效；顶到屏幕边缘时停住。
5. 激活标注工具后，指针落在选区内仍是画标注（不误触发手柄或移动）。
6. 长图模式下选区不响应手柄与方向键。
7. `node scripts/check-shot-geom.js` 全部通过（8 方向、翻转、夹紧、微调）。
8. 门禁：`node --check frontend/screenshot.js`、`node --check frontend/screenshot-geom.js`、
   `node scripts/check-frontend.js`、`node scripts/check-i18n.js` 通过。

## 验证

| # | 验收标准 | 证据 |
| --- | --- | --- |
| 1–6 | 交互行为 | **未实测（GUI）**：8 手柄绘制/光标/翻转/方向键/工具占用/长图禁用的前端分支已实现，但无真机桌面自动化，未做手测截图 |
| 7 | 几何纯函数单测 | `node scripts/check-shot-geom.js` 8 组通过，含：8 个手柄命中且角优先、8 方向缩放语义、越过对边翻转且不塌成 0（宽高全程 ≥ MIN_SEL）、夹紧在窗口内且最小 3px、方向键/WASD 微调与边界停住 |
| 8 | 静态门禁 | `node --check frontend/screenshot.js`、`node --check frontend/screenshot-geom.js`、`node scripts/check-frontend.js`、`node scripts/check-i18n.js`（615 keys）通过 |

交互部分没有可脱离真机桌面的自动化通道（`docs/verification.md:552-558` 已记录同类限制），
所以把可判定的部分（几何计算）压到纯函数单测里，GUI 只验证"接得上"。

## 开放问题

| # | 问题 | 结论 | 理由 |
| --- | --- | --- | --- |
| 1 | 手柄翻转还是禁止越过对边 | 翻转 | "框小了想往反方向拉"不该逼用户松手重框；sniplite 同样翻转 |
| 2 | 拖左/上边时标注是否平移 | 平移 | 原点变了而标注不动会整体错位；只改宽高时不动，与现状一致 |
| 3 | 几何逻辑放哪 | 新文件 `frontend/screenshot-geom.js` 纯函数 | 让 8 方向/翻转/夹紧/微调可 Node 直测，不必依赖真机桌面 |
| 4 | 方向键是否与标注工具抢占 | 有激活工具时不抢 | 否则画标注时按方向键会莫名移动选区 |
| 5 | 是否顺带做 Shift 约束与滚轮调笔触 | 本次不做 | 不在这次点名范围内；直线工具的 45° 吸附随该工具一并做 |
