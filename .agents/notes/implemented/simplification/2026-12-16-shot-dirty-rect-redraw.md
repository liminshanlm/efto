# 截图覆盖层分层与脏矩形重绘

- **Date**: 2026-12-16
- **Status**: done
- **相关**: `docs/specs/2026-12-16-shot-dirty-rect-redraw.md`、
  `frontend/screenshot.{html,js}`、`frontend/screenshot-geom.js`、
  `docs/architecture.md`、`docs/verification.md`

## 为什么这么改

覆盖层原来每个 `pointermove` 都整屏重画（清屏 → 压暗 → 挖空 → 全部标注 → 当前形状），
4K + 多条标注 + 马赛克拖动时跟手感差；拆层并只重画变化区域，同时保证画面与全量重绘一致。

## 关键做法

- 三层 canvas：`#mask`（压暗+挖空+边框+尺寸标签+手柄）、`#annot`（已提交标注）、
  `#live`（最上层统一收指针事件，画临时形状与识别高亮）。
- `requestDraw({mask,annot,liveAll,live})` 打脏标记 + `requestAnimationFrame` 合帧；
  `flushFrame` 一帧最多画一次；结构性变化仍可用同步 `draw()`。
  - 选区变化只标 `mask`；提交/撤销/重做标 `annot`（同时全量重画 live）；
  - 拖动只标 `live`，`paintLiveDirty` 取上一帧与本帧包围盒并集、外扩 `max(lw*2, 12)`、
    与窗口求交，在脏矩形内裁剪重画相交的已提交标注与当前形状/识别高亮，
    确保"先画已提交标注再画 live"与全量结果一致、不擦掉底下标注。
- 马赛克 `mosaicTile` 按 `(x,y,w,h,块大小,bgVersion)` 缓存 1/10 降采样 canvas，LRU 32；
  `bgVersion` 在选区/布局变化时自增，删形状时 `pruneMosaicCache` 清理。
- `screenshot-geom.js` 增加 `unionRect` / `inflateRect` / `intersectRect` 并由
  `check-shot-geom.js` 第 8 组覆盖。
- `localStorage.eftoShotPerf === '1'` 时每 120 帧输出 `[shot-perf] avg/max/redraw`。

## 验证程度

- 静态门禁通过：`node --check`、`check-frontend.js`、`check-i18n.js`、
  `check-shot-geom.js`（含矩形三函数）。
- **降级未验证**（本机无 Playwright，`scripts/bench-shot-overlay.mjs` 未创建）：
  改动前后 PNG 逐字节对比、帧耗时基线数字、马赛克 `drawImage` 零重采样计数、出图对比、
  真机 GUI 交互走查与 mac 混合缩放层尺寸。详见 `docs/verification.md` 对应小节。
