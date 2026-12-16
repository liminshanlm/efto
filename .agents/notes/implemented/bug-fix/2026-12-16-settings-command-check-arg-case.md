# 修复：设置页命令分组「检测」按钮报 command_check missing required key customArgs

- **Date**: 2026-12-16
- **Status**: done
- **相关**: 命令执行（`crates/core/src/exec.rs::probe_command_shell`）

## 现象

设置 → 命令 → Shell 路径旁的「检测」按钮，无论填什么都弹红色 toast：

```
检测失败：invalid args `customArgs` for command `command_check`: command command_check missing required key customArgs
```

## 根因

`frontend/settings.js` 调 `invoke('command_check', {...})` 时把第四个参数写成了
`custom_args`，而 Tauri 2 的 `#[tauri::command]` 默认把 Rust 参数名转成 **lower camelCase**
（`tauri-macros` 的 `ArgumentCase::Camel`，`to_lower_camel_case()`）。所以宿主等的键是
`customArgs`，前端传的 `custom_args` 被当作不认识的键忽略，缺参直接反序列化失败。

同一批参数里 `shell` / `path` / `distro` 都是单词，恰好不受影响，只有 `custom_args` 踩到。
这是接口层命名不一致，`probe_command_shell` 本身工作正常。

## 修法

只改前端一个键名：`custom_args:` → `customArgs:`。Rust 侧 `command_check` 签名与
`Settings` 里的 `command_custom_args`（序列化字段名，属于另一条 `snake_case` 契约）都不动。

## 验证

- `node scripts/check-frontend.js`：通过（前端守卫）。
- `node scripts/check-i18n.js`：OK（524 keys）。
- 一次性扫描脚本遍历 `frontend/*.js` 里 66 处 `invoke('cmd', {...})` 调用的顶层参数名，
  修复后无任何含下划线的键；把改动回滚成反例时该脚本能报出
  `settings.js:1498 invoke('command_check') 顶层参数含下划线: custom_args`。
- GUI 实测（重构后 `target/debug/efto.exe`，2026-12-16 11:39）：设置 → 常规 → 命令执行，
  Shell 保持默认 PowerShell，点「检测」→ toast 显示「检测通过：efto-command-check」，
  不再出现 `missing required key customArgs`。
- 注意：前端资源在构建期嵌入二进制，改完必须重新构建并重启程序才生效；
  旧实例还在跑时启动新 exe，单实例插件会把启动转交给旧进程，表现为"改了没反应"。
