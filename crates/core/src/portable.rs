//! 配置迁移与跨平台兼容（spec 2026-12-26-settings-portability）。
//!
//! **手动离线导入导出**，不引入账户、云同步或自动安装。
//!
//! ## 白名单（可携带）
//! - 外观：`theme` / `appearance`（强调色、面板不透明度、界面缩放）/ `language`
//! - 快捷键：`hotkey` / `universal_actions_enabled` / `universal_actions_hotkey` /
//!   `selection_translate_hotkey` / `tool_hotkeys`
//! - 别名 / 固定项：`cmd_aliases`（插件命令别名）、`result_prefs`（精确别名、固定首选、隐藏）
//! - 插件清单：插件 ID + 版本（**只列清单**，不装、不下载）
//! - 界面偏好：`max_results` / `hide_on_blur` / `always_on_top` / `restore_focus_on_cancel`
//!   / `monitor_placement` / `fixed_monitor`（平台无关）
//!
//! ## 明确排除（绝不导出）
//! - **密钥**：模型 API key、`command_shell_path` 等本机可执行路径
//! - **授权**：`plugin-grants.json`（按内容摘要签发的授权）
//! - **历史**：`recent`、`usage`、`clipboard` 历史
//! - **索引**：应用索引快照、搜索词
//! - **插件私有数据**与**本机路径**（`extra_dirs` / `file_search_dirs` / `shot_dir` /
//!   `node_path` / `python_path` / `everything_es_path` / `plugin_dirs`）
//! 导出时对这些字段**根本不写入**（不是写空），并用哨兵字符串测试保证不泄漏。
//!
//! ## 导入
//! 先**预览**（新增 / 覆盖 / 冲突 / 不支持项），用户确认后才应用。
//! 平台路径与失效 ID **不自动绑定**（列为待用户映射）；快捷键冲突**跳过**；缺插件**只列清单**。
//! 未知高版本或损坏文件**拒绝**；提交前备份，写入失败**恢复原配置**。

use serde::{Deserialize, Serialize};

use crate::config::{Settings, ThemeMode};
use crate::result_prefs::ResultPrefs;

/// 导出格式版本（高版本拒绝导入）。
pub const FORMAT_VERSION: u32 = 1;

/// 一份可携带配置（白名单字段）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableConfig {
    /// 格式版本
    pub version: u32,
    /// 外观
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appearance: Option<PortableAppearance>,
    /// 快捷键
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hotkeys: Option<PortableHotkeys>,
    /// 插件命令别名
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cmd_aliases: Option<std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>>,
    /// 结果偏好（精确别名 / 固定首选 / 隐藏）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_prefs: Option<ResultPrefs>,
    /// 界面偏好（平台无关）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<PortableUi>,
    /// 插件清单（**只列 ID 与版本**，不装不下载）
    #[serde(default)]
    pub plugins: Vec<PortablePlugin>,
}

/// 可携带的外观。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableAppearance {
    #[serde(default)]
    pub theme: Option<ThemeMode>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub appearance: Option<crate::config::Appearance>,
}

/// 可携带的快捷键。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableHotkeys {
    #[serde(default)]
    pub hotkey: Option<String>,
    #[serde(default)]
    pub universal_actions_enabled: Option<bool>,
    #[serde(default)]
    pub universal_actions_hotkey: Option<String>,
    #[serde(default)]
    pub selection_translate_hotkey: Option<String>,
    #[serde(default)]
    pub tool_hotkeys: Option<std::collections::BTreeMap<String, String>>,
}

/// 可携带的界面偏好（平台无关，不涉及路径）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableUi {
    #[serde(default)]
    pub max_results: Option<usize>,
    #[serde(default)]
    pub hide_on_blur: Option<bool>,
    #[serde(default)]
    pub always_on_top: Option<bool>,
    #[serde(default)]
    pub restore_focus_on_cancel: Option<bool>,
    #[serde(default)]
    pub monitor_placement: Option<String>,
    #[serde(default)]
    pub fixed_monitor: Option<usize>,
}

/// 插件清单条目（只有 ID 与版本 —— 不给路径、不给数据）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortablePlugin {
    pub id: String,
    #[serde(default)]
    pub version: String,
}

/// 从当前设置与结果偏好导出一份可携带配置。
///
/// **只写入白名单字段** —— 密钥、授权、历史、剪贴板、索引与本机路径根本不进这个结构。
pub fn export(settings: &Settings, prefs: &ResultPrefs, plugins: &[(String, String)]) -> PortableConfig {
    PortableConfig {
        version: FORMAT_VERSION,
        appearance: Some(PortableAppearance {
            theme: Some(settings.theme),
            language: Some(format!("{:?}", settings.language)),
            appearance: Some(settings.appearance.clone()),
        }),
        hotkeys: Some(PortableHotkeys {
            hotkey: Some(settings.hotkey.clone()),
            universal_actions_enabled: Some(settings.universal_actions_enabled),
            universal_actions_hotkey: Some(settings.universal_actions_hotkey.clone()),
            selection_translate_hotkey: Some(settings.selection_translate_hotkey.clone()),
            tool_hotkeys: Some(settings.tool_hotkeys.clone()),
        }),
        cmd_aliases: Some(settings.cmd_aliases.clone()),
        result_prefs: Some(prefs.clone()),
        ui: Some(PortableUi {
            max_results: Some(settings.max_results),
            hide_on_blur: Some(settings.hide_on_blur),
            always_on_top: Some(settings.always_on_top),
            restore_focus_on_cancel: Some(settings.restore_focus_on_cancel),
            monitor_placement: Some(settings.monitor_placement.as_str().to_string()),
            fixed_monitor: Some(settings.fixed_monitor),
        }),
        plugins: plugins
            .iter()
            .map(|(id, version)| PortablePlugin {
                id: id.clone(),
                version: version.clone(),
            })
            .collect(),
    }
}

/// 导入解析失败原因（未知高版本 / 损坏文件都拒绝）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// JSON 解析失败（损坏文件）
    Malformed(String),
    /// 格式版本高于当前（未知高版本）
    UnsupportedVersion { got: u32, max: u32 },
    /// 版本号缺失
    MissingVersion,
}

impl ImportError {
    pub fn message(&self) -> String {
        match self {
            ImportError::Malformed(w) => format!("配置文件损坏或格式不对: {w}"),
            ImportError::UnsupportedVersion { got, max } => {
                format!("配置来自更高版本（版本 {got}，本机只支持到 {max}），拒绝导入")
            }
            ImportError::MissingVersion => "配置缺少版本号，拒绝导入".into(),
        }
    }
}

/// 解析导入的原文：校验 JSON、版本号（未知高版本拒绝）。
pub fn parse_import(text: &str) -> Result<PortableConfig, ImportError> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| ImportError::Malformed(e.to_string()))?;
    let version = value
        .get("version")
        .and_then(|v| v.as_u64())
        .ok_or(ImportError::MissingVersion)? as u32;
    if version > FORMAT_VERSION {
        return Err(ImportError::UnsupportedVersion {
            got: version,
            max: FORMAT_VERSION,
        });
    }
    serde_json::from_value(value).map_err(|e| ImportError::Malformed(e.to_string()))
}

/// 非白名单字段名（导入时若出现，列为「不支持 / 待映射」，**不应用**）。
///
/// 这些正是导出时被排除的东西：本机路径、密钥、授权、历史、索引、插件私有数据。
pub const NON_PORTABLE_FIELDS: &[&str] = &[
    "models",
    "node_path",
    "python_path",
    "everything_es_path",
    "extra_dirs",
    "file_search_dirs",
    "plugin_dirs",
    "shot_dir",
    "scan_roots",
    "command_shell_path",
    "api_key",
    "grants",
    "history",
    "clipboard",
    "index",
];

/// 从原文里找出「不属于白名单」的顶层字段（用于导入预览的不支持项）。
///
/// 这些项**不会被应用** —— 它们要么是本机路径（需用户自己映射），要么是绝不该携带的敏感数据。
pub fn non_portable_fields(text: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(obj) = value.as_object() else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for key in obj.keys() {
        // 白名单里的顶层字段
        let allowed = matches!(
            key.as_str(),
            "version" | "appearance" | "hotkeys" | "cmd_aliases" | "result_prefs" | "ui" | "plugins"
        );
        if !allowed && NON_PORTABLE_FIELDS.contains(&key.as_str()) {
            out.push(key.clone());
        }
    }
    out.sort();
    out
}

/// 预览里的一项（新增 / 覆盖 / 冲突 / 不支持）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewItem {
    /// 分类：`appearance` / `hotkey` / `alias` / `pin` / `hide` / `ui` / `plugin`
    pub kind: String,
    /// 项名（字段名或 ID）
    pub name: String,
    pub action: PreviewAction,
    /// 说明（冲突 / 不支持的原因；待映射提示）
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewAction {
    /// 新增（本机没有）
    Add,
    /// 覆盖（本机有且值不同）
    Overwrite,
    /// 相同（无需改动）
    Same,
    /// 冲突（快捷键已被别的功能占用）→ 跳过
    Conflict,
    /// 不支持 / 失效（平台路径、失效 ID、缺插件）→ 只列出
    Unsupported,
}

/// 导入预览。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportPreview {
    pub items: Vec<PreviewItem>,
    /// 将被应用到的字段数
    pub applicable: usize,
    /// 冲突（跳过）
    pub conflicts: usize,
    /// 不支持 / 待映射
    pub unsupported: usize,
}

impl ImportPreview {
    pub fn push(&mut self, item: PreviewItem) {
        match item.action {
            PreviewAction::Add | PreviewAction::Overwrite => self.applicable += 1,
            PreviewAction::Conflict => self.conflicts += 1,
            PreviewAction::Unsupported => self.unsupported += 1,
            PreviewAction::Same => {}
        }
        self.items.push(item);
    }
}

/// 平台判定（跨平台夹具互导：路径与快捷键规则按**运行平台**判）。
pub fn is_windows() -> bool {
    cfg!(windows)
}

/// 生成导入预览：逐项判定新增/覆盖/相同/冲突/不支持。
///
/// `installed_plugins` 是本机已装插件 (id, version) 列表；`other_platform` 是文件声明的来源平台
/// （缺省视为当前平台）。
pub fn preview(
    incoming: &PortableConfig,
    settings: &Settings,
    prefs: &ResultPrefs,
    installed_plugins: &[(String, String)],
) -> ImportPreview {
    let mut p = ImportPreview::default();
    // 外观
    if let Some(a) = &incoming.appearance {
        if let Some(theme) = a.theme {
            let action = if settings.theme == theme {
                PreviewAction::Same
            } else {
                PreviewAction::Overwrite
            };
            p.push(PreviewItem {
                kind: "appearance".into(),
                name: "theme".into(),
                action,
                note: String::new(),
            });
        }
        if let Some(lang) = &a.language {
            let cur = format!("{:?}", settings.language);
            let action = if &cur == lang {
                PreviewAction::Same
            } else {
                PreviewAction::Overwrite
            };
            p.push(PreviewItem {
                kind: "appearance".into(),
                name: "language".into(),
                action,
                note: String::new(),
            });
        }
        if let Some(ap) = &a.appearance {
            let action = if &settings.appearance == ap {
                PreviewAction::Same
            } else {
                PreviewAction::Overwrite
            };
            p.push(PreviewItem {
                kind: "appearance".into(),
                name: "appearance".into(),
                action,
                note: String::new(),
            });
        }
    }
    // 快捷键：冲突跳过（不能把两个功能绑到同一个组合）
    if let Some(h) = &incoming.hotkeys {
        let mut seen: Vec<(String, String)> = Vec::new();
        if let Some(main) = &h.hotkey {
            push_hotkey(&mut p, &mut seen, "hotkey", main);
        }
        if let Some(ua) = &h.universal_actions_hotkey {
            push_hotkey(&mut p, &mut seen, "universal_actions_hotkey", ua);
        }
        if let Some(st) = &h.selection_translate_hotkey {
            push_hotkey(&mut p, &mut seen, "selection_translate_hotkey", st);
        }
        if let Some(tools) = &h.tool_hotkeys {
            for (tool, key) in tools {
                push_hotkey(&mut p, &mut seen, &format!("tool:{tool}"), key);
            }
        }
    }
    // 别名 / 固定 / 隐藏
    if let Some(prefs_in) = &incoming.result_prefs {
        for a in &prefs_in.aliases {
            let existing = prefs.aliases.iter().find(|x| x.word == a.word);
            let action = match existing {
                None => PreviewAction::Add,
                Some(x) if x.target == a.target => PreviewAction::Same,
                Some(_) => PreviewAction::Overwrite,
            };
            p.push(PreviewItem {
                kind: "alias".into(),
                name: a.word.clone(),
                action,
                note: a.target.clone(),
            });
        }
        for pin in &prefs_in.pins {
            let existing = prefs.pins.iter().find(|x| x.query == pin.query);
            let action = match existing {
                None => PreviewAction::Add,
                Some(x) if x.target == pin.target => PreviewAction::Same,
                Some(_) => PreviewAction::Overwrite,
            };
            p.push(PreviewItem {
                kind: "pin".into(),
                name: pin.query.clone(),
                action,
                note: pin.target.clone(),
            });
        }
        for id in &prefs_in.hidden {
            let action = if prefs.hidden.contains(id) {
                PreviewAction::Same
            } else {
                PreviewAction::Add
            };
            p.push(PreviewItem {
                kind: "hide".into(),
                name: id.clone(),
                action,
                note: String::new(),
            });
        }
    }
    // 界面偏好
    if let Some(ui) = &incoming.ui {
        if let Some(v) = ui.max_results {
            p.push(PreviewItem {
                kind: "ui".into(),
                name: "max_results".into(),
                action: if settings.max_results == v {
                    PreviewAction::Same
                } else {
                    PreviewAction::Overwrite
                },
                note: v.to_string(),
            });
        }
        if let Some(v) = ui.hide_on_blur {
            p.push(PreviewItem {
                kind: "ui".into(),
                name: "hide_on_blur".into(),
                action: if settings.hide_on_blur == v {
                    PreviewAction::Same
                } else {
                    PreviewAction::Overwrite
                },
                note: v.to_string(),
            });
        }
        if let Some(v) = ui.always_on_top {
            p.push(PreviewItem {
                kind: "ui".into(),
                name: "always_on_top".into(),
                action: if settings.always_on_top == v {
                    PreviewAction::Same
                } else {
                    PreviewAction::Overwrite
                },
                note: v.to_string(),
            });
        }
    }
    // 插件：缺的只列清单（不装不下载）
    for pl in &incoming.plugins {
        let have = installed_plugins.iter().find(|(id, _)| id == &pl.id);
        let item = match have {
            None => PreviewItem {
                kind: "plugin".into(),
                name: pl.id.clone(),
                action: PreviewAction::Unsupported,
                note: format!("本机没有安装（源里有 {}）——只列清单，不自动安装", pl.version),
            },
            Some((_, ver)) if *ver == pl.version => PreviewItem {
                kind: "plugin".into(),
                name: pl.id.clone(),
                action: PreviewAction::Same,
                note: String::new(),
            },
            Some((_, ver)) => PreviewItem {
                kind: "plugin".into(),
                name: pl.id.clone(),
                action: PreviewAction::Same,
                note: format!("本机版本 {ver}，配置里是 {}（不自动升级）", pl.version),
            },
        };
        p.push(item);
    }
    p
}

fn push_hotkey(p: &mut ImportPreview, seen: &mut Vec<(String, String)>, name: &str, key: &str) {
    let k = key.trim();
    if k.is_empty() {
        return;
    }
    // 同一个组合出现在两处 → 冲突（跳过）
    if seen.iter().any(|(_, s)| s.eq_ignore_ascii_case(k)) {
        p.push(PreviewItem {
            kind: "hotkey".into(),
            name: name.to_string(),
            action: PreviewAction::Conflict,
            note: format!("组合 {k} 与配置里的另一项重复，已跳过"),
        });
        return;
    }
    seen.push((name.to_string(), k.to_string()));
    p.push(PreviewItem {
        kind: "hotkey".into(),
        name: name.to_string(),
        action: PreviewAction::Add,
        note: k.to_string(),
    });
}

/// 应用导入（**只应用可应用项**：Add / Overwrite / Same 的一部分；冲突与不支持项跳过）。
///
/// 返回被跳过的项（冲突 / 不支持）供界面展示。调用方负责先备份原配置并在失败时恢复。
pub fn apply(
    incoming: &PortableConfig,
    settings: &mut Settings,
    prefs: &mut ResultPrefs,
    preview: &ImportPreview,
) -> Vec<PreviewItem> {
    let skipped: Vec<PreviewItem> = preview
        .items
        .iter()
        .filter(|i| matches!(i.action, PreviewAction::Conflict | PreviewAction::Unsupported))
        .cloned()
        .collect();
    // 外观
    if let Some(a) = &incoming.appearance {
        if let Some(theme) = a.theme {
            settings.theme = theme;
        }
        if let Some(ap) = &a.appearance {
            settings.appearance = ap.clone();
        }
        // language 由调用方按字符串解析后写回（避免把 Debug 串当语言）
    }
    // 快捷键：只写入预览里没被标为冲突的
    if let Some(h) = &incoming.hotkeys {
        let conflict = |name: &str| {
            preview
                .items
                .iter()
                .any(|i| i.kind == "hotkey" && i.name == name && i.action == PreviewAction::Conflict)
        };
        if let Some(v) = &h.hotkey {
            if !conflict("hotkey") {
                settings.hotkey = v.clone();
            }
        }
        if let Some(v) = h.universal_actions_enabled {
            settings.universal_actions_enabled = v;
        }
        if let Some(v) = &h.universal_actions_hotkey {
            if !conflict("universal_actions_hotkey") {
                settings.universal_actions_hotkey = v.clone();
            }
        }
        if let Some(v) = &h.selection_translate_hotkey {
            if !conflict("selection_translate_hotkey") {
                settings.selection_translate_hotkey = v.clone();
            }
        }
        if let Some(tools) = &h.tool_hotkeys {
            for (tool, key) in tools {
                if !conflict(&format!("tool:{tool}")) {
                    settings.tool_hotkeys.insert(tool.clone(), key.clone());
                }
            }
        }
    }
    // 别名 / 固定 / 隐藏：**保留本机冲突项**（默认合并且保留本机）→ 同名但目标不同时不覆盖
    if let Some(aliases) = &incoming.cmd_aliases {
        // 插件命令别名：按 (插件, 原词) 合并，本机已有的不覆盖（保留本机优先）。
        for (plugin, map) in aliases {
            let slot = settings.cmd_aliases.entry(plugin.clone()).or_default();
            for (cmd, alias) in map {
                slot.entry(cmd.clone()).or_insert_with(|| alias.clone());
            }
        }
    }
    if let Some(prefs_in) = &incoming.result_prefs {
        for a in &prefs_in.aliases {
            let conflict = preview.items.iter().any(|i| {
                i.kind == "alias" && i.name == a.word && i.action == PreviewAction::Overwrite
            });
            if conflict {
                continue; // 冲突保留本机
            }
            if !prefs.aliases.iter().any(|x| x.word == a.word) {
                prefs.aliases.push(a.clone());
            }
        }
        for pin in &prefs_in.pins {
            let conflict = preview.items.iter().any(|i| {
                i.kind == "pin" && i.name == pin.query && i.action == PreviewAction::Overwrite
            });
            if conflict {
                continue;
            }
            if !prefs.pins.iter().any(|x| x.query == pin.query) {
                prefs.pins.push(pin.clone());
            }
        }
        for id in &prefs_in.hidden {
            if !prefs.hidden.iter().any(|x| x == id) {
                prefs.hidden.push(id.clone());
            }
        }
    }
    // 界面偏好
    if let Some(ui) = &incoming.ui {
        if let Some(v) = ui.max_results {
            settings.max_results = v;
        }
        if let Some(v) = ui.hide_on_blur {
            settings.hide_on_blur = v;
        }
        if let Some(v) = ui.always_on_top {
            settings.always_on_top = v;
        }
    }
    skipped
}

/// 导出为 JSON 文本（带缩进）。
pub fn export_json(settings: &Settings, prefs: &ResultPrefs, plugins: &[(String, String)]) -> String {
    let cfg = export(settings, prefs, plugins);
    serde_json::to_string_pretty(&cfg).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings::default()
    }

    #[test]
    fn export_whitelists_only_portable_fields_and_leaks_no_secrets() {
        let mut s = settings();
        // 埋哨兵：密钥 / 路径 / 授权 / 历史
        s.models.push(crate::config::ModelConfig {
            id: "m1".into(),
            name: "模型".into(),
            base_url: "https://api.example.com/v1".into(),
            api_key: "SECRET-SENTINEL-KEY".into(),
            model: "gpt".into(),
        });
        s.node_path = Some("C:/SECRET/node.exe".into());
        s.extra_dirs = vec![std::path::PathBuf::from("C:/SECRET/dir")];
        s.shot_dir = Some(std::path::PathBuf::from("C:/SECRET/shots"));
        s.hotkey = "Alt+Space".into();
        s.theme = ThemeMode::Dark;
        s.cmd_aliases.insert(
            "translate".into(),
            [("翻译".to_string(), "fy".to_string())].into_iter().collect(),
        );
        let mut prefs = ResultPrefs::default();
        prefs
            .add_alias(
                "wx",
                &crate::search::SearchHit::new(
                    crate::ItemKind::App,
                    "app:aaa",
                    "微信",
                    1.0,
                    crate::search::HitPayload::Open {
                        path: "C:/a/微信.exe".into(),
                    },
                ),
            )
            .unwrap();
        prefs.hidden.push("app:bbb".into());
        let json = export_json(&s, &prefs, &[("translate".into(), "0.1.0".into())]);
        for sentinel in [
            "SECRET-SENTINEL-KEY",
            "C:/SECRET/node.exe",
            "C:/SECRET/dir",
            "C:/SECRET/shots",
        ] {
            assert!(!json.contains(sentinel), "哨兵不得出现在导出里: {sentinel}");
        }
        // 白名单字段在
        assert!(json.contains("\"hotkey\""));
        assert!(json.contains("\"wx\""));
        assert!(json.contains("translate"));
        assert!(json.contains("app:bbb"));
        // 解析回来结构正确
        let back = parse_import(&json).unwrap();
        assert_eq!(back.version, FORMAT_VERSION);
        assert_eq!(back.plugins.len(), 1);
        assert_eq!(back.plugins[0].id, "translate");
        assert_eq!(back.hotkeys.as_ref().unwrap().hotkey.as_deref(), Some("Alt+Space"));
    }

    #[test]
    fn roundtrip_between_two_isolated_configs_keeps_portable_fields() {
        // 源机器：改几个可携带字段
        let mut src = settings();
        src.hotkey = "Ctrl+Alt+Space".into();
        src.theme = ThemeMode::Light;
        src.max_results = 42;
        src.hide_on_blur = true;
        src.cmd_aliases.insert(
            "markdown".into(),
            [("md".to_string(), "mkd".to_string())].into_iter().collect(),
        );
        let mut src_prefs = ResultPrefs::default();
        src_prefs.hidden.push("app:hidden".into());
        let json = export_json(&src, &src_prefs, &[("markdown".into(), "0.3.0".into())]);
        // 目标机器：独立的一份空配置
        let mut dst = Settings::default();
        let mut dst_prefs = ResultPrefs::default();
        let incoming = parse_import(&json).unwrap();
        let pv = preview(&incoming, &dst, &dst_prefs, &[("markdown".into(), "0.3.0".into())]);
        apply(&incoming, &mut dst, &mut dst_prefs, &pv);
        // 可携带字段一致
        assert_eq!(dst.hotkey, "Ctrl+Alt+Space");
        assert_eq!(dst.theme, ThemeMode::Light);
        assert_eq!(dst.max_results, 42);
        assert!(dst.hide_on_blur);
        assert_eq!(
            dst.cmd_aliases.get("markdown").and_then(|m| m.get("md")).map(|s| s.as_str()),
            Some("mkd")
        );
        assert!(dst_prefs.hidden.contains(&"app:hidden".to_string()));
        // 未导入任何密钥 / 路径字段
        assert!(dst.models.is_empty());
        assert!(dst.node_path.is_none());
    }

    #[test]
    fn rejects_unknown_high_version_and_malformed_files() {
        // 高版本
        let e = parse_import(r#"{"version":99}"#).unwrap_err();
        assert!(matches!(e, ImportError::UnsupportedVersion { got: 99, .. }), "{e:?}");
        assert!(e.message().contains("更高版本"), "{}", e.message());
        // 缺版本
        assert!(matches!(
            parse_import(r#"{"hotkeys":{}}"#).unwrap_err(),
            ImportError::MissingVersion
        ));
        // 损坏
        assert!(matches!(
            parse_import("{not json").unwrap_err(),
            ImportError::Malformed(_)
        ));
        // 正常版本可解析
        let ok = parse_import(&format!(r#"{{"version":{FORMAT_VERSION}}}"#)).unwrap();
        assert!(ok.plugins.is_empty());
    }

    #[test]
    fn preview_lists_add_overwrite_conflict_and_missing_plugins() {
        let mut s = settings();
        s.hotkey = "Alt+Space".into();
        s.cmd_aliases.insert(
            "p".into(),
            [("a".to_string(), "b".to_string())].into_iter().collect(),
        );
        let prefs = ResultPrefs::default();
        // 传入的配置：同一个组合重复出现在两个字段（冲突）+ 缺插件
        let json = r#"{
            "version": 1,
            "hotkeys": {
              "hotkey": "Ctrl+Shift+A",
              "universal_actions_hotkey": "Ctrl+Shift+A"
            },
            "result_prefs": {
              "aliases": [{"word":"wx","target":"app:aaa","title":"微信"}],
              "pins": [],
              "hidden": ["app:zzz"]
            },
            "plugins": [{"id":"not-installed","version":"1.0.0"}]
        }"#;
        let incoming = parse_import(json).unwrap();
        let pv = preview(&incoming, &s, &prefs, &[]);
        // 别名是新增
        assert!(pv
            .items
            .iter()
            .any(|i| i.kind == "alias" && i.name == "wx" && i.action == PreviewAction::Add));
        // 快捷键冲突被标出
        assert!(pv.conflicts >= 1, "重复组合应记为冲突: {pv:?}");
        assert!(pv
            .items
            .iter()
            .any(|i| i.kind == "hotkey" && i.action == PreviewAction::Conflict));
        // 缺插件 → 不支持（只列清单）
        assert!(pv.items.iter().any(|i| i.kind == "plugin"
            && i.name == "not-installed"
            && i.action == PreviewAction::Unsupported));
        assert!(pv.unsupported >= 1);
    }

    #[test]
    fn apply_skips_conflicts_and_keeps_local_on_overwrite() {
        let mut s = settings();
        s.hotkey = "Alt+Space".into();
        let mut prefs = ResultPrefs::default();
        // 本机已有 wx → 别的目标
        prefs
            .add_alias(
                "wx",
                &crate::search::SearchHit::new(
                    crate::ItemKind::App,
                    "app:local",
                    "本机微信",
                    1.0,
                    crate::search::HitPayload::Open {
                        path: "C:/a.exe".into(),
                    },
                ),
            )
            .unwrap();
        let json = r#"{
            "version": 1,
            "hotkeys": {"hotkey": "Ctrl+Alt+X", "universal_actions_hotkey": "Ctrl+Alt+X"},
            "result_prefs": {"aliases": [{"word":"wx","target":"app:remote","title":"远端"}]}
        }"#;
        let incoming = parse_import(json).unwrap();
        let pv = preview(&incoming, &s, &prefs, &[]);
        assert!(pv
            .items
            .iter()
            .any(|i| i.kind == "alias" && i.name == "wx" && i.action == PreviewAction::Overwrite));
        apply(&incoming, &mut s, &mut prefs, &pv);
        // 冲突的别名保留本机（不误绑）
        assert_eq!(prefs.alias_target("wx"), Some("app:local"));
        // 冲突的第二个热键被跳过；第一个写入
        assert_eq!(s.hotkey, "Ctrl+Alt+X");
    }

    #[test]
    fn cancel_leaves_settings_untouched() {
        // 「取消」= 不调用 apply；这里断言预览是只读的
        let s = settings();
        let prefs = ResultPrefs::default();
        let json = r#"{"version":1,"hotkeys":{"hotkey":"Ctrl+Alt+Z"},"ui":{"max_results":77}}"#;
        let incoming = parse_import(json).unwrap();
        let pv = preview(&incoming, &s, &prefs, &[]);
        assert!(pv.applicable >= 1);
        assert_eq!(s.hotkey, Settings::default().hotkey, "预览不得改动设置");
        assert_ne!(Settings::default().max_results, 77);
    }

    /// 验收 2：平台夹具互导 —— 非白名单字段（路径 / 密钥）被列出且**不应用**。
    #[test]
    fn foreign_fixture_fields_are_listed_and_never_applied() {
        // 一份"从 macOS 机器导出、被手工塞进路径与密钥"的夹具
        let text = r#"{
            "version": 1,
            "hotkeys": {"hotkey": "CmdOrCtrl+Space"},
            "ui": {"max_results": 33},
            "extra_dirs": ["/Users/dev/apps"],
            "shot_dir": "/Users/dev/Pictures/efto",
            "node_path": "/usr/local/bin/node",
            "models": [{"id":"m","api_key":"SECRET"}],
            "plugins": [{"id":"markdown","version":"0.3.0"},{"id":"missing","version":"1.0.0"}]
        }"#;
        // 被列出的非白名单字段
        let fields = non_portable_fields(text);
        for want in ["extra_dirs", "shot_dir", "node_path", "models"] {
            assert!(fields.contains(&want.to_string()), "{fields:?} 应含 {want}");
        }
        // 白名单字段不会被误列为非白名单
        assert!(!fields.contains(&"hotkeys".to_string()));
        assert!(!fields.contains(&"plugins".to_string()));
        // 应用后：本机路径 / 密钥根本没被带入
        let mut s = settings();
        let mut prefs = ResultPrefs::default();
        let incoming = parse_import(text).unwrap();
        let pv = preview(&incoming, &s, &prefs, &[("markdown".into(), "0.3.0".into())]);
        apply(&incoming, &mut s, &mut prefs, &pv);
        assert!(s.extra_dirs.is_empty(), "本机路径不得被导入");
        assert!(s.shot_dir.is_none(), "本机路径不得被导入");
        assert!(s.node_path.is_none(), "本机路径不得被导入");
        assert!(s.models.is_empty(), "密钥不得被导入");
        // 缺插件只列清单（Unsupported），不自动安装
        assert!(pv.items.iter().any(|i| i.kind == "plugin"
            && i.name == "missing"
            && i.action == PreviewAction::Unsupported));
        assert!(pv
            .items
            .iter()
            .any(|i| i.kind == "plugin" && i.name == "markdown" && i.action == PreviewAction::Same));
    }
}
