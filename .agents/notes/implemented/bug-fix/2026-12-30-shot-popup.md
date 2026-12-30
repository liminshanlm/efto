# 截图弹窗与悬停漏识别
- **Date**: 2026-12-30
- **Status**: done
- **相关**: docs/verification.md、docs/specs/2026-12-16-shot-window-control-detect.md

WebView 子窗口的兄弟链不能代表桌面 Z 序。改从桌面顶部遍历，限频只合并最新坐标。主窗隐藏时省掉 150ms 等待。自动检查见验证记录，未实测失焦关闭的菜单。

二次排查：实际桌面两层穿透窗口先于目标命中，按样式组合过滤，不按类名过滤。Windows 虚拟桌面的空白区不能放工具栏，改用最大交集工作区。detect 5 项、几何 10 组通过，详见 docs/verification.md。
