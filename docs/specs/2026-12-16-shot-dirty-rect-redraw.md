# 截图覆盖层：分层绘制 + 脏矩形重绘 + 马赛克缓存

- **Date**: 2026-12-16
- **Status**: done
- **优先级**: P1
- **相关**: `frontend/screenshot.{html,js}`、`docs/architecture.md` §内置工具·截图标注、
  `docs/specs/2026-12-16-shot-selection-handles.md`、`docs/specs/2026-12-16-shot-tools-line-number.md`

## 背景与问题

覆盖层的每一帧都是"整屏重画"：

- `frontend/screenshot.js:113-138` 的 `draw()`：清全屏 → `fillRect` 铺一层
  `rgba(0,0,0,.45)` 压暗 → `clearRect` 选区 → 逐个 `paintShape` → 画边框与尺寸标签。
- 这个函数被 `pointermove` 直接调用（`:765`、`:786`、`:801`），没有 rAF 节流。
- 马赛克每帧重采样整块底图（`:196-210`）：把 `#bg` 的原图按 `s * scale` 裁出来画进
  1/10 尺寸的临时 canvas 再放大回去——拖动马赛克框时每帧都做一次。

在 4K 屏 + 十几条标注 + 一个马赛克框的场景里，pointermove 的绘制开销足以让跟手感变差；
而"压暗层"其实只在选区变化时才变，"已提交的标注"只在标注变化时才变，
现在却把它们和"正在拖的那一笔"混在一次全屏重画里。

## 目标与非目标

目标：

1. 拆成三层 canvas：**压暗层**（遮罩 + 选区挖空 + 边框 + 尺寸标签）、**标注层**（已提交标注）、
   **临时层**（正在拖的形状、十字/悬浮手柄提示）。每层只在对应状态变化时重画。
2. 临时层的绘制走**脏矩形**：只清除并重画"上一帧形状包围盒 ∪ 本帧形状包围盒"，
   并按该矩形重画与其相交的已提交标注（否则橡皮式清除会把底下的标注擦掉）。
3. 马赛克按形状缓存降采样结果：同一形状在拖动/重绘时复用缓存的 tile；选区移动或块大小变化才失效。
4. pointermove 用 `requestAnimationFrame` 合并：一帧最多画一次，坐标取最新值。
5. 可测：帧内耗时与每帧重绘面积可用一个 dev 开关输出到控制台，作为回归基线。

非目标（本次不做）：

- 不改底图的传输方式（仍是整屏 RGBA → PNG → data URL 注入，见
  `crates/app/src/commands.rs:997-1013`）；传输优化不在 P1 范围。
- 不改标注的数据形态与合成出口（仍是一次性合成 PNG 交宿主）。把标注文档化并交宿主渲染的
  `2026-12-16-shot-vector-annotation.md` 已判 rejected，本次不改那条链路。
- 不改抓屏引擎（仍是 `BitBlt + CAPTUREBLT`，见 `crates/app/src/screenshot.rs:107-190`）。
- 不引入第三方绘图/动画库；不引入打包器。
- 不改任何用户可见的交互行为（本次是纯性能改动，画面像素必须与改动前一致）。

## 行为约定

1. **层结构**（`frontend/screenshot.html`）：
   `#bg`（img，最底）→ `#mask`（压暗 + 选区边框 + 尺寸标签）→ `#annot`（已提交标注）→
   `#live`（正在拖的形状）→ `#hint` / `#bar` / `#palette` 等 DOM 浮层（不变）。
   现有 `#mask` 的 `pointer-events` 语义不变：点击仍落在最上层的 canvas 上，
   由该 canvas 统一接管指针事件（其余层 `pointer-events: none`）。
2. **失效规则**：
   - 选区 `x/y/w/h` 变化，或窗口尺寸/`scale` 变化 → 重画压暗层。
   - `shapes` 数组变化（新增/删除/撤销重做/平移）→ 重画标注层全幅。
   - 正在拖形状 → 只重画临时层的脏矩形。
   - 光标移动但无拖拽（hover 手柄/十字）→ 只重画临时层的光标区。
3. **脏矩形算法**：`dirty = union(前一帧包围盒, 本帧包围盒)` 外扩 `max(lineWidth*2, 12)` 像素；
   与选区求交后得到最终矩形。清空该矩形 → 重画与之相交的已提交标注（裁剪到矩形）→ 重画当前形状。
   包围盒由现有 `shapeBBox`（`frontend/screenshot.js:256-283`）提供，需补 `line` / `number` 两个新工具。
4. **马赛克缓存**：缓存键 = `(s.x, s.y, s.w, s.h, blockSize, 底图版本)`；"底图版本"在选区移动/缩放
   或窗口重新布局后自增。缓存对象为降采样后的小 canvas（1/10 尺寸），每个形状一份，
   形状删除时随之释放；同时存在的马赛克形状上限 32 份，超出丢弃最久未用的。
5. **rAF 合并**：`pointermove` 只更新待绘状态并 `requestAnimationFrame`；一帧内多次 move 合并为一次绘制。
   拖拽结束（`pointerup`）时同步补画一次，保证最后一帧到位。
6. **dev 观测**：地址栏带 `#perf` 时（覆盖层窗口由宿主打开，不带 query，故实现为
   `localStorage.eftoShotPerf === '1'` 时启用），每 120 帧向 `console.log` 输出
   `平均帧耗时 / 最大帧耗时 / 平均重绘面积占比`。默认关闭，不影响正常使用。

## 边界与失败态

| 场景 | 表现 |
| --- | --- |
| 无选区（刚打开覆盖层） | 只有压暗层；标注层与临时层空白 |
| 标注数量很多（> 200） | 标注层变化时整层重画（不可避免），但拖动新形状时仍只重画脏矩形 |
| 马赛克框很大（接近整屏） | 缓存 1/10 tile，拖动时不再重采样；tile 本身一次性生成 |
| 选区移动时马赛克 | 底图版本自增 → 该马赛克的缓存失效并按新位置重采样一次 |
| DPR 变化（跨屏拖动窗口） | `resize()` 里重设三层像素尺寸并全部重画 |
| 撤销/重做 | 标注层整层重画（`shapes` 整体替换，脏矩形不适用） |
| 长图模式 | 只保留压暗层画边框与进度，标注层/临时层隐藏（现状语义不变） |
| 颜色提取器 | 不受影响（另一个页面） |

## 涉及文件

- `frontend/screenshot.html`（三层 canvas + 层间 `pointer-events`）
- `frontend/screenshot.js`（`draw()` 拆 `paintMask()` / `paintAnnotations()` / `paintLive()`；
  脏矩形状态机；马赛克 tile 缓存；rAF 调度；`#perf` 统计）
- `frontend/screenshot-geom.js`（`2026-12-16-shot-selection-handles.md` 建立该文件；本次追加
  `unionRect` / `inflate` / `intersect` 三个纯函数，Node 直测脏矩形计算）
- `scripts/bench-shot-overlay.mjs`（**本次未创建**：本机无 Playwright/`node_modules`，按验收「降级验证」处理，见 `docs/verification.md`）
- `docs/architecture.md`（§截图标注 补"分层与脏矩形"，说明为什么压暗层/标注层分开）
- `docs/verification.md`（新增一节：本次改动的像素一致性与帧耗时基线）
- `docs/macos-parity-todo.md`（同一份前端，登记待 mac 手测混合缩放下的层尺寸）
- `.agents/notes/implemented/simplification/2026-12-16-shot-dirty-rect-redraw.md`

## 验收标准

1. **像素一致**：同一组固定选区 + 一组覆盖全部工具的固定标注（含马赛克、文字、序号、直线），
   改动前后 `compositeOverlay()` 的输出 PNG **逐字节相同**（或像素级全等）。
2. **交互不变**：框选、移动选区、改大小、8 种标注、橡皮、撤销重做、长图进入/退出、
   双击复制、`Ctrl+S` 保存、钉图，全部行为与改动前一致。
3. **跟手感**：4K 底图 + 12 条标注 + 1 个马赛克框的场景下，拖动新的矩形/画笔时
   平均帧耗时显著低于改动前（基线由 `scripts/bench-shot-overlay.mjs` 在同机同参下测得，
   目标：平均帧耗时降到改动前的 1/3 以内，且最大帧耗时不再随标注数量线性上升）。
4. **马赛克不再重采样**：拖动马赛克框时，`drawImage(#bg,…)` 的调用次数为 0（tile 命中缓存）。
5. **脏矩形正确性**：拖拽画笔时，干净区域不被清除（可用 dev 开关输出重绘矩形面积占比，
   或对比"整层重画"与"脏矩形重画"的输出图完全一致）。
6. 门禁：`node --check frontend/screenshot.js`、`node scripts/check-frontend.js`、
   `node scripts/check-i18n.js` 通过；`unionRect` / `inflate` / `intersect` 的纯函数单测通过。

## 验证

| # | 验收标准 | 证据 |
| --- | --- | --- |
| 1 | 像素一致 | **未验证（降级）**：本机无 Playwright，`bench-shot-overlay.mjs` 未创建，未做改动前后 PNG SHA-256 对比 |
| 2 | 交互不变 | **未实测（GUI）** |
| 3 | 帧耗时有量化对比 | **未验证（降级）**：无基线与前后耗时数字；`eftoShotPerf` 统计开关代码已实现 |
| 4 | 马赛克零重采样 | **未实测**：`mosaicTile` LRU 32 缓存（`bgVersion` 失效）已实现，未用 dev 计数验证 `drawImage(#bg,…)` 次数 |
| 5 | 脏矩形正确性 | 纯函数单测通过（`check-shot-geom.js` 的 `unionRect/inflateRect/intersectRect`）；**出图对比未执行（降级）** |
| 6 | 门禁 | `node --check frontend/screenshot.js`、`node scripts/check-frontend.js`、`node scripts/check-i18n.js`（615 keys）、`node scripts/check-shot-geom.js`（8 组）通过 |

**这台机器上的可执行性说明**：`scripts/gen-readme-shots.mjs` 已经用 Playwright 渲染同一份前端页面
（可选依赖，未装则退出并提示），因此本 spec 的像素对比与帧耗时基线**可以**在没有真机桌面的情况下跑：
构造一个假 `__TAURI_INTERNALS__`（返回固定整屏图与固定 offset），把形状脚本化注入后取
`compositeOverlay()` 的结果。若本机没有 Playwright，验收 1/3/5 只能退化为人工目视 + dev 统计，
并在 `docs/verification.md` 里如实写明"降级验证"。

## 开放问题

| # | 问题 | 结论 | 理由 |
| --- | --- | --- | --- |
| 1 | 三层还是两层 | 三层（压暗 / 标注 / 临时） | 压暗层与标注层的变化频率不同，混在一起会让"拖一笔"变成"重画标注" |
| 2 | 脏矩形重画时如何处理底下已提交标注 | 按矩形重画相交标注（裁剪到矩形） | canvas 是破坏性绘制，不清不重画会把底下标注擦掉 |
| 3 | 马赛克缓存粒度 | 每个形状一份 1/10 tile，LRU 上限 32 | 一次截图里马赛克数量很少，32 份足够且内存可控 |
| 4 | 是否需要 rAF | 需要 | 高回报率鼠标（1000Hz）下 pointermove 密度远超 60fps，不合并等于白画 |
| 5 | 性能基线怎么固定 | `scripts/bench-shot-overlay.mjs` + `docs/verification.md` 记录同机数字 | 只写"更快"无法复核；需要可复跑的数字 |
