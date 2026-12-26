//! 插件脚手架（纯文本生成 + 目录检查）。
//!
//! `efto-cli plugin-init` 用它生成最小可运行插件：清单、TS 示例、SDK 类型引用与说明。
//! **不依赖 Node**：TS 由宿主内嵌的 SWC 类型剥离直接执行；logo.png 由 app crate 生成
//! （core 不依赖 image）。

use std::path::Path;

use crate::error::CoreError;

/// 由目录名或用户输入导出一个插件名（清单 `name` 的唯一标识）。
///
/// 规则：取最后一段路径、小写化、非字母数字（含中文）保留、其余折成 `-`，首尾 `-` 去掉；
/// 空结果回落 `my-plugin`。与注册表的 id 归一化（`sanitize_key` 风格）保持一致。
pub fn plugin_name_from_dir(dir: &str) -> String {
    // 同时按 `/` 与 `\` 切：插件名派生不该随宿主平台变（macOS 上把 Windows
    // 路径 `C:\Users\a\My First Plugin` 当整段，会导出 `c-users-a-my-first-plugin`）。
    let base = dir
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .to_string();
    let mut out = String::new();
    let mut last_dash = true;
    for ch in base.trim().chars().flat_map(|c| c.to_lowercase()) {
        if ch.is_alphanumeric() {
            out.push(ch);
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "my-plugin".to_string()
    } else {
        trimmed
    }
}

/// 生成脚手架文件列表：`(相对路径, 内容)`。
///
/// 内容里刻意只放**类型剥离支持**的 TypeScript（注解 / interface / 泛型），
/// 不用 enum / namespace 值 / 装饰器 —— 那些在运行时会被明确拒绝。
pub fn scaffold_files(name: &str, title: &str, description: &str) -> Vec<(String, String)> {
    let manifest = format!(
        r#"{{
  "name": "{name}",
  "version": "0.1.0",
  "description": "{description}",
  "main": "main.ts",
  "logo": "logo.png",
  "cmds": [
    {{ "label": "{title}", "cmd": "{name}" }}
  ]
}}
"#,
        name = json_escape(name),
        description = json_escape(description),
        title = json_escape(title),
    );

    let main_ts = format!(
        r#"// efto 插件示例（TypeScript，只做类型剥离，不需要 Node/tsc）。
//
// 运行：把本目录加入 设置 → 插件 → 导入，或放到 EFTO_PLUGIN_DIRS 里。
// 调试：efto-cli plugin-check {name}  /  efto-cli plugin-dev {name}
//
// 支持：注解、interface、type、泛型、as、非空断言；
// 不支持（会明确报错）：enum、带值的 namespace、装饰器、参数属性、JSX。

/** 插件被唤起时拿到的信息。 */
interface EnterInfo {{
  /** 命中的关键字（cmds[].cmd） */
  code: string;
  /** 关键字之后的输入 */
  payload: string;
}}

const PLUGIN_TITLE = '{title}';

function greet(info: EnterInfo): string {{
  const what: string = info.payload.trim() || '世界';
  return PLUGIN_TITLE + '：你好，' + what;
}}

// 主入口：回车唤起后把一行结果内联到搜索框下方。
exports.onPluginEnter = function (info: EnterInfo): void {{
  const text: string = greet(info);
  efto.output([
    {{ title: text, subtitle: '来自 {name}', copy: text }}
  ]);
}};
"#,
        name = name,
    );

    let readme = format!(
        r#"# {title}

{description}

## 文件

- `efto-plugin.json` — 插件清单（`name` 是唯一标识，`cmds[].cmd` 是唤起关键字）
- `main.ts` — 后端入口（TypeScript，仅类型剥离，不需要 Node）
- `logo.png` — 插件图标（正方形透明底圆角）
- `efto.d.ts` — SDK 类型引用（指向宿主的 `plugin-sdk/efto.d.ts`，仅供编辑器提示）

## 调试

```powershell
efto-cli plugin-check {name}          # 清单 + 转译校验
efto-cli plugin-dev {name}            # 监听改动、校验通过后替换实例
efto-cli plugin-run {name} {name} hi  # 跑一次并看输出
```
"#,
        title = title,
        description = description,
        name = name,
    );

    vec![
        ("efto-plugin.json".to_string(), manifest),
        ("main.ts".to_string(), main_ts),
        ("README.md".to_string(), readme),
        (
            "efto.d.ts".to_string(),
            "// 宿主 SDK 类型：仅编辑器提示用；运行时由宿主注入 efto 全局。\n\
             // 完整定义见 efto 仓库的 plugin-sdk/efto.d.ts（本文件只是引用说明）。\n\
             /// <reference path=\"../../plugin-sdk/efto.d.ts\" />\n"
                .to_string(),
        ),
    ]
}

fn json_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// 检查目标目录是否可用于初始化：不存在或为空目录才允许。
///
/// 非空目录**拒绝覆盖**（列出前几个已存在的条目），返回 Err。
pub fn ensure_empty_target(dir: &Path) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    if !dir.is_dir() {
        return Err(format!("目标已存在且不是目录: {}", dir.display()));
    }
    let mut entries: Vec<String> = Vec::new();
    let rd = std::fs::read_dir(dir).map_err(|e| CoreError::Io {
        path: dir.to_path_buf(),
        source: e,
    }
    .to_string())?;
    for de in rd.flatten() {
        entries.push(de.file_name().to_string_lossy().to_string());
        if entries.len() >= 5 {
            break;
        }
    }
    if entries.is_empty() {
        return Ok(());
    }
    Err(format!(
        "目标目录非空，拒绝覆盖: {}（已有: {} …）",
        dir.display(),
        entries.join(", ")
    ))
}

/// 写入脚手架文件（调用方应先用 [`ensure_empty_target`] 检查）。
pub fn write_scaffold(dir: &Path, files: &[(String, String)]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("创建目录失败: {e}"))?;
    for (rel, content) in files {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&path, content.as_bytes())
            .map_err(|e| format!("写入 {} 失败: {e}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_name_from_dir_is_safe_and_keeps_letters() {
        assert_eq!(plugin_name_from_dir("C:\\Users\\a\\My First Plugin"), "my-first-plugin");
        assert_eq!(plugin_name_from_dir("/tmp/demo"), "demo");
        assert_eq!(plugin_name_from_dir("hello_World"), "hello-world");
        assert_eq!(plugin_name_from_dir("   "), "my-plugin");
        // 中文名保留
        assert_eq!(plugin_name_from_dir("我的插件"), "我的插件");
        // 连续分隔符折叠为一个
        assert_eq!(plugin_name_from_dir("a@@@b"), "a-b");
    }

    #[test]
    fn scaffold_files_are_type_strip_only_and_self_consistent() {
        let files = scaffold_files("demo", "演示插件", "示例描述");
        let by_name: std::collections::HashMap<&str, &str> = files
            .iter()
            .map(|(p, c)| (p.as_str(), c.as_str()))
            .collect();
        assert!(by_name.contains_key("efto-plugin.json"));
        assert!(by_name.contains_key("main.ts"));
        assert!(by_name.contains_key("README.md"));
        assert!(by_name.contains_key("efto.d.ts"));
        let manifest = by_name["efto-plugin.json"];
        // 清单必须是合法 JSON，且 name / main / logo / cmds 对齐
        let v: serde_json::Value = serde_json::from_str(manifest).expect("清单应是合法 JSON");
        assert_eq!(v["name"], "demo");
        assert_eq!(v["main"], "main.ts");
        assert_eq!(v["logo"], "logo.png");
        assert_eq!(v["cmds"][0]["cmd"], "demo");
        let main_ts = by_name["main.ts"];
        // 示例必须避开会被拒绝的语法（enum / 装饰器 / JSX）
        assert!(!main_ts.contains("enum "), "示例不应含 enum");
        assert!(!main_ts.contains('@'), "示例不应含装饰器/JSX 属性");
        assert!(!main_ts.ends_with(".tsx"));
        // 含类型注解（证明是 TS 而非纯 JS）
        assert!(main_ts.contains(": string"));
        assert!(main_ts.contains("interface EnterInfo"));
    }

    #[test]
    fn ensure_empty_target_refuses_non_empty_dir() {
        let dir = tempfile::tempdir().unwrap();
        // 空目录：允许
        let empty = dir.path().join("fresh");
        assert!(ensure_empty_target(&empty).is_ok(), "不存在的目录应允许");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(ensure_empty_target(&empty).is_ok(), "空目录应允许");
        // 非空：拒绝，且不修改已有内容
        std::fs::write(empty.join("keep.txt"), b"original").unwrap();
        let e = ensure_empty_target(&empty).unwrap_err();
        assert!(e.contains("非空"), "{e}");
        assert!(e.contains("keep.txt"), "{e}");
        // 已存在内容确实没被改
        assert_eq!(std::fs::read_to_string(empty.join("keep.txt")).unwrap(), "original");
    }

    #[test]
    fn write_scaffold_creates_files_and_json_escaping_works() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("p");
        let files = scaffold_files("demo", "标题\"引用\"", "含\\反斜杠");
        write_scaffold(&target, &files).unwrap();
        for (rel, _) in &files {
            assert!(target.join(rel).is_file(), "缺少 {rel}");
        }
        // 转义后的清单仍是合法 JSON
        let text = std::fs::read_to_string(target.join("efto-plugin.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(v["cmds"][0]["label"].as_str().unwrap().contains('"'));
    }
}
