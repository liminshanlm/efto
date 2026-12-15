# 划词翻译热键与翻译提示词按第一性重写

- **Date**: 2026-12-15
- **Status**: done
- **相关**: `docs/specs/2026-12-15-selection-translate-hotkey.md`、`plugins/translate/main.js`、
  `docs/architecture.md` §通用动作、`docs/macos-parity-todo.md`、
  `.agents/notes/implemented/bug-fix/2026-12-15-modifier-key-blocks-send-copy.md`

## 为什么这么改

用户提了两条：优化翻译提示词、任意窗口选中文字按热键打开搜索框翻译。两条其实是同一个问题——
翻译入口太远。原来必须"选中 → `Ctrl+Alt+Space` → 在菜单里点翻译"，两次多余交互只是为了复用
已有实现，不是需求本身。

## 关键决策

**抓取方式沿用 `SendInput` 发 `Ctrl+C` + 读剪贴板，不引入键盘钩子或 UI Automation。**
代价是要靠"按键前后剪贴板文本是否变化"判断有没有抓到选区，收益是不新增 Win32 依赖、
不改 `docs/architecture.md` 已确立的抓取口径、macOS 也能共用同一套语义（`CGEvent`）。

**空选区判为失败，不翻旧剪贴板。** 这是刻意的选择：剪贴板里的旧内容和这次按键没有关系，
拿它出译文比不出更糟——用户会以为翻译错了。代价是按热键前若刚好复制过东西，需要先重新选中。

**自动执行只在"抓到了文本 + 唯一命中是插件行"时触发。** 不无条件执行 `hits[0]`，因为
`翻译 <文本>` 的搜索结果可能不止一条（插件行 + 网页搜索兜底 + 其它插件），盲执行会把文字
送到错误的处理器。这条限制让"没抓到选区"时绝不误触发一次模型调用。

**热键冲突用三级回退而不是报错。** 全局热键注册失败在界面上没有落点（设置页只能显示保存成功），
所以归一阶段就要把冲突消化掉：原值 → 默认值 → 备用键位 → 置空。
置空是明确的"不绑定"，与单项热键"留空表示不绑定"一致。

**默认值按平台分，不统一写 `CmdOrCtrl`（第二轮修正）。** 第一版把默认值直接写成
`CmdOrCtrl+Alt+T`，理由是 `global-hotkey` 会把 `CmdOrCtrl` 在 mac 上解析成 SUPER（Command）、
在 Windows 上解析成 CONTROL，一条常量两边都合适。但实测截图暴露了问题：**Windows 设置页的
输入框原样显示 `CmdOrCtrl+Alt+T`**——那是适配层语法，用户看不懂。改成 `#[cfg(windows)]`
`Ctrl+Alt+T`、`#[cfg(not(windows))]` `CmdOrCtrl+Alt+T`，两平台各自显示用户能读的写法。
这类"技术上能跑但展示不对"的问题，只有把界面截出来看才会发现。

**先查权限再抓取（第二轮补上）。** 第一版直接进抓取流程，在 mac 上未授予辅助功能时，
`CGEvent` 一个都不发、剪贴板不变，于是"剪贴板没变"判据得出"没抓到选区"——**把"没授权"
谎报成"没选中"**，用户会去反复重选文字。修法是在 `translate_selection` 开头、
`read_clipboard_text()` 之前查 `permissions::accessibility_trusted()`，缺权限直接带
`PrefillIssue::NoPermission` 返回。两者必须给不同 reason 字符串（`no_selection` /
`no_permission`），前端据此给不同文案：前者"没有抓到选中的文本"，后者"缺少辅助功能权限，
请在 设置 → 权限 中授权后重试"。Windows 上 `accessibility_trusted()` 恒为 true，永不误报。

## 提示词：三个真实缺陷

1. **判据选错了。** 原来用"能不能查到词典条目"判 word/sentence，模型在回答前无法验证这个
   前提，只能靠猜。实测「你好世界」被判成 `Hello, World · phrase`，靠客户端
   `looksLikeSentence` 追加一轮模型往返才纠正。改成"用户拿这段文字要干什么"并给出模型能从
   输入字面直接验证的规则（字数、词数、标点），一次判对。
2. **自相矛盾。** 「英式美式相同就只填 `phonetic_uk`」与「所有字段都必须出现」同时成立时无解。
   现在前者补上"另一项留空字符串"，两句话才自洽。
3. **没有"不编"约束。** 音标和英英释义是最容易编对得像、实际错的项。加一节明确要求：
   拿不准就留空，宁可不给也不凑数。

另外把"误译"从模糊的"意译不要直译"换成四条可核查的判据（信息完整 / 语域一致 / 不加不改 /
是目标语言里正常人会说的话），并固定首行是可直接复制的结果。

## 踩过的坑

**（最重要）按住 Alt 时注入的 Ctrl+C 变成 Ctrl+Alt+C，目标应用根本不复制。**
第一次真实按键复测，搜索框只填了「翻译 」——看起来像"没抓到选区"，实际是 `winclip::send_chord`
只发「Ctrl down → vk down/up → Ctrl up」，而热键回调执行时用户手指仍按着 Alt。隔离实验证实：

- 记事本全选后，按住 Alt 期间发 Ctrl+C → 剪贴板哨兵值不变（没复制）；
- 修饰键全部释放后发 Ctrl+C → 正常取到选中句子。

**这个缺陷不是本次引入的**：真实按 `Ctrl+Alt+Space` 调既有通用动作，动作窗口"选中的内容"
显示的是哨兵值而不是选中的句子，说明通用动作一直有这个毛病，只是没人往"热键三键组合 + 合成
Ctrl+C"这条组合上想。修复是在 `send_chord` 发送前先补发一组修饰键 keyup（Alt/Shift/Win），
macOS 的 `post_cmd_key` 只带 `MaskCommand` 不带 Option。修复后同一实验通过。

教训：模拟按键这类路径，"代码看起来对"和"真的能取到数据"之间隔着一层真实键状态。
凡是合成输入，必须用真实前台窗口 + 真实按键验证，不能只靠单测算参数。

**第一版判定规则把 `hello` 判成了句子。** 我加了"问候语 → sentence"，结果 `hello`、`你好`
这类单词查询也命中，用户失去音标和例句——比原来更差。修正为把"单个英文词 / 1~2 个中文字
→ word"放在规则第一条、优先级最高，问候语规则限定在"完整可独立使用的成句表达"（`早上好`、
`Thank you`），词条查询才恢复正常。这条只能靠实际跑模型发现，静态看规则是自洽的。

**CLI 会把长输出行截断成 `…`。** `cli plugin-run --json` 的 `lines` 里每行的 JSON 超过阈值
就被截，`ConvertFrom-Json` 直接失败（`Unterminated string`）。核验输出内容要用正则提取字段，
不要指望整行能反序列化。

**主窗口失焦会自动隐藏，脚本退出就看不到截图。** 验证 GUI 时必须把"按键 → 等待 → 切回 efto
前台 → 截图"放在同一个脚本里完成；分两步做，第二步截图时窗口已经被 `hide_on_blur` 收起来了。

## 验证到什么程度

- `cargo test -p efto-core config::` 22 项通过（含 `selection_translate_hotkey_normalizes`
  覆盖三级回退、`tool_hotkey_drops_selection_translate_conflict`）。
- `cargo test -p efto-app universal` 5 项通过（含 `prefill_carries_trigger_and_text`、
  `clip_trims_and_caps_selection` 覆盖 8192 字符截断与省略号、
  `prefill_issues_have_distinct_reasons` 断言两个 reason 字符串不同）。
- `cargo test --workspace` 130 + 281 + 48 全通过；`node scripts/check-i18n.js` 524 keys。
- 提示词实跑四种输入核对形态：`hello`/`chat`/`take off` → 词典卡片（音标+释义+例句），
  `你好世界`/`早上好`/整句英文 → 句子译文（译文+原文+注释）。
- **GUI 真实按键端到端通过**（修复修饰键缺陷后）：记事本全选 → `Ctrl+Alt+T` → 搜索框输入框
  显示 `翻译 The meeting has been put off until next Thur…`，结果区直接出译文/原文/注释。
- 空选区边界通过：剪贴板置哨兵后无选区按热键，剪贴板未被改写、输入框只填 `翻译 `、
  未自动执行、无译文输出；Windows 上**没有**出现权限提示（`accessibility_trusted()` 恒为 true）。
- 设置页通过：常规 → 启动器 出现「划词翻译热键」行，**Windows 显示 `Ctrl+Alt+T`**
  （第一版显示 `CmdOrCtrl+Alt+T` 已修正）。
- **没验证**：
  - toast 文案没截到图（2600ms 窗口期错过两次），但两个分支的可观察后果已验证——输入框
    只有触发词且未自动执行；reason 字符串的区分由单测断言。
  - **macOS 全部未验证**：默认键位解析、未授权提示、`MaskCommand` 能否压住物理按住的
    Option 都只有推理没有证据。`CGEventFlags` 与物理修饰键的交互必须在真机用三组对照确认
    （详见 `docs/macos-parity-todo.md` 该行：C 组必须复制失败才能证明 flags 生效）。
  - 超长选区截断只在单测层面。
