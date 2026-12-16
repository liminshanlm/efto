# 截图标注：直线与序号工具

- **Date**: 2026-12-16
- **Status**: done
- **相关**: `docs/specs/2026-12-16-shot-tools-line-number.md`、
  `frontend/screenshot.js`、`frontend/screenshot-geom.js`、`scripts/check-shot-geom.js`

## 为什么这么改

截图标注补齐 Snipaste 风格的直线与序号工具（10 个工具，`9` 直线、`0` 序号），序号支持
显式编号、注释与双击改号，编号不回收不重排（避免说明文档错位）。

## 关键做法

- `screenshot-geom.js`：`snapAngle`（Shift 吸附 45° 倍角并保持长度）、`nextNumber`
  （`7` / `3 关小回流阀` / `备用泵` / 空与非数字四种形态，非合法正整数按普通注释处理且不推进编号）。
- `screenshot.js`：`line` / `number` 的创建、绘制、`shapeBBox`、橡皮命中、撤销重做、
  提交合成出口；序号注释画在圆外右侧（最多 40 字符，放不下换边/截断）；双击已有序号进入编辑，
  其它序号不动；长图模式置灰不响应快捷键。
- 词典新增 `shot.tool.line`、`shot.tool.number`、`shot.number.placeholder`、`shot.number.hint`。

## 验证程度

- `check-shot-geom.js` 中 `snapAngle` 与 `nextNumber` 两组通过；`node --check`、`check-frontend`、
  `check-i18n` 通过。
- **未验证**：真机 GUI 下工具栏、Shift 吸附、序号连续编号/改号/注释、撤销重做、三种出口、
  橡皮与长图置灰。
