# 官方插件集合（首批三件套）

首批从仓库已有插件里筛出三个，**不重复开发同类工具、不默认启动服务**（spec
`docs/specs/2026-12-26-official-plugin-set.md`）。保留原有 ID、关键词与数据。

| 插件 | 用途 | 入口（触发词） | 离线能力 | 依赖 | 支持平台 | 最小权限 |
| --- | --- | --- | --- | --- | --- | --- |
| `timestamp-ts` | 时间与时间戳互转（日期 → 秒/毫秒，epoch → 本地时间与 ISO） | `ts` / `时间戳` | **完全离线** | 无（内嵌 V8 + SWC 类型剥离） | Win / mac / Linux | `[]`（不需要受控能力） |
| `text-beautify` | 文本美化：JSON / SQL / XML / … 格式化与压缩（46 种工具） | `format` / `美化` / `格式化` / `beautify` / `文本美化` | **完全离线** | 无 | Win / mac / Linux | `clipboard`（粘贴进窗口、复制结果） |
| `markdown` | Markdown 编辑与预览（文档/编辑/源码、导出 HTML、预览查找、阅读设置） | `md` / `markdown` | **完全离线** | 无 | Win / mac / Linux | `clipboard`、`file`（复制代码块/正文；读写用户挑选或拖入的文件） |

## 怎么用

- 打包：`powershell -ExecutionPolicy Bypass -File scripts/package-plugins.ps1 -Only timestamp-ts,text-beautify,markdown`
  → `dist/plugins/<name>-<version>.zip`（每个插件独立一个包）。
- 导入：设置 → 插件 → 填写 zip 或目录路径 → 导入（宿主会校验清单、图标与入口）。
- 触发：唤起启动器，输入上表的触发词；`timestamp-ts` 在结果里内联给两行（秒级/毫秒级），
  `text-beautify` 与 `markdown` 打开各自窗口（输入的名称会作为初始内容）。
- 无 GUI 验证：`efto-cli plugin-run <id> <cmd> <负载> --json`（见 `docs/verification.md`）。

## 权限（`permissions`）

三个插件都在清单里显式声明了 `permissions`（`timestamp-ts` 为 `[]`，`text-beautify` 为
`["clipboard"]`，`markdown` 为 `["clipboard", "file"]`），
所以它们不是「旧插件待审」。**随 efto 附带的插件默认开放声明的全部能力**（spec
`docs/specs/2026-12-26-bundled-plugin-default-grants.md`），装好即可用，无需在 设置 → 插件 里
手动确认；设置页显示「默认开放」，仍可撤销。撤销或第三方插件才需要
`efto-cli plugin-grant <id> --permissions clipboard`（`markdown` 加 `,file`）这类手动批准。
权限按插件 id + 内容摘要保存，**同名换内容不继承旧授权**（随附插件的默认开放不依赖摘要）。

## 检查清单（每包发布前）

1. 清单 `name` / `version` / `main` 或 `index` / `logo` 齐全。
2. `logo.png` 存在（正方形、透明底、圆角）。
3. `efto-cli plugin-check plugins/<name> --json` 通过（清单 + TS 转译 + 图标）。
4. `scripts/package-plugins.ps1` 打包成功；**缺图标或入口会直接报错并指出插件 id**，
   不会产出不完整的包，其它插件仍可独立打包。

## 文档示例（可复制的三条）

```powershell
# 时间 → 时间戳（秒与毫秒两行）
efto-cli plugin-run timestamp-ts ts "2026-11-17T14:30:00+08:00" --json

# 美化 JSON（在窗口里完成的示例：把这段 JSON 交给插件作为初始内容）
efto-cli plugin-run text-beautify format '{"a":1}' --json

# 打开 Markdown 编辑
efto-cli plugin-run markdown md "hello" --json
```

离线说明与实际行为一致：三者都不需要 Node/Python，也不访问网络；`text-beautify` 与
`markdown` 的所有格式化、渲染、高亮都在内嵌 V8 与页面脚本里完成。

## 升级与停用

- **升级**：宿主**拒绝同名导入**（`已存在同名插件 …，请先在设置里删除后再导入`），
  所以升级要**先删掉旧目录再导入新包**（`~/.efto/plugins/<id>`；或直接在插件目录里替换文件）。
  触发词来自清单 `cmds`，升级后照旧可用；插件数据（`~/.efto/plugin-data/<id>.json`）不随插件目录
  删除而消失，仍可用。随附插件（这批三件套都在随附目录里）升级后仍默认开放；
  第三方插件内容变了权限需**重新确认**一次（按 id + 内容摘要判；旧授权不继承）。
- **停用**：设置 → 插件 停用后，该插件不再进搜索、不能被唤起，它声明的结果动作也不再挂出
  （`ActionRegistry` 只收 `usable()` 的插件）。
