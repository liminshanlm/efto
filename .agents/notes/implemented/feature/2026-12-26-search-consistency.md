# 快速输入与执行一致性（查询代次闸门）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-search-consistency.md`、`docs/architecture.md` 搜索请求与执行一致性一节

## 改了什么

- `frontend/query-consistency.js`（新建）：`createSearchGate()` 维护查询代次 `gen` 与请求代次 `req`，
  提供 `begin/succeed/fail/pend/adoptHits/acceptFile/isFresh/canFallback/isStaleRow`；
  `enterBlockedByIme()` 拦输入法组合中的 Enter；`appendFileHits()` 追加文件行并保持当前选中 ID。
- `frontend/app.js`：主查询改用闸门；成功、失败、忙碌态、文件追加只接受当前代次；`search()`
  支持 `{autoPlugin, noResultText, files}`（划词翻译预填复用同一路径）；窗口操作、插件输出、
  命令输出调用 `adoptHits()`（行有效但无路径兜底）；输入变化 `bumpQuery()`，隐藏/切面板
  `invalidateRequests()`；Enter 跳过防抖、挂起最多一次、输入法组合中不执行；鼠标与 `Alt+1..9`
  携带渲染时 `rowGen`，旧代次行被拒绝；监听 `main:hide` / `visibilitychange` 作废旧请求。
- `crates/app/src/windows.rs`：`hide_main` 隐藏前向主窗口推 `main:hide`；新增源码级守卫测试
  `hide_main_notifies_page_before_hiding`。
- `scripts/check-query-consistency.js`（新建）：纯逻辑 8 项 + 最小 DOM/IPC 桩驱动真实 `app.js` 8 项；
  接进 `scripts/verify.ps1` / `verify.sh`。
- 文档：`docs/architecture.md`（新章节）、`docs/help.zh-CN.md` / `help.en-US.md`（快速开始第 6 条）、
  `docs/macos-parity-todo.md`（追加同步行）、spec 验证小节与 todo 指针。

## 踩到的坑

- 「隐藏」没有前端可见的事件：宿主 `hide_main` 只做隐藏。补了一条 `main:hide` 推送，
  并用源码守卫钉住「先 emit 再 hide」的顺序，否则页面收不到、旧请求继续生效。
- 清空/隐藏只应作废在途请求，不能把已完成结果标成陈旧：否则主窗口重新显示（`main:show`）
  时同一输入的行会被拒执行。`invalidateRequests` 只递增 `req`，`hitsGen/okGen` 不动。
- 无路径兜底 ≠ 不能执行行：`adoptHits` 让窗口操作/插件输出/命令输出的行保持可执行
  （`isFresh` 真），只把 `okGen` 置 -1 关掉路径兜底。
- 无头 Edge 的 `--dump-dom` 要带 `--user-data-dir` 才有输出；不带时静默返回空。

## 验证

- `scripts/cargo.ps1 -Cmd "test --workspace"`：app 155 / core 287 / jsrt 49，0 failed。
- `scripts/cargo.ps1 -Cmd "test -p efto-app"`：156 passed（含 `hide_main_notifies_page_before_hiding`），1 ignored。
- `node scripts/check-query-consistency.js`：16 项全过。
- `node scripts/check-frontend.js`、`check-i18n.js`（643 keys）、`check-shot-geom.js`、`node --check` 通过。
- `scripts/verify.ps1`：`ALL CHECKS PASSED`（含新守卫）。
- 无头 Edge 真实页面场景冒烟（临时桩）：S1–S4 共 13 条断言输出见 spec「验证」小节。
- 未做：macOS 真机复跑；GUI 手测（IME 组合手感、40ms 防抖体验）。
