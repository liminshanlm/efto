# 截图覆盖层 / 取色器 / 钉图 i18n 接入

- **Date**: 2026-12-16
- **Status**: done
- **相关**: `docs/specs/2026-12-16-shot-overlay-i18n.md`、`frontend/locales/{zh-CN,en-US}.json`、
  `scripts/check-i18n.js`、`docs/architecture.md`、`docs/macos-parity-todo.md`

## 为什么这么改

截图覆盖层、取色器与钉图三页此前是硬编码中文，英文界面下切过去仍是中文；同时需要守卫防止
以后往这三页继续塞裸中文。

## 关键做法

- 三页静态文案声明为 `data-i18n` / `data-i18n-title` / `data-i18n-aria-label` /
  `data-i18n-placeholder`，动态文案经 `window.eftoI18n.t/tf`（单花括号占位符），工具 title 的
  `{n}` 在 ready 后用 `tf` 写入。
- 词典命名空间：截图 `shot.*`、钉图 `pinw.*`、取色器 `picker.*`、剪贴板 `pin.*`；英文 key 与
  中文逐一对齐（`check-i18n.js` 校验 key 与占位符）。
- `scripts/check-i18n.js` 的 HTML/JS 文件列表扩展到这三页（后续又加入 `long-controls.*`），
  禁止 HTML 出现未走词典的中文；动态 key 白名单只有 `main.group.` 与 `shot.tool.`。
- 词典就绪前隐藏提示条，避免英文环境下首帧闪现中文。

## 验证程度

- `check-i18n.js` 通过（615 keys，2 languages）；反例：在临时副本的 `screenshot.html` 注入
  `<div>裸中文注入测试</div>` → 退出码 1 并定位到行号。
- `node --check frontend/{screenshot,color-picker,pin,long-controls}.js`、`check-frontend.js` 通过。
- **未验证**：真机 GUI 英文界面三页截图、中文措辞前后逐字对照、首帧连续抓帧与既有交互回归。
