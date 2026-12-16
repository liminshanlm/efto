# 截图输出设置与落盘路径

- **Date**: 2026-12-16
- **Status**: done
- **相关**: `docs/specs/2026-12-16-shot-output-settings.md`、
  `crates/core/src/config.rs`、`crates/app/src/commands.rs`、`crates/app/src/screenshot.rs`、
  `frontend/settings.{html,js}`、`docs/architecture.md`

## 为什么这么改

截图/长图的保存目录、格式、命名都写死；改为设置页「截图」页可配，且普通截图、长图、
「复制或钉图时同时保存」共用一个落盘入口。

## 关键做法

- `config.rs`：`ShotFormat`（PNG/JPEG）+ 6 个设置字段（保存目录、格式、JPEG 质量、截图模板、
  长图模板、同时保存开关）+ `normalize_shot_settings`（质量夹 60–100、空模板回默认、
  `shot_detect_mode` 归一）。
- `commands.rs`/`screenshot.rs`：`save_shot_image` 先编码（JPEG 质量）再按「设置目录 →
  `Pictures/efto/Screenshots` → `~/.efto/Screenshots`」逐级回落（`resolve_shots_dir`）；
  `build_shot_path` 展开 `{date}/{time}/{datetime}/{seq}`，非法字符换 `_`，未知占位符原样保留；
  `{seq}` 每天按模板基础名从 1 起并跳过已存在，不含 `{seq}` 重名追加 `_2/_3`；文案给出真实落盘路径。
  新增 `pick_shot_dir` 命令。
- 设置页「截图」页三组：输出、文件名格式、行为（后续 detect 再加「目标识别」组），
  点页面底部保存统一提交；格式选 JPEG 时才显示质量档。

## 验证程度

- 全量 `cargo test --workspace` 通过（efo-app 147 / efo-core 284 / efo-jsrt 48），含
  `normalize_shot_settings_clamps_quality`、`..._falls_back_to_default_template`、
  `build_shot_path_expands_placeholders`、`build_shot_path_sanitizes_illegal_chars`、
  `next_available_path_skips_existing`、`resolve_shots_dir_falls_back_in_order`、
  `encode_shot_jpeg_respects_quality`。
- 前端静态与 i18n 门禁通过。
- **未验证**：真机 GUI 保存/只读目录/JPEG 体积对比/连截 seq/复制与钉图同时保存/长图落盘。
