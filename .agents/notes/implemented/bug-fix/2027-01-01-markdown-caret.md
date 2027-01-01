# Markdown 光标对齐

- **Date**: 2027-01-01
- **Status**: done
- **相关**: docs/specs/2026-12-05-markdown-source-highlight.md

## Problem
40 个围栏空行让高亮层少 972px，常显滚动条另造成 15px 宽差。

## Decision
两层预留相同滚动条空间，统一字形，围栏空行复用占位，末尾换行只计一次。

## Alternatives considered
调整 scrollTop 无法补偿随内容分布变化的折行差。

## Consequences
源码标题和强调不再改变字重或斜体。预览不变。

## Testing
run-all.js 4/4。无头 Chromium 两模式各测两种英文行长、围栏空行、中文、长标题，滚到底部点击 END 行首输入 Z，10 组均得到 ZEND，两层宽高一致。未测 WebView2。

## Related
补充原源码高亮记录，不替代。复测见 docs/verification.md。
