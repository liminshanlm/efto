# 截图选区八向手柄与方向键微调

- **Date**: 2026-12-16
- **Status**: done
- **相关**: `docs/specs/2026-12-16-shot-selection-handles.md`、
  `frontend/screenshot-geom.js`、`scripts/check-shot-geom.js`、`docs/architecture.md`

## 为什么这么改

原来选区只支持四角/边拖拽且交互弱；改为四角+四边中点共 8 个手柄、支持越过对边翻转、
方向键/WASD 微调，并抽取几何纯函数以便脱离真机桌面做单测。

## 关键做法

- 新增 `frontend/screenshot-geom.js`（零依赖、浏览器全局与 `module.exports` 双导出）：
  `hitHandle`（角优先）、`resizeBox`（对边固定、交叉翻转、全程 ≥3px、夹紧窗口）、
  `nudge`（1px / Shift 10px，边界停住）；后续又追加 `snapAngle` / `nextNumber` /
  `unionRect` / `inflateRect` / `intersectRect`。
- `screenshot.js`：8 态光标与手柄对象、原点变化时已提交标注随选区平移；方向键/WASD 只在
  无激活标注工具且非长图模式生效；改大小不进撤销栈、不平移标注内容（由裁剪裁掉）。
- 新增 `scripts/check-shot-geom.js`（8 组断言），接入 `scripts/verify.ps1` 前端守卫段。

## 验证程度

- `node scripts/check-shot-geom.js` 8 组通过；前端静态检查与 i18n 门禁通过。
- **未验证**：真机 GUI 拖拽/翻转/方向键/工具占用/长图禁用与多屏 Retina。
