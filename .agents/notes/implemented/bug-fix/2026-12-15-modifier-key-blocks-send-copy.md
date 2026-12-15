# 修复：按住修饰键时注入的 Ctrl+C 抓不到选区

- **Date**: 2026-12-15
- **Status**: done
- **相关**: `docs/specs/2026-12-15-selection-translate-hotkey.md` §实现中发现的既有缺陷

## 现象

真实按下通用动作热键 `Ctrl+Alt+Space` 后，动作窗口的"选中的内容"显示的是剪贴板里的**旧内容**
（实验里是哨兵值 `SENTINEL2`），而不是用户刚选中的文字。表现为"划词不生效"。

## 根因

`crates/app/src/winclip.rs` 的 `send_chord` 只发四个事件：`Ctrl down → vk down → vk up → Ctrl up`。
热键回调是在用户**还按着 Alt** 时执行的（`Ctrl+Alt+Space`、`Ctrl+Alt+T` 都是三键组合），
此时补发的 `Ctrl down` 与物理按住的 Alt 叠加，目标应用收到的是 `Ctrl+Alt+C`——
不是复制命令，所以剪贴板不变。

隔离实验（记事本已全选，剪贴板先置哨兵）：

| 条件 | 结果 |
| --- | --- |
| 按住 Alt 期间发 Ctrl+C | 哨兵未变（没复制） |
| 修饰键全部释放后发 Ctrl+C | 取到选中句子 |

## 修法

`send_chord` 在发送前先补发一组修饰键 keyup（Alt / Shift / Win），再发 Ctrl 组合。
只释放不补按：用户真实松手时的 keyup 是空操作，不会留下卡住的修饰键。
macOS 侧 `post_cmd_key` 只设 `MaskCommand`，不把 Option 带进合成事件。

## 影响面

- 通用动作（`universal::capture`）：**修复前一直有此缺陷**，只是被"有时能抓到"掩盖
  （用户恰好在热键释放后才松手时能成功）。
- 划词翻译（`universal::translate_selection`）：新功能直接受益。
- 粘贴回前台（`send_paste`）：同一条路径，`Ctrl+Alt+V` 同样不会触发粘贴，一并修复。

## 验证

- 修复后真实按键：`Ctrl+Alt+T` → 剪贴板被改写为选中的句子 → 搜索框出译文（截图与日志见 spec）。
- **没有单测**：`SendInput` 依赖真实 Win32 键状态与前台窗口，单测进程里没有可观察的真值。
  这条只能靠 GUI 真实按键验证，已在 spec 验证表第 2、3 条记录。
