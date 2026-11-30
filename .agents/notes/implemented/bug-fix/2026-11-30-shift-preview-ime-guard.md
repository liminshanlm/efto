# Shift 预览避开输入法切换（输入活跃期抑制）

- **Date**: 2026-11-30
- **Status**: done
- **相关**: `docs/specs/2026-11-30-shift-preview-ime-guard.md`、`docs/verification.md`（Shift 预览三处根因）、`docs/help.zh-CN.md` §5、`docs/macos-parity-todo.md`

## 现象

用微软拼音/五笔在搜索框里打字，输入过程中或刚上屏时按 Shift 切中英文，预览窗口被弹出来。
不是偶发：IME 切语言就是一次「轻点 Shift」，而 2026-11-23 的第三处修复把轻点也定成了预览开关。

## 改法

只动前端状态机，宿主 Rust 侧零改动（`preview_toggle` / `PREVIEW_HELD` 语义不变）。

1. 新增输入活跃期 `imeActive()`：`imeComposing` 为真，或 `Date.now() - imeLastInputAt < IME_GUARD_MS`（700ms）。
2. keydown 命中 `imeActive()` 时：置 `previewSuppressed = true` 并直接 return，不排按住计时器、
   不调任何 `preview_*` 命令，也不动预览窗口既有状态（开着的预览不会被这次 Shift 关掉）。
3. `compositionstart` / `compositionend` 维护 `imeComposing` 并打点；`q` 的 `input` 在
   `!e.isComposing` 时打点。
4. Shift 的 keyup 增加 `e.keyCode === 16` 兜底：组合中部分 keyup 的 `key` 会被改写为 `Process`，
   只认 `e.key === 'Shift'` 会让按住态残留、宿主 `PREVIEW_HELD` 卡在 true。
5. `main:show` 复位 `imeComposing` / `imeLastInputAt`，与既有 Shift 状态复位同批。

## 为什么不用别的方案

- 取消轻点、只认按住：推翻 11-23 修复，且用户绝大多数是轻点，预览手感会明显变重。
- 换 `Ctrl+Enter` 触发：零误判但改动面更大（帮助文档、底部提示、mac 清单），用户没要求。
- IMM32 读 IME 转换状态：要在 WebView2 子窗口上拿 IME context，可行性和成本都要先实测，
  而且只有 Windows 有效，mac 仍得回落到时间窗方案。

## 验证

- `node --check frontend/app.js`、`node scripts/check-frontend.js`、`node scripts/check-i18n.js`（513 keys）通过。
- 状态机时序用 `.agent-tmp/shift-ime-check.js` 桩跑 8 项：打字后 300ms 轻点不弹、组合中按住 400ms 不弹、
  组合结束后 300ms 不弹、静默 1.5s 后开/关正常、Shift+A 不弹、预览开着时继续输入不关、
  活跃期内不关已开的预览、连续活跃期按 Shift 始终不弹 —— 全过。
- 重编后在真实 WebView2 上用 CDP 派发真实输入事件，9 项全过（组合中/上屏后 250ms 不弹、
  静默后轻点与按住都弹、再点关闭、预览开着时打字不关、活跃期不关已开预览、
  组合上屏删回原文后静默恢复弹出）。判据取 `efto cli ps --json` 里的预览窗，不取页面 `visibilityState`。

## 踩坑

- **前端资源编进二进制**：`tauri.conf.json` 的 `frontendDist` 指向 `../../frontend`，改完 js 必须重新
  `cargo build -p efto-app` 才会生效；直接跑旧 `target\debug\efto.exe` 验证到的是旧页面
  （`fetch('app.js')` 里查不到 `IME_GUARD_MS` 就是没重建）。
- **WebView2 建窗失败**：本机 `%LOCALAPPDATA%\app.efto.launcher\EBWebView` 被其它进程占用时，
  启动会得到 `0x800700AA 请求的资源在使用中`；改用 `WEBVIEW2_USER_DATA_FOLDER` 指向干净目录即可。
  另：`cargo` 在本会话沙箱内写 `target\debug\.cargo-build-lock` 会 `os error 5`，构建要在沙箱外跑。
- **预览页探针不可靠**：预览窗显隐**不改变** `document.visibilityState`（预热建窗后恒为 visible），
  用它会得到「静默后也没弹出」的假失败。真值只能取宿主窗口列表（`cli ps`）或截图。
- **用例必须先选到可预览的条目**：网页搜索建议、命令、复制项都不支持预览，
  拿它们当选中项会得到「按 Shift 没反应」的假象。验证统一先用一个真实文件路径
  （如 `README.md`）让首行变成「打开文件」。
- **打点不能与组合期的 input 混淆**：把 `markImeInput()` 并进原有的 `input` 监听时，
  组合中的 `input`（`isComposing` 为真）不能打点，否则静默期被组合过程续命；
  已用 `compositionend` 负责上屏打点，并用「组合上屏删回原文后静默 1.6s 仍能弹出」回归。