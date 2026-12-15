# 划词翻译热键 + 翻译提示词按第一性重写

- **Date**: 2026-12-15
- **Status**: done
- **优先级**: P1
- **相关**: `docs/architecture.md` §通用动作、`docs/help.zh-CN.md` §1、`plugins/translate/main.js`、
  `docs/macos-parity-todo.md`

## 背景与问题

两个诉求，同一根问题：**把翻译从"要先去搜索框、再想触发词、再输入文字"压成一次按键。**

1. 现在要翻译一段屏上文字，得先选中 → `Ctrl+Alt+Space` 弹通用动作菜单 → 在菜单里找到
   "翻译选中文本" → 点它。多出的两跳（弹菜单、点菜单）与"选中就能看到译文"之间没有必然关系，
   只是为了复用已有实现。用户明确要的是"选中文字 → 按热键 → 搜索框打开并直接翻译"。
2. 现有 `plugins/translate/main.js` 的 `SYSTEM_PROMPT` 从语言学分类出发，不是从用户任务出发：
   - A/B 形态判据是"能不能查到词条"，与"用户要不要读一段译文"无关；实测「你好世界」被
     判成 `kind="word"`（`Hello, World · phrase`），靠客户端 `looksLikeSentence` 启发式
     追加一轮模型往返才纠正，一次翻译可能问模型两次。
   - 自相矛盾：「phonetic_uk / phonetic_us 英式美式相同就只填 uk」与「所有字段都必须出现」
     同时成立时，模型只能自行取舍。
   - 没有"不确定就不要编"的约束。音标与英英释义恰是最容易编错的两项，编错比不给更有害。
   - 译文只有"意译、不要逐字"，缺可执行判据（保信息量、保语气与情态、不加不改）。
   - 没规定"首行必须是可直接复制的结果"，也没禁止对原文二次解释。

## 目标与非目标

目标：

1. 新增一个独立全局热键（Windows 默认 `Ctrl+Alt+T`，macOS 默认 `CmdOrCtrl+Alt+T`）：
   在任意 Windows 窗口选中文字后按下，抓取选中
   文本，打开 efto 搜索框，输入框已预填 `翻译 <选中文本>` 并**立即执行**，结果内联在搜索框
   下方。
2. 按第一性重写 `SYSTEM_PROMPT`：以"用户拿这段文字要干什么"为判据而非词典分类；删掉自相
   矛盾；补"不确定不编"与译文可执行判据；首行固定为可直接复制的结果。
3. 该热键与唤起热键、通用动作热键、单项热键互相冲突时按既有规则归一，不留"按下去没反应"。

非目标（本次不做）：

- 不改双形态 schema：仍保留 `word` / `sentence` 两种输出与现有二次重试（用户已确认取最小风险）。
- 不改通用动作菜单的行为：`Ctrl+Alt+Space` 照旧弹菜单，菜单里的"翻译选中文本"保留。
- 不做"翻译后自动粘贴回原窗口"、不做整句替换、不做朗读。
- 不做 macOS 版（按约定记入 `docs/macos-parity-todo.md`）。
- 不把 `Ctrl+Alt+T` 做成可自定义之外的开关：本次只给热键值，不加独立启用/停用开关。

## 行为约定

1. 设置项 `selection_translate_hotkey`（Windows 默认 `Ctrl+Alt+T`，macOS 默认 `CmdOrCtrl+Alt+T`
   即 Command+Option+T）。空字符串 = 不绑定，不注册，
   不报错；非空时由 `normalize_selection_translate` 收敛。
2. 归一顺序：先 `normalize_universal_actions`，再 `normalize_selection_translate`，最后
   `normalize_tool_hotkeys`。划词翻译热键与唤起热键或通用动作热键冲突时回退到默认值；默认值
   仍然冲突时依次尝试备用键位（Windows `Ctrl+Alt+Shift+T` / macOS `CmdOrCtrl+Alt+Shift+T`），
   全冲突则置空（不绑定）。单项热键与它冲突的直接丢弃。
3. **先查权限，再抓取**。缺少辅助功能权限（macOS）时直接按"没有权限"失败，不进入下面的
   抓取流程——否则剪贴板不变会被误判成"没选中"。
4. 按下热键：记录前台窗口 → 读当前剪贴板文本作为基线 → `SendInput` 发 `Ctrl+C` → 等待
   → 再读剪贴板。
   - 新文本非空且与基线不同 → 视为抓到了选区。
   - 新文本与基线相同、或为空 → 视为**没有抓到选中文本**。
5. 抓到选区：把 `翻译 ` + 选中文本 作为预填内容推给主窗口，主窗口写入输入框、触发搜索、
   并立即执行命中项（等价于用户自己回车）。搜索框随即显示"正在翻译…"再由插件输出替换。
6. 失败时仍打开搜索框，输入框只填触发词 `翻译 `（不带文本），按原因给不同提示：
   - `no_selection` → "没有抓到选中的文本"；
   - `no_permission` → "缺少辅助功能权限，无法读取选中文字：请在 设置 → 权限 中授权后重试"。
   两种都**不**自动执行，**绝不**把旧剪贴板内容当作选区翻译。
7. 预填只写输入框并按选中项执行一次，不改动历史使用记录与"最近使用"面板。

## 边界与失败态

| 场景 | 表现 |
| --- | --- |
| 热键留空 | 不注册该热键，其它热键不受影响 |
| 热键与唤起键/通用动作键重复 | 回退默认值，仍冲突再退备用键位，全冲突则不绑定 |
| 按热键时无选中文本 | 打开搜索框、只填 `翻译 `，提示"没有抓到选中的文本"；不翻译旧剪贴板 |
| macOS 未授予辅助功能 | 打开搜索框、只填 `翻译 `，提示"缺少辅助功能权限……"；不发 `CGEvent`、不改剪贴板 |
| Windows（无权限模型） | `permissions::accessibility_trusted()` 恒为 true，永不出现上面那条提示 |
| 选中文本超长（> 8 KiB） | 截断并提示已截断，不让一次按键把整篇文档塞给模型 |
| 未配置模型 / 未安装 translate 插件 | 沿用现有失败路径：结果区明确报"未配置模型：请在 设置 → 模型 中添加模型" |
| 插件返回非 JSON | 沿用现有兜底：原样展示模型输出 + 原文，不吞结果 |
| 全屏覆盖层（截图/取色）进行中 | 沿用 `show_main` 的既有守卫，不弹搜索框 |

## 涉及文件

- `crates/core/src/config.rs`（字段、按平台默认值、`normalize_selection_translate`、单测）
- `crates/app/src/hotkey.rs`（第三类热键注册与 `unbind` 清理、`current_st()`）
- `crates/app/src/universal.rs`（权限前置检查、抓取、基线比较、预填并直译、截断、`PrefillIssue`）
- `crates/app/src/winclip.rs`（`send_chord` 发送前释放修饰键；macOS `post_cmd_key` 只带 Cmd）
- `crates/app/src/windows.rs`（`show_main_prefill`：显示并向主窗口推 `main:prefill` + `reason`）
- `crates/app/src/commands.rs`（`SettingsPatch.selection_translate_hotkey`、重绑判定）
- `crates/app/src/lib.rs`（启动日志里的热键摘要）
- `frontend/app.js`（`main:prefill` 监听：写入输入框 + 按 `reason` 分文案 + 条件执行）
- `frontend/settings.html` / `settings.js` / `locales/{zh-CN,en-US}.json`（热键行与文案、
  三个热键输入框的占位符平台装饰）
- `plugins/translate/main.js`（重写 `SYSTEM_PROMPT`）
- `docs/architecture.md`、`docs/help.zh-CN.md`、`docs/help.en-US.md`、`docs/macos-parity-todo.md`
- `.agents/notes/implemented/feature/2026-12-15-selection-translate-hotkey.md`

## 验收标准

1. 设置 → 常规 → 启动器 出现「划词翻译热键」输入框，Windows 默认显示 `Ctrl+Alt+T`
   （macOS 默认 `CmdOrCtrl+Alt+T`，展示层装饰成 `Command+Option+T`），可录入组合键可清空。
2. 在记事本里选中一句英文，按 `Ctrl+Alt+T`：搜索框打开，输入框显示 `翻译 <该句>`，结果区
   直接出现中文译文（无需再回车、无需点菜单）。
3. 不选中任何文字按 `Ctrl+Alt+T`：搜索框打开并提示"没有抓到选中的文本"，不出现任何译文。
4. 把划词翻译热键改成与唤起热键相同再保存：保存后热键被归一为不冲突的值，按下去仍有反应。
5. 新提示词下，`翻译 hello` 仍返回词典卡片；`翻译 你好世界` 一次往返即返回句子译文
   （不再靠二次重试纠正）。
6. `cargo test --workspace`、`node --check frontend/app.js`、`node --check frontend/settings.js`、
   `node scripts/check-frontend.js`、`node scripts/check-i18n.js` 全部通过。
7. `efto-cli plugin-run translate 翻译 "<句子>" --json` 能取得译文，且日志里不再出现
   "翻译结果不是预期 JSON"。
8. 缺少辅助功能权限时（macOS）提示"缺少辅助功能权限……"而不是"没有抓到选中的文本"；
   Windows 上永不出现该提示（无权限模型，恒视为已授权）。

## 验证

验证环境：Windows 10，`scripts/cargo.ps1 -Cmd "build -p efto-app"` 后启动 `target\debug\efto.exe`；
真实按键用 `keybd_event` 注入（`Ctrl+Alt+T` / `Ctrl+Alt+Space`），真实选区取记事本里 `Ctrl+A` 后的整行文本，
判据取 `~/.efto/efto.log`、剪贴板实际内容与 efto 窗口截图（UIA 定位窗口）。

| # | 验收标准 | 证据 |
| --- | --- | --- |
| 1 | 设置页出现划词翻译热键、默认 `Ctrl+Alt+T` | 设置 → 常规 → 启动器，在「通用动作热键」下方出现「划词翻译热键」一行，标签、说明与输入框值 `Ctrl+Alt+T` 均正确；启动日志同时打出 `划词翻译热键已绑定: Ctrl+Alt+T` 与就绪行 `划词翻译 Ctrl+Alt+T` |
| 2 | 选中文字按热键直接出译文 | 记事本 `sel.txt` 全选后按 `Ctrl+Alt+T`：搜索框输入框显示 `翻译 The meeting has been put off until next Thur…`，结果区三行依次为「会议已推迟到下周四。（译文）」「The meeting has been put off until next Thursday.（原文）」「put off 在此意为推迟、延期，后接时间用 until.（注释）」，不需要回车也不需要点菜单 |
| 3 | 无选区时提示且不翻旧剪贴板 | 光标移到文末（无选中）后先把剪贴板置为 `OLD-CLIPBOARD-CONTENT`，再按 `Ctrl+Alt+T`：剪贴板按键后仍是 `OLD-CLIPBOARD-CONTENT`（未被改写，说明确实没抓到选区），搜索框只填 `翻译 `、结果区停留在插件行、**没有**任何译文输出，未把旧剪贴板当作选区翻译 |
| 4 | 冲突键位被归一 | `cargo test -p efto-core config::tests::selection_translate_hotkey_normalizes` 覆盖三级回退（原值 → 默认值 → 备用键位 → 置空）；`tool_hotkey_drops_selection_translate_conflict` 覆盖单项热键让位。默认值按平台分：Windows `Ctrl+Alt+T`、macOS `CmdOrCtrl+Alt+T`（`global-hotkey` 在 mac 上把 `CmdOrCtrl` 解析为 SUPER 即 Command，`Ctrl` 则仍是 Control） |
| 5 | 新提示词形态判定 | `efto-cli plugin-run translate` 实跑：`hello`/`chat`/`take off` → 词典卡片（音标 + 词性 + 英英释义 + 中文释义 + 例句）；`你好世界`/`早上好`/整句英文 → 句子译文（译文 + 原文 + 注释）。`你好世界` 一次往返即判成句子（`looksLikeSentence` 对 4 个中文字符返回 false，说明没走二次重试） |
| 6 | 门禁全过 | `cargo test -p efto-core config::` 22 项、`cargo test -p efto-app universal` 5 项（含 `prefill_issues_have_distinct_reasons`）、`cargo test --workspace` 130 + 281 + 48 全通过；`node --check` 两份 JS、`check-frontend.js` 通过、`check-i18n.js` OK（524 keys × 2 语言） |
| 7 | CLI 取译文且日志无"不是预期 JSON" | 三次 `cli plugin-run translate 翻译 <文本> --json` 均 `ok: true`、`errors: 0`、`logs: []`，`[plugin-log:error]` 一条都没有 |
| 8 | 权限缺失与没选区不混淆 | 代码侧：`translate_selection` 在任何抓取动作**之前**查 `permissions::accessibility_trusted()`，缺权限时直接带 `PrefillIssue::NoPermission` 返回，不发 `CGEvent`。单测 `prefill_issues_have_distinct_reasons` 断言两个 reason 字符串不同。Windows 侧实测：无选区按热键，剪贴板未被改写（仍为 `OLD-CLIPBOARD-CONTENT`）、输入框只填 `翻译 `、无译文输出，**没有**出现权限提示（`accessibility_trusted()` 在 Windows 恒为 true）。macOS 未授权场景需真机验证 |

### 实现中发现的既有缺陷（本次一并修复）

**按住 Alt 时注入的 Ctrl+C 会变成 Ctrl+Alt+C，目标应用根本不复制。**

`winclip::send_chord` 原来只发「Ctrl down → vk down/up → Ctrl up」，而通用动作 `Ctrl+Alt+Space`
与划词翻译 `Ctrl+Alt+T` 都是三键组合，回调执行时用户手指仍按着 Alt。隔离实验（记事本已全选）：

| 实验 | 剪贴板结果 |
| --- | --- |
| 置哨兵 → 按住 Alt 期间发 Ctrl+C | `SENTINEL` 未变（**没复制**） |
| 置哨兵 → 修饰键全部释放后发 Ctrl+C | 取到选中句子 |

同一实验也确认了**既有通用动作同样受影响**：真实按 `Ctrl+Alt+Space` 后动作窗口的"选中的内容"
显示的是哨兵值 `SENTINEL2`，而不是选中的句子。

修复：`send_chord` 在发送前先补发一组修饰键 keyup（Alt/Shift/Win），macOS 侧 `post_cmd_key`
只带 `MaskCommand`、不带 Option。修复后同一实验通过（剪贴板被改写为选中的句子）。

**没有为这条缺陷补单测**：它依赖真实 Win32 键状态与前台窗口，`SendInput` 在单测进程里没有
可观察的真值，只能在 GUI 用真实按键验证（上表第 2、3 条即是修复后的复测结果）。

### 没验证

- toast 文案未截到图：2600ms 内脚本切回前台与截图两次都错过窗口期。但两个分支的
  **可观察后果**都已验证——输入框只有触发词、且未自动执行（第 3 条）；自动执行与 toast
  由同一个 `reason` 值控制，`prefill_issues_have_distinct_reasons` 断言两个 reason 不同。
- macOS 侧全部未验证：默认键位（`CmdOrCtrl`→Command）、未授权提示、`post_cmd_key` 只带
  `MaskCommand` 是否真能压住物理按住的 Option。`CGEventFlags` 与物理修饰键的交互我只有
  推理没有证据，必须在真机用三组对照确认（细节见 `docs/macos-parity-todo.md` 该行）。
- 超长选区（> 8192 字符）的截断只在单测层面验证（`clip_trims_and_caps_selection`），
  没有在真实窗口里选一整篇文档按压测。
- 设置页改动热键后即时重绑未在 GUI 点验（保存路径已由 `set_settings` 的重绑判定覆盖，
  且 `hotkey::rebind` 的 `current_st()` 参与变化比较）。

## 开放问题

| # | 问题 | 结论 | 理由 |
| --- | --- | --- | --- |
| 1 | 新热键还是复用通用动作菜单 | 新增独立热键（Windows `Ctrl+Alt+T` / macOS `CmdOrCtrl+Alt+T`） | 用户明确要"按一下就出译文"；复用菜单多两跳 |
| 2 | 抓到文本后自动执行还是等回车 | 自动执行 | 一键到底；输入框仍填 `翻译 <文本>` 供改词重翻 |
| 3 | 没抓到选区时 | 判为失败并提示，不翻旧剪贴板 | 旧内容与本次选区无关，误翻译比不翻更糟 |
| 4 | 提示词改造范围 | 只重写 `SYSTEM_PROMPT`，保留双形态与二次重试 | 风险最小；改 schema 会连带改变词典卡片观感 |
| 5 | 空热键语义 | 等于不绑定，不报错 | 与单项热键"留空表示不绑定"一致 |
| 6 | 默认值写法 | 按平台分：Windows `Ctrl+Alt+T`，macOS `CmdOrCtrl+Alt+T` | 统一写 `CmdOrCtrl` 会让 Windows 设置页显示适配层语法，用户看不懂 |
| 7 | 缺权限时怎么表现 | 独立的 `no_permission` 原因 + 明确提示，不走"没抓到选区" | 否则用户会以为自己没选中，反复重选 |
