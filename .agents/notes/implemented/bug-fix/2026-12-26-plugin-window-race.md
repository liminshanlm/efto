# 插件首次打开重复建窗

- **Date**: 2026-12-26
- **Status**: done
- **相关**: docs/architecture.md、crates/app/src/windows.rs

open_plugin 与 showUI 可能同时查到窗口尚未注册。按标签先占位，建窗期间收集显式选项，错误路径由 Drop 释放。macOS 经 scripts/cargo.sh 跑 windows::tests，4 项通过。未真机复测 ai xxx 与 OCR 冷启动。
