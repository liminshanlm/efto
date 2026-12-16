# 设置页新增「截图」页：保存目录、输出格式、文件名模板、复制即保存

- **Date**: 2026-12-16
- **Status**: done
- **优先级**: P0
- **相关**: `crates/core/src/config.rs`、`crates/app/src/commands.rs`、
  `frontend/settings.{html,js}`、`docs/specs/2026-12-16-shot-long-scroll-auto.md`（长图沿用同一套设置）

## 背景与问题

截图的落盘行为目前完全写死：

- 普通截图固定写到 `Pictures/efto/Screenshots/Screenshot_<yyyyMMdd_HHmmss>.png`
  （`crates/app/src/commands.rs:1483-1493`），失败时**不回落**（不像长图有 fallback，`:1392-1412`）。
- 长图固定写到同目录 `LongShot_<时间戳>.png`（`commands.rs:1500-1510`）。
- 格式固定 PNG（`screenshot::png_bytes`，`screenshot.rs:69-75`）。
- "复制"与"保存"是两个互斥动作：`screenshot_finish` 的 `action` 只能是 `copy` / `save` / `pin`
  之一（`commands.rs:1105-1142`），复制之后想再留一份必须重截或手动另存。

设置页里与截图相关的只有两项：「常用工具里是否显示截图」（`settings.html:156-159`）与
单项热键（`settings.html:556-557`）。没有保存目录、没有格式、没有命名规则，也没有"复制时顺手存一份"。

工业现场的实际用法是：截图 → 直接粘进钉钉/禅道/工单，但隔几天要回头找"上周那张 DCS 曲线截图"，
而它从来没落过盘。

## 目标与非目标

目标：

1. 设置页新增独立一页「截图」（`data-page="shot"`），含四组设置：
   - **默认保存位置**：默认 `Pictures/efto/Screenshots`，可改（原生选目录框）。
   - **输出格式**：PNG / JPEG 二选一，JPEG 带质量档（60–100，默认 90）。
   - **文件名格式**：模板串，支持 `{date}`、`{time}`、`{datetime}`、`{seq}`，默认
     `Screenshot_{datetime}`（长图默认 `LongShot_{datetime}`，另给一项）。
   - **复制或钉图时同时保存**：开关，默认关。
2. 保存路径优先级：设置里的目录 → `Pictures` 目录（系统值）→ `~/.efto/Screenshots`（兜底），
   三级依次回落，其中任一级写入失败就自动降级到下一级，并在结果里给出**真实落盘路径**。
3. `{seq}` 是当天下一个可用序号（从 1 起，跳过已存在文件），保证不覆盖既有文件；
   模板展开后文件名非法字符（`\ / : * ? " < > |`）替换为 `_`，重名时自动追加 `_2`、`_3`。
4. 普通截图（含长图）共用一个落盘入口，目录/格式/命名对两者一致适用；
   钉图走同一套编码与命名规则，但**只有**打开"复制或钉图时同时保存"时才写入用户目录，
   否则只留 `~/.efto/pins/` 下的临时 png（见行为约定第 5 条）。

非目标（本次不做）：

- 不做 WebP / GIF / BMP（`image` crate 现有 feature 只开 `png`、`jpeg`，加 WebP 会增加编译体积，
  截图场景收益低）。
- 不做"每次保存都弹另存为对话框"（`Ctrl+S` 仍是静默保存；另存为留给后续）。
- 不做按应用/按窗口自动分目录、不做自动上传。
- 不改钉图临时文件的存储位置（`~/.efto/pins/`，关窗即删）。
- 不改长图的截图交互（长图自动滚动与反馈见 `2026-12-16-shot-long-scroll-auto.md`）。
- 不做 HDR / 宽色域输出。
- 不做截图的"输出尺寸缩放"（如把 4K 截图缩到 1920 宽）。

## 行为约定

1. **设置字段**（`efto_core::config::Settings`，全部 `#[serde(default)]` 兼容旧配置）：
   - `shot_dir: Option<PathBuf>`（空/缺省 = 用系统 Pictures 下的 `efto/Screenshots`）
   - `shot_format: ShotFormat`（`Png` | `Jpeg`，默认 `Png`）
   - `shot_jpeg_quality: u8`（60–100，默认 90，仅 JPEG 生效）
   - `shot_name_template: String`（默认 `Screenshot_{datetime}`）
   - `shot_long_name_template: String`（默认 `LongShot_{datetime}`）
   - `shot_also_save_on_copy: bool`（默认 false）
   归一函数 `normalize_shot_settings`：质量夹到 60–100；模板去空白，空则回默认；
   模板里出现未知占位符（如 `{foo}`）时**不报错**，原样保留为字面量（与用户预期一致：不吞字符）。
2. **`{seq}` 语义**：按"当天 + 当前模板展开后的基础名"计数。例如模板 `Screenshot_{date}_{seq}`、
   今天已有 `Screenshot_20261216_1.png`，则本次得 `_2`。序号从 1 开始扫，最多扫到 9999，
   扫满则放弃 `{seq}` 改用 `{datetime}` 并在结果提示。
3. **三级目录回落**：`shot_dir` 存在则用它（不存在则尝试创建）；创建/写入失败 →
   `dirs::picture_dir()/efto/Screenshots`；再失败 → `efto_core::fsutil::data_root()/Screenshots`。
   三级全失败才报错，错误里带上三次尝试的路径与原因。
4. **复制即保存**：`shot_also_save_on_copy` 打开时，`action = copy` 在复制成功后额外落一份盘，
   结果文案变成"已复制到剪贴板，并保存到 <path>"；落盘失败**不影响**复制成功这一事实，
   文案追加"（保存失败：<原因>）"。
5. **钉图不写用户目录**：`action = pin` 的临时 png 仍写 `~/.efto/pins/`，
   但**受"复制或钉图时同时保存"里"钉图"那一半的约束**——即开关打开时，钉图会**额外**在用户目录
   留一份正式的；开关关闭时只留临时文件。这条是为了对齐"钉图即临时看一眼"与"钉图顺手归档"两种用法。
6. **设置页交互**：改完点页面底部「保存」统一提交（与其它页一致，不做即时生效）；
   目录选择框走既有 `pick_index_dir` 同类能力，新增 `pick_shot_dir`（只返回路径，不进行任何索引操作）。
   保存后立刻生效，不需要重启。
7. **文案**：新增 `settings.nav.shot`、`settings.shot.*` 两组键，中英同步。

## 边界与失败态

| 场景 | 表现 |
| --- | --- |
| 设置目录为空（未配置） | 用系统 `Pictures/efto/Screenshots` |
| 设置目录不可写 | 逐级回落到 Pictures、再回落到 `~/.efto/Screenshots`；结果文案给出真实路径 |
| 三级全不可写 | 明确报错，错误里列三次尝试的路径与原因 |
| 模板为空 / 全空白 | 回落默认模板并继续保存，不报错 |
| 模板含未知占位符 `{foo}` | 原样保留为字面量 `{foo}`，文件名里的 `{}` 不合法字符不转义（Windows 允许） |
| 模板展开后文件名含 `:` `?` `*` 等 | 替换为 `_` |
| 同名文件已存在 | 追加 `_2`、`_3`…（与 `{seq}` 的跳过逻辑共用同一套"取下一个可用名"） |
| JPEG 质量越界（0、120、负数） | 夹到 60–100，保存成功，不报错 |
| "复制即保存"打开但落盘失败 | 复制仍成功；文案提示保存失败及原因 |
| "复制或钉图时同时保存"打开后钉图 | `~/.efto/pins/` 留临时 png，同时在用户目录留一份正式的（同格式/命名规则） |
| 4K 截图存 JPEG | 正常（`image` crate 已开 jpeg feature，无需新依赖） |
| 长图 | 用 `shot_long_name_template`，其余（目录/格式/质量）与普通截图一致 |

## 涉及文件

- `crates/core/src/config.rs`（`ShotFormat` 枚举、6 个字段、`normalize_shot_settings`、默认值、单测）
- `crates/core/src/lib.rs`（若 `ShotFormat` 需导出）
- `crates/app/src/commands.rs`（`screenshot_path` → `resolve_shots_dir` + `build_shot_path`；
  `encode_shot(img, format, quality)`；`screenshot_finish` 的 copy/save/pin 分支接新逻辑；
  `SettingsPatch` 加 6 个字段；新增 `pick_shot_dir`）
- `crates/app/src/lib.rs`（invoke handler 登记）
- `crates/app/src/screenshot.rs`（`encode_shot`：JPEG 质量参数；保留 `png_bytes` 供 overlay 解码路径）
- `frontend/settings.html`（导航加「截图」、新增 `#page-shot` 一页）
- `frontend/settings.js`（`renderSettings`/`saveSettings` 接字段；`pick_shot_dir`；格式选 JPEG 时才显示质量档）
- `frontend/locales/{zh-CN,en-US}.json`（`settings.nav.shot`、`settings.shot.*` 一组）
- `docs/architecture.md`（截图一节补"落盘路径与格式由设置决定"）
- `docs/help.zh-CN.md` / `docs/help.en-US.md`（设置项清单补「截图」页）
- `docs/macos-parity-todo.md`（目录回落与 JPEG 编码跨平台，登记待 mac 手测 `pick_shot_dir`）
- `.agents/notes/implemented/feature/2026-12-16-shot-output-settings.md`

## 验收标准

1. 设置页出现「截图」一页，含保存位置（带"更改…"按钮）、输出格式（PNG/JPEG + 质量档）、
   文件名格式（截图与长图各一项）、"复制或钉图时同时保存"开关；中英文文案都在。
2. 选 JPEG 且质量 80，截一张图 `Ctrl+S`：落盘文件扩展名 `.jpg`，体积明显小于同图 PNG，
   图像可正常打开。
3. 把保存目录改到某个自建目录后截图：文件落在该目录；清空后截图：落在 `Pictures/efto/Screenshots`。
4. 把保存目录指向一个只读目录后截图：自动落到下一级目录，结果提示里给的是**真实**路径。
5. 文件名模板 `DCS_{date}_{seq}`：同一天连截三张，得到 `DCS_20261216_1/2/3`；
   手工放一个 `DCS_20261216_2` 后再截，得到 `_3`（跳过已存在）。
6. 模板里写 `A:B*C`：落盘文件名中的非法字符被替换为 `_`，文件正常保存。
7. 打开"复制或钉图时同时保存"，`Enter` 复制：剪贴板有图，且磁盘多了一份文件，结果文案同时给出两者。
8. 关闭该开关，点钉图：`~/.efto/pins/` 有临时 png，用户保存目录**没有**新增文件；
   打开该开关再钉一张：用户保存目录多出一份正式文件，`~/.efto/pins/` 仍有临时 png。
9. 长图用 `shot_long_name_template` 命名，目录/格式/质量与普通截图一致。
10. 门禁：`scripts/cargo.ps1 -Cmd "test --workspace"` 通过（含路径解析、模板展开、seq 跳过、
    质量夹紧的单测）；`node --check frontend/settings.js`、`node scripts/check-frontend.js`、
    `node scripts/check-i18n.js` 通过。

## 验证

| # | 验收标准 | 证据 |
| --- | --- | --- |
| 1 | 设置页新页与文案 | 静态：`settings.html` 有 `data-page="shot"` 与 `#shotDir`/`#shotFormatSeg`/`#shotQuality`/`#shotAlsoSave` 等，`check-i18n.js` 615 keys 校验中英 `settings.shot.*` 齐；**未做真机 GUI 查看** |
| 2 | JPEG 输出与质量 | 单测 `encode_shot_jpeg_respects_quality` 通过（同图 60 与 100 字节数比较）；**未做真机 Ctrl+S 体积对比** |
| 3–4 | 目录选择与三级回落 | 单测 `resolve_shots_dir_falls_back_in_order` 通过（首个候选不可用时落到下一级并报告失败列表）；**未做真机只读目录场景** |
| 5–6 | 模板、seq、非法字符 | 单测 `build_shot_path_expands_placeholders`（`{date}/{time}/{datetime}/{seq}`、seq 跳过已存在、无 seq 重名 `_2`）、`build_shot_path_sanitizes_illegal_chars` 通过；**未做真机连截** |
| 7–8 | 复制/钉图存档语义 | **未实测（GUI）**：`screenshot_finish` 按 `shot_also_save_on_copy` 分支已实现 |
| 9 | 长图沿用 | 代码路径共用 `save_shot_image` + `shot_long_name_template`、`normalize_shot_settings_falls_back_to_default_template` 单测通过；**未做长图真机落盘** |
| 10 | 门禁 | `scripts/cargo.ps1 -Cmd "test --workspace"` 通过（efo-app 147 / efo-core 284 / efo-jsrt 48）；`node --check frontend/settings.js`、`check-frontend.js`、`check-i18n.js` 通过 |

单测清单（不依赖真机桌面，全部在 `cargo test` 里）：
`normalize_shot_settings_clamps_quality`、`normalize_shot_settings_falls_back_to_default_template`、
`build_shot_path_expands_placeholders`、`build_shot_path_sanitizes_illegal_chars`、
`next_available_path_skips_existing`、`resolve_shots_dir_falls_back_in_order`、
`encode_shot_jpeg_respects_quality`（用同一张纯色/渐变图比较 60 与 100 的字节数）。

## 开放问题

| # | 问题 | 结论 | 理由 |
| --- | --- | --- | --- |
| 1 | 支持哪些格式 | PNG + JPEG（带质量档） | `image` 现有 feature 已含 jpeg，零新依赖；WebP 收益低 |
| 2 | 是否即时生效还是点保存 | 点页面底部「保存」统一提交 | 与设置页其它页一致，避免半保存状态 |
| 3 | `{seq}` 的计数范围 | 当天 + 同模板基础名 | 跨天重置符合"每天从 1 开始"的直觉；按模板隔离避免两种命名互相顶号 |
| 4 | 钉图是否也进用户目录 | 受同一个"同时保存"开关控制 | 钉图多数是临时看一眼，默认不该污染目录；需要归档的人打开开关 |
| 5 | 未知占位符怎么处理 | 原样保留 | 报错会让用户"改了个模板就存不了图"；保留字面量最不容易出事 |
