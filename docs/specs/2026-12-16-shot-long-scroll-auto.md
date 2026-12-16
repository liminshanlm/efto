# 长截图：自动滚动 + 滚动失败反馈

- **Date**: 2026-12-16
- **Status**: done
- **优先级**: P1
- **相关**: `crates/app/src/commands.rs`（`screenshot_long_start` / `run_long_capture`）、
  `crates/app/src/screenshot.rs`（`scroll_delta`）、`frontend/screenshot.js`（长图态）、
  `docs/specs/2026-12-16-shot-output-settings.md`

## 背景与问题

现在长截图的完整流程是：框选 → 点「长图」→ 覆盖层藏掉底图、鼠标穿透 → **用户自己去拖滚动条** →
停止滚动 2.5 秒后自动收尾（`docs/architecture.md:273-283`，代码
`crates/app/src/commands.rs:1280-1351`）。

三个问题：

1. **要用户手动滚**。这是长截图最没价值的一部分劳动，而且手动滚动的速度与节奏恰恰是拼接最容易出错的
   因素——`scroll_delta` 只在上方 1/5 处取 48 行横带做 SAD 匹配（`crates/app/src/screenshot.rs:626-676`），
   滚快了就漏行、滚慢了白等，`docs/architecture.md:283` 明确写了限制"滚动快于约 0.75 屏/180ms 时可能漏行"。
2. **失败没有任何反馈**。以下情况用户全程看不到提示，只能等超时：
   - 一直没滚动 → 30 秒后 `NEVER_SCROLL_END_MS` 到期，通知"没有检测到滚动，未生成图片"（`commands.rs:1370-1377`）；
   - 滚太快导致匹配失败 → 每一帧都 `scroll_delta` 返回 `None`，同样什么都不发生；
   - 到尺寸上限 → 只在 `tracing::info!` 里记一句（`commands.rs:1337-1340`），用户不知道图被截断了。
3. **没有"到顶/到底"的识别**。页面到底后继续滚，`scroll_delta` 会返回 `d = 0`，看起来像"没滚动"，
   于是要白等 2.5 秒空闲判据才收尾。

## 目标与非目标

目标：

1. **自动滚动**：点「长图」后默认进入自动滚动模式——由宿主按固定步长向目标窗口发送滚轮事件，
   每步之后等一帧再拼接；选区右下角的独立控制条提供「暂停/继续」与「切换为手动滚动」两个入口。
2. **失败可诊断**：把长图会话的实时状态暴露给覆盖层（`running / rows / state / message`），
   覆盖层把状态显示在选区旁边：`正在自动滚动`、`请等待页面刷新`、`滚得太快了，往回滚一点`、
   `已经到最大长度`、`请手动滚动`。
3. **自动收尾判据明确**：连续 6 步没有新增行（约 1.1 秒）→ 判定到底/无法继续 → 收尾并保存；
   滚动失败但用户仍想继续时，可切手动模式继续拼。
4. **拼接更抗快滚**：自动滚动模式下步长固定（默认 0.5 屏），从根本上避开"滚太快漏行"；
   手动模式下把 `scroll_delta` 的重叠带从 48 行加宽到 96 行，并允许"往回滚一点"后重新接上
   （现在往回滚会把 `d` 算成负数被 `d > 0 && d < height` 挡掉，`commands.rs:1325`）。

非目标（本次不做）：

- 不做"录屏式长截图"（一边滚一边编码成视频）。
- 不做跨滚动容器的智能识别（不判断"哪块区域在滚"，只按用户框的选区抓帧）。
- 不做长图带标注：标注只存活在覆盖层内存里、以成品 PNG 交回宿主
  （`frontend/screenshot.js:456-499`），长图结果在宿主侧拼接，拿不到标注。
  承载该能力的矢量标注方案（`2026-12-16-shot-vector-annotation.md`）已判 **rejected**，
  所以"有标注就拒绝进入长图"这段判断（`frontend/screenshot.js:507-510`）**保持原样**。
- 不做长图的 OCR 直出（P2 的 OCR 插件走自身链路）。
- 不改长图的保存路径逻辑本身（目录/格式/命名交给 `2026-12-16-shot-output-settings.md`）。
- 不解决吸顶/吸底内容重复或缺失（需要滚动容器的 DOM 级信息，浏览器外拿不到）。

## 行为约定

1. **进入长图**：点「长图」后先做与现在相同的前置检查（有标注则拒绝、选区有效），
   然后请求 `screenshot_long_start`。默认 `mode = "auto"`。
2. **自动滚动实现（两端）**：宿主后台线程按 `step`（默认选区高度的 50%，夹到 40–400 物理像素）向
   **目标窗口**发送滚轮事件，发到选区中心点；每步之后 `sleep(260ms)` 再抓帧。
   - **Windows**：`SendInput` 注入 `WM_MOUSEWHEEL`（`Win32_UI_Input_KeyboardAndMouse` 已在依赖里）。
   - **macOS**：`CGEvent::new_scroll_wheel_event2` + `CGEventPost` 投递到会话事件流
     （`objc2-core-graphics` 已含该 API，实测符号存在；需「辅助功能」授权）。
   - 目标窗口 = 选区中心点所在的外部窗口（复用控件识别的平台后端：
     Windows `WindowFromPoint`、macOS `CGWindowListCopyWindowInfo`，
     见 `2026-12-16-shot-window-control-detect.md`）；拿不到目标窗口时**不静默**：
     直接转手动模式并提示"请手动滚动"。
   - macOS 未授予辅助功能时自动滚动不可用：**进入长图即直接进手动模式**并提示原因，
     不尝试注入、不反复弹授权。
3. **状态机**（`LongState`）：`Scrolling` / `Waiting` / `TooFast` / `MaxLength` / `Manual` / `Done`。
   - 有新增行 → `Scrolling`（并刷新 idle 计时）。
   - 连续 2 步无新增行且未到底 → `Waiting`（提示"请等待页面刷新"）。
   - `scroll_delta` 连续 2 次返回 `None`（匹配失败）→ `TooFast`，**自动把步长减半**并重试一次；
     仍失败 → `Manual` + 提示"滚得太快了，往回滚一点"。
   - 达到 `MAX_PIXELS` → `MaxLength`，立即收尾并保存已拼部分，通知里写明"已达长度上限"。
   - 连续 6 步无新增 → `Done`，收尾。
4. **暂停/继续**：控制条按钮与 `Space` 键切换 `Paused`；暂停期间不发送滚轮、不抓帧，已拼内容保留。
   Esc 仍是取消（不保存）。
5. **切换手动**：控制条按钮切到 `Manual`——停止自动发送滚轮，恢复"停止滚动 2.5 秒后收尾"的现有语义，
   同时把 `scroll_delta` 换成加宽的 96 行重叠带。切换是单向的（手动→自动需要重新开始长图）。
6. **往回滚**：手动模式下 `scroll_delta` 允许"上一帧内容在当前帧下方"（`next[y] ≈ prev[y - d]`）。
   检测到往回滚时：如果回滚量 ≤ 已拼行数，丢掉结果末尾的对应行并继续（不重复拼）；
   回滚量更大则保持 `TooFast` 并提示（说明用户已经离开了拼接锚点）。
7. **状态暴露**：`screenshot_long_status` 返回值从 `{running, rows}` 扩为
   `{running, rows, state, message, can_pause, can_manual}`。`message` 是已本地化的短语键，
   由前端 `tf` 展开（见 `2026-12-16-shot-overlay-i18n.md`）；`rows` 语义不变。
8. **收尾通知**：所有退出路径都要有通知，文案里必带：尺寸、真实落盘路径、
   以及退出原因（到底 / 到达上限 / 手动结束 / 匹配失败 / 无滚动）。取消单独通知"已取消"。
9. **时长上限**：硬上限由 90 秒改为"90 秒或 300 步，取先到者"（自动模式下 300 步已远超正常页面长度）。

## 边界与失败态

| 场景 | 表现 |
| --- | --- |
| 选区内没有可滚动的窗口（桌面、纯图片） | 走 `Waiting` → 6 步后 `Done`，通知"未检测到可滚动内容" |
| 目标窗口在自动滚动中途关闭 | 发送滚轮失败 3 次 → 转 `Manual` 并提示 |
| 页面到底 | 连续 6 步无新增 → `Done`，保存已拼内容 |
| 页面加载慢（骨架屏/懒加载） | 连续 2 步无新增 → `Waiting` 提示；出现新增即回到 `Scrolling` |
| 滚太快匹配失败 | `TooFast` → 步长减半重试 → 仍失败转 `Manual` 并提示往回滚 |
| 用户手动往回滚 | 丢掉末尾对应行后继续拼；回滚超出已拼长度则保持提示 |
| 达到 `MAX_PIXELS`（3000 万像素） | `MaxLength` 立即收尾，通知写明"已达长度上限"，已拼内容照常保存 |
| 用户按 Esc | 取消，不保存，通知"已取消" |
| 用户切手动后一直没滚 | 沿用 30 秒无滚动上限 → `Done`，通知"未检测到滚动" |
| 覆盖层被系统关闭（webview 崩溃） | 会话标记失效，后台线程在下一步退出并保存已拼内容 |
| macOS 未授予辅助功能 | 进入长图直接进 `Manual`，提示"自动滚动需要辅助功能权限"；手动滚动照常可用 |

## 涉及文件

- `crates/app/src/commands.rs`（`LongStatus` 扩字段；`run_long_capture` 重构为状态机；
  自动滚动发送；步长自适应；往回滚处理；所有退出路径的通知文案）
- `crates/app/src/scroll.rs`（新增：滚轮注入的平台后端——Windows `SendInput` / macOS `CGEvent`；
  目标窗口定位；失败计数与降级）
- `crates/app/src/ax.rs`（macOS：窗口定位复用并扩展 `window_bounds()`；补 `CGEventPost` 相关访问）
- `crates/app/src/screenshot.rs`（`scroll_delta` 增加"重叠带高度"参数与"允许反向"参数；补单测）
- `frontend/screenshot.js` / `long-controls.html` + `long-controls.js`（长图态：覆盖层被鼠标穿透，
  按钮放进独立的 308×44 控制条窗口——暂停/继续、切手动按钮，`pollLong` / 控制条轮询消费新字段；
  `Space`/`Esc` 临时热键在宿主绑定）、`crates/app/src/windows.rs`（`open_long_controls` /
  `close_long_controls`）
- `frontend/locales/{zh-CN,en-US}.json`（6 条长图状态文案 + 2 个按钮）
- `docs/architecture.md`（§长截图 重写：自动滚动、状态机、失败反馈、往回滚）
- `docs/help.zh-CN.md` / `docs/help.en-US.md`（长图条目补自动滚动与暂停/手动切换）
- `docs/roadmap.md`（P2「截图增强」里"滚动长截图（用户手动滚动、相邻帧拼接）"改为自动滚动）
- `docs/verification.md`（新增一节：状态机各分支的单测证据 + 真机长图实测记录）
- `docs/macos-parity-todo.md`（登记为"已同步（代码侧）"：滚轮注入走 `CGEvent`、窗口定位走
  `CGWindowListCopyWindowInfo`，附 mac 真机验证清单）
- `.agents/notes/implemented/feature/2026-12-16-shot-long-scroll-auto.md`

## 验收标准

1. 框选一个长网页（含滚动容器）后点「长图」：**不需要手动滚**，覆盖层边框随时间向下延伸，
   状态显示"正在自动滚动"；到底后自动收尾，通知给出尺寸与落盘路径。
2. 自动滚动模式下按 `Space` 暂停：滚轮停止、`rows` 不再增长；再按继续恢复。
   Esc 仍是取消（不保存）。
3. 点「切换为手动滚动」后：滚轮不再由 efto 发送，提示变"请手动滚动"；手动滚仍能拼接。
4. 把选区选在一块纯图片区域：约 6 步后收尾，通知"未检测到可滚动内容"，不产出空图。
5. 主动快速拖动滚动条（手动模式）触发匹配失败：状态显示"滚得太快了，往回滚一点"；
   往回滚一点后能继续拼接，且结果里没有重复行。
6. 构造一个超长页面让已拼内容达到 `MAX_PIXELS`：立即收尾，通知写明"已达长度上限"，
   文件里是已拼到的内容而不是空图。
7. 所有退出路径（到底 / 上限 / 手动结束 / 匹配失败 / 无滚动 / 取消）各自产出正确通知文案。
8. `scroll_delta` 新参数的单测：96 行带在 2 行位移下仍命中；允许反向时返回方向信息；
   带高参数越界时夹紧。
9. 门禁：`cargo test -p efto-app`、`node --check frontend/screenshot.js`、
   `node scripts/check-frontend.js`、`node scripts/check-i18n.js` 通过；macOS 侧 `cargo build` 通过。
10. **macOS**：同一组 1–3 在 mac 上成立（需授予辅助功能）；未授权时进入长图直接进手动模式并提示原因，
   不尝试注入、不反复弹授权。

## 验证

| # | 验收标准 | 证据 |
| --- | --- | --- |
| 1 | 自动滚动到底并保存 | **未实测（GUI）**：自动滚动主循环 `run_long_capture` 已实现（`scroll_down` + 260ms 等待 + 抓帧拼接 + `LongEnd::ReachedEnd` 收尾保存），但无真机桌面自动化，长网页端到端与结果图未执行 |
| 2 | 暂停/继续/取消 | **部分证据**：状态机单测 `long_plan_manual_reverse_and_pause` 覆盖暂停/继续；`screenshot_cancel` 触发 `request_stop`；`Space` 临时热键绑定与 GUI 行为未实测 |
| 3 | 切手动 | 状态机单测 `long_plan_auto_transitions` / `long_plan_manual_reverse_and_pause` 覆盖转手动；控制条 `long-controls.js` 调 `screenshot_long_manual`；GUI 未实测 |
| 4 | 无滚动内容 | 状态机单测 `long_plan_auto_transitions` 覆盖连续无新增→`Done`（`ReachedEnd`），`run_long_capture` 对 `extra_rows==0` 走「未检测到可滚动内容」通知；GUI 未实测 |
| 5 | 快速滚动与回滚 | `scroll_delta_wider_band_matches_small_shift`（96 行带命中 2 行位移）、`scroll_delta_allows_reverse_direction`（反向方向）、`scroll_delta_clamps_band_height`（带高夹紧）、`long_plan_too_fast_halves_then_manual`（失败减半重试→转手动）、`long_plan_manual_reverse_and_pause`（手动回滚截断）；GUI 目视未实测 |
| 6 | 到达上限 | 状态机单测 `long_plan_auto_transitions` 含 `on_max_pixels` → `MaxLength`；`run_long_capture` 超 `MAX_PIXELS` 收尾并通知「已达长度上限」；GUI 超长页面未实测 |
| 7 | 六条通知文案 | 代码已逐路径实现（取消/无滚动/未检测到可滚动内容/没有检测到滚动/保存原因含到底·上限·手动·时间步数）+ 中英词典键一致（`check-i18n.js` 615 keys）；逐条真机截图未执行 |
| 8 | `scroll_delta` 单测 | `cargo test -p efto-app`：147 passed / 0 failed / 1 ignored，含 `screenshot::tests::scroll_delta_*` 6 项与 `long_plan_*` 4 项；日志 `target/cargo-test-app.log` |
| 9 | 门禁 | `cargo test -p efto-app` 147 passed；`node --check frontend/screenshot.js frontend/long-controls.js ...`、`node scripts/check-frontend.js`、`node scripts/check-i18n.js`（615 keys）、`node scripts/check-shot-geom.js`（8 组）均通过；**macOS `cargo build` 未执行**（本机 Windows，须在 mac 补） |
| 10 | macOS 自动滚动与未授权降级 | **未验证**：代码侧 `scroll.rs` mac 分支（`CGEvent` 像素滚动 + `CGWarpMouseCursorPosition`）与 `init_long_plan` 未授权返回 `LongPlan::manual(MSG_PERMISSION)` 已写，但未在 mac 编译与真机手测；清单见 `docs/macos-parity-todo.md` |

状态机的主体（`Scrolling/Waiting/TooFast/MaxLength/Manual/Done` 的迁移与步长自适应）
抽成**平台无关**的纯结构 `LongPlan`：输入"本次是否有新增行 / 是否匹配失败 / 已拼像素 / 步数"，
输出"下一步动作（发送滚轮 / 减半步长 / 转手动 / 收尾 / 继续）"。这样六条分支都能在 `cargo test` 里覆盖，
两端共用同一份状态机，真机只验证"滚轮真的让页面滚了"。

## 开放问题

| # | 问题 | 结论 | 理由 |
| --- | --- | --- | --- |
| 1 | 默认自动还是手动 | 自动 | 手动滚动是长截图里最没价值的劳动，且是拼接失败的主因 |
| 2 | 自动滚动步长 | 选区高度的 50%，夹 40–400px | 小于 `scroll_delta` 的检测能力上限，又不会让页面滚太多次 |
| 3 | 步间等待 | 260ms | 现有抓帧间隔 180ms；给页面重绘留余量，且仍快于人工 |
| 4 | 失败时自动转手动还是直接结束 | 先半步长重试，仍失败转手动并提示 | 直接结束会让用户白框一次；转手动保留成果 |
| 5 | 往回滚怎么处理 | 丢掉末尾对应行继续 | 不丢会重复，整段作废代价太大 |
| 6 | 是否允许切回自动 | 不允许 | 状态机单向更不容易出隐藏 bug；重开一次长图成本很低 |
| 7 | 硬上限 | 90 秒或 300 步 | 自动模式下 300 步已远超正常页面；防遗忘结束 |
| 8 | 两端是否都做 | **都做**（用户已定） | 同一功能两端行为需一致；macOS 侧 API 已在现有依赖里（`objc2-core-graphics` 的 CGEvent、`ax.rs` 的 CGWindow），不新增 crate |
| 9 | macOS 未授权怎么办 | 进长图即转手动并提示 | 注入需要辅助功能权限；拒绝后反复弹授权是骚扰，且手动仍可用 |
