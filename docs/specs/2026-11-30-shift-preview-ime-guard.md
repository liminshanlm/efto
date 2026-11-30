# Shift 预览避开输入法切换

- **Date**: 2026-11-30
- **Status**: done
- **优先级**: P1
- **相关**: `docs/verification.md`（Shift 预览三处根因）、`docs/help.zh-CN.md` §5、`docs/macos-parity-todo.md`

## 背景与问题

Shift 预览在 2026-11-23 的三次修复里确立了「轻点 Shift 也是一次开关」的语义
（见 `docs/verification.md` 的「第三处根因」）。但微软拼音 / 微软五笔等输入法正是用
**轻点 Shift 切换中英文**，于是「打字过程中」和「刚打完字」按 Shift 切语言时必然弹出
预览窗口：输入法切换命中轻点分支，前端没有任何输入法状态可判，无法区分两种意图。

用户实际感受是「搜索框里打着字，Shift 一切输入法就跳出预览」，属于稳定复现，不是偶发。

## 目标与非目标

目标：

1. 在输入法活跃期（组合中，或刚发生输入的一小段时间内）按 Shift 只当输入法切换，
   不弹预览、不关预览、不计入开关状态。
2. 输入活跃期之外，Shift 预览的现有行为完全不变：轻点开/关、按住 180ms 打开、
   Shift+字母 与 Shift+方向键 不误弹、预览页 Shift 关闭。

非目标（本次不做）：

- 不读 Windows IME 转换状态（IMM32 / TSF），不做「中文态禁用预览」的精确判定（见开放问题 3）。
- 不改触发键，不加设置开关。
- 不改宿主 Rust 侧的 `preview_toggle` / `PREVIEW_HELD` 逻辑。

## 行为约定

1. **输入活跃期**定义：满足任一条即视为活跃——
   (a) 输入法组合进行中：`compositionstart` 之后到 `compositionend` 之前，
   或 keydown 的 `isComposing` 为真 / `keyCode === 229`；
   (b) 距最近一次 `input` 或 `compositionend` 不超过 **700ms**。
2. 活跃期内按下 Shift：清掉按住计时器、置 `previewSuppressed`、不调用任何 `preview_*` 命令；
   本次按住期间即便继续按住到延迟也不弹。
3. 活跃期内按下 Shift 时不改变预览窗口的既有状态：已经开着的预览不会被关掉，也不会刷新成当前条目。
4. 活跃期外按下 Shift：完全走现有状态机（轻点切换 / 按住打开 / 组合键抑制），行为零变化。
5. Shift 的 keyup 识别加 `keyCode === 16` 兜底：组合过程中部分 keyup 的 `key` 会被改写成
   `Process`，仅按 `e.key === 'Shift'` 判断会让按住态卡住。
6. `main:show`（窗口重新唤出）时一并清掉输入活跃期状态，与现有 Shift 状态复位同批处理。
7. 活跃期抑制是静默的：不 toast、不改状态栏文案，用户再按一次即可预览。

## 边界与失败态

| 场景 | 表现 |
| --- | --- |
| 打字后 300ms 内轻点 Shift 切英文 | 不弹预览，无任何提示；输入法正常切换 |
| 组合输入进行中按 Shift | 不弹预览，不打断组合 |
| 停止输入 1.5s 后轻点 Shift | 正常开/关预览（原行为） |
| 打字后立刻按住 Shift 超过 180ms | 本次按住期间不弹；松手后再按才会弹 |
| Shift+A 大写 / Shift+方向键 选词 | 不弹预览（既有判定不变） |
| 预览开着时打字 | 预览保持不动，不闪、不重开 |
| 组合中按下的 Shift 没有 keyup（输入法吞掉） | `main:show` 复位，不残留按住态 |

## 涉及文件

- `frontend/app.js`（输入活跃期状态、keydown/keyup 判定、`compositionstart`/`compositionend` 监听、`input` 打点、`main:show` 复位）
- `docs/help.zh-CN.md` / `docs/help.en-US.md`（§Shift 预览：补「输入法活跃期按 Shift 不弹预览」）
- `docs/verification.md`（验证记录与「没验证什么」）
- `docs/macos-parity-todo.md`（追加一行：共享实现，mac 侧 IME 行为待实测）
- `.agents/notes/implemented/bug-fix/2026-11-30-shift-preview-ime-guard.md`（施工账本）

## 验收标准

1. 微软拼音下输入「测试」，300ms 内轻点 Shift 切英文，预览窗口不出现；连续 5 次均不出现。
2. 拼音组合串未上屏时按 Shift，预览不出现，组合不被打断。
3. 停止输入 1.5s 后轻点 Shift，预览正常弹出；再轻点一次正常关闭。
4. 输入框内 `Shift+A` 得到大写 A 且不弹预览；`Shift+方向键` 选词不弹预览。
5. 预览已打开时在输入框输入字符，预览不被关闭、不被刷新成其他条目。
6. `node --check frontend/app.js`、`node scripts/check-frontend.js`、`node scripts/check-i18n.js` 通过。
7. 帮助文档中英文都已说明该边界。

## 验证

验证环境：Windows 10（微软拼音），重编 `cargo build -p efto-app` 后以
`WEBVIEW2_USER_DATA_FOLDER` 指向干净目录启动 `target\debug\efto.exe`，
用 CDP（`Input.imeSetComposition` / `Input.insertText` / `Input.dispatchKeyEvent`，走真实输入管线）
派发按键；「是否弹出预览」的判据取宿主可见窗口列表（`efto cli ps --json` 里 `efto.exe` 的
`efto 预览` 窗口），不用页面内 `visibilityState`（预热建窗后它一直是 visible，不可信）。

| # | 验收标准 | 证据 |
| --- | --- | --- |
| 1 | 输入中/刚打完字轻点 Shift 不弹 | CDP 用例「组合中轻点 Shift 不弹预览」「上屏后 250ms 内轻点 Shift 不弹预览」均通过；选中项为 `E:\workspace\efto\README.md`（可预览），`cli ps` 全程无 `efto 预览` 窗口 |
| 2 | 组合中按 Shift 不打断组合、不弹 | 事件探针实测序列 `doc:compositionstart → q:compositionstart → q:compositionupdate → q:beforeinput:comp → q:input:comp → kd:Shift:isComposing=true:kc=16`，`Input.insertText` 后 `q:compositionend` 正常触发；用例「组合中轻点 Shift 不弹预览」通过 |
| 3 | 静默后恢复正常开关 | 用例「静默 1.5s 后轻点 Shift 弹出预览」「再轻点 Shift 关闭预览」「静默后按住 Shift 400ms 弹出预览」均通过（4 项合计，`cli ps` 观察到窗口显示/消失） |
| 4 | Shift+A / Shift+方向键 不弹 | 状态机桩 `shift-ime-check.js` 用例「Shift+A 不弹预览」通过；真实 GUI 侧由既有 2026-11-23 用例覆盖，本次改动只在 keydown 前置了 IME 分支，组合键路径不变 |
| 5 | 预览开着时打字不关、不闪 | 用例「预览开着时继续打字不关预览」「活跃期内轻点 Shift 不关已打开的预览」通过 |
| 6 | 静态检查 | `node --check frontend/app.js`、`node scripts/check-frontend.js`、`node scripts/check-i18n.js`（513 keys × 2）通过 |
| 7 | 中英文帮助已说明 | `docs/help.zh-CN.md` §5 与 `docs/help.en-US.md` §5 各加一条「输入法活跃期 Shift 只切语言」 |

另跑：状态机桩 `.agent-tmp/shift-ime-check.js` 8 项全过（含「连续在活跃期内按 Shift 始终不弹」
「组合结束后 300ms 轻点不弹」等边界）；CDP 用例共 9 项全过（第 9 项：组合上屏后删回原文、
静默 1.6s 再轻点能恢复弹出，确认打点没有被组合期的 `input` 干扰）。

**没验证**：真实人手在微软拼音/五笔下的连打手感（每次 Shift 切换中英文时的可感知延迟）、
macOS WKWebView 下 `compositionstart/end` 与 keyup 的 `key` 改写行为、其他第三方输入法（搜狗/QQ拼音）。

## 开放问题

| # | 问题 | 默认方案 | 理由 |
| --- | --- | --- | --- |
| 1 | 静默期长度 | 700ms，常量 `IME_GUARD_MS` | 覆盖人手切输入法的反应时间；过长会让「打完字想预览」多等一次按键 |
| 2 | 是否给设置开关 | 不加 | 目前只有一种取舍，等真有人要「打字后立刻预览」再加 |
| 3 | 是否走 IMM32/TSF 精确判定 | 本次不做 | 需先确认 WebView2 子窗口能否拿到 IME context；即便拿到也只有 Windows 有效，mac 仍需时间窗方案 |