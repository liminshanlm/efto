//! 统一结果动作：共享的动作描述与调度。
//!
//! 原来文件动作在 `frontend/app.js` 里写死、窗口与选区各自一套。这里收敛成一份描述：
//!
//! - **命名空间 ID**（`<namespace>.<name>`，如 `file.open` / `window.focus` / `selection.copy`），
//!   内置与插件动作共用一套命名空间。
//! - **描述字段**：标题（文案 key）、适用类型（`TargetKind`）、来源（内置 / 插件 id）、
//!   所需能力（`efto_core::plugins::Permission`，可空）。
//! - **排序**：内置动作在前，同组按稳定 ID 字典序 —— 不按插入顺序，避免"谁先注册谁靠前"。
//! - **插件动作只来自清单**（`efto-plugin.json` 的 `actions`），**绝不运行插件做枚举**。
//! - **重复 ID 直接拒绝注册**（内置与插件之间也拒绝）。
//!
//! 执行前的复查（目标是否还在、插件是否启用、权限是否还有）在 app 层的执行入口做，
//! 但判定条件放这里，保证搜索/文件缓冲/窗口菜单/通用动作四条路径同一套规则。

use serde::{Deserialize, Serialize};

use crate::plugins::Permission;

/// 动作适用的目标类型（先接这四类：应用 / 文件 / 窗口 / 选区）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    /// 应用（桌面 / 开始菜单 / 快捷方式）
    App,
    /// 文件
    File,
    /// 已打开的窗口（`ItemKind::Window`）
    Window,
    /// 选区文本（通用动作 / 划词）
    Selection,
}

impl TargetKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            TargetKind::App => "app",
            TargetKind::File => "file",
            TargetKind::Window => "window",
            TargetKind::Selection => "selection",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "app" => Some(TargetKind::App),
            "file" => Some(TargetKind::File),
            "window" => Some(TargetKind::Window),
            "selection" => Some(TargetKind::Selection),
            _ => None,
        }
    }

    pub fn all() -> &'static [TargetKind] {
        &[
            TargetKind::App,
            TargetKind::File,
            TargetKind::Window,
            TargetKind::Selection,
        ]
    }
}

/// 动作来源。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActionSource {
    /// 宿主内置
    Builtin,
    /// 插件声明（带插件 id）
    Plugin { plugin: String },
}

impl ActionSource {
    pub fn is_builtin(&self) -> bool {
        matches!(self, ActionSource::Builtin)
    }
    pub fn plugin(&self) -> Option<&str> {
        match self {
            ActionSource::Plugin { plugin } => Some(plugin),
            ActionSource::Builtin => None,
        }
    }
}

/// 一条动作描述。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    /// 命名空间 ID（`<namespace>.<name>`）
    pub id: String,
    /// 标题的 i18n key（前端用 T(key, 默认文案) 渲染；这里同时给默认中文标题作兜底）
    pub title_key: String,
    /// 默认中文标题（文案缺失时的兜底；同时给日志与 CLI 用）
    pub title: String,
    /// 适用目标类型
    pub targets: Vec<TargetKind>,
    /// 来源：内置 / 插件
    pub source: ActionSource,
    /// 执行所需能力（`None` = 不需要授权）
    pub permission: Option<Permission>,
    /// 可选副标题（说明这条动作做什么）
    #[serde(default)]
    pub hint: String,
}

impl Action {
    /// 是否适用于该目标类型。
    pub fn applies_to(&self, target: TargetKind) -> bool {
        self.targets.contains(&target)
    }
}

/// 注册失败的原因（重复 ID 必须拒绝，不静默覆盖）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegisterError {
    /// ID 为空或格式不对（必须是 `<namespace>.<name>`）
    BadId(String),
    /// 重复 ID（内置与插件之间也算）
    Duplicate(String),
    /// 没有适用类型
    NoTargets(String),
    /// 插件动作没带插件 id
    MissingPlugin(String),
}

impl RegisterError {
    pub fn message(&self) -> String {
        match self {
            RegisterError::BadId(id) => {
                format!("动作 ID 必须是 <命名空间>.<名字>（小写字母、数字、- 与 .）: {id:?}")
            }
            RegisterError::Duplicate(id) => format!("动作 ID 重复，拒绝注册: {id}"),
            RegisterError::NoTargets(id) => format!("动作 {id} 没有声明适用类型"),
            RegisterError::MissingPlugin(id) => format!("插件动作 {id} 缺少插件 id"),
        }
    }
}

/// 动作注册表：内置动作 + 清单声明的插件动作。
///
/// 只做"描述与调度"，不执行；执行端在 app。所有查询都返回稳定顺序。
#[derive(Debug, Clone, Default)]
pub struct ActionRegistry {
    actions: Vec<Action>,
}

/// ID 合法性：`<namespace>.<name>`，小写字母/数字/`-`/`_`，段内非空。
pub fn is_valid_action_id(id: &str) -> bool {
    let mut parts = id.split('.');
    let (Some(ns), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let ok = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    };
    ok(ns) && ok(name)
}

impl ActionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// 注册一条动作。**重复 ID 一律拒绝**（不覆盖、不静默跳过）。
    pub fn register(&mut self, action: Action) -> Result<(), RegisterError> {
        if !is_valid_action_id(&action.id) {
            return Err(RegisterError::BadId(action.id));
        }
        if let ActionSource::Plugin { plugin } = &action.source {
            if plugin.trim().is_empty() {
                return Err(RegisterError::MissingPlugin(action.id));
            }
        }
        if action.targets.is_empty() {
            return Err(RegisterError::NoTargets(action.id));
        }
        if self.actions.iter().any(|a| a.id == action.id) {
            return Err(RegisterError::Duplicate(action.id));
        }
        self.actions.push(action);
        Ok(())
    }

    /// 按 ID 查一条。
    pub fn get(&self, id: &str) -> Option<&Action> {
        self.actions.iter().find(|a| a.id == id)
    }

    /// 适用某目标类型的动作，**内置在前，同组按稳定 ID 字典序**。
    pub fn for_target(&self, target: TargetKind) -> Vec<&Action> {
        let mut list: Vec<&Action> = self
            .actions
            .iter()
            .filter(|a| a.applies_to(target))
            .collect();
        list.sort_by(|a, b| {
            // 内置在前（false < true），然后按 ID 字典序：与注册顺序无关，稳定可测。
            let (ab, bb) = (!a.source.is_builtin(), !b.source.is_builtin());
            ab.cmp(&bb).then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    /// 从插件声明构造动作（纯数据，不运行插件）。
    ///
    /// 清单 `actions` 的形态：
    /// `[{ "id": "file.shred", "title": "彻底删除", "targets": ["file"], "permission": "exec" }]`
    pub fn from_manifest(
        plugin: &str,
        raw: &serde_json::Value,
    ) -> Result<Vec<Action>, RegisterError> {
        let Some(arr) = raw.as_array() else {
            return Err(RegisterError::BadId("actions 必须是数组".into()));
        };
        let mut out = Vec::with_capacity(arr.len());
        for item in arr {
            let some_id = item
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let Some(id) = some_id else {
                return Err(RegisterError::BadId("缺少 id".into()));
            };
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| id.clone());
            let targets: Vec<TargetKind> = item
                .get("targets")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str())
                        .filter_map(TargetKind::parse)
                        .collect()
                })
                .unwrap_or_default();
            let permission = item
                .get("permission")
                .and_then(|v| v.as_str())
                .and_then(|raw| Permission::parse(raw).ok());
            out.push(Action {
                id: id.clone(),
                title_key: format!("actions.plugin.{}", id.replace('.', "_")),
                title,
                targets,
                source: ActionSource::Plugin {
                    plugin: plugin.to_string(),
                },
                permission,
                hint: item
                    .get("hint")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            });
        }
        Ok(out)
    }

    /// 内置动作（先接应用、文件、窗口和选区）。
    ///
    /// ID 与现有前端 / `file_action` / 通用动作的 ID **保持一致**：同一文件从搜索与
    /// 文件缓冲打开时，共有动作的 ID 必须一样（spec 验收 1）。
    pub fn builtin() -> Self {
        let mut r = ActionRegistry::new();
        let mut add = |id: &str, title_key: &str, title: &str, targets: &[TargetKind], hint: &str| {
            let _ = r.register(Action {
                id: id.to_string(),
                title_key: title_key.to_string(),
                title: title.to_string(),
                targets: targets.to_vec(),
                source: ActionSource::Builtin,
                permission: None,
                hint: hint.to_string(),
            });
        };
        // 文件（与 frontend/app.js 的 FILE_ACTIONS 及 file_buffer 的动作同名）
        add("file.open", "main.file.open", "打开", &[TargetKind::File], "用默认程序打开");
        add(
            "file.open_with",
            "main.file.openWith",
            "打开方式…",
            &[TargetKind::File],
            "选择程序打开",
        );
        add(
            "file.reveal",
            "main.file.reveal",
            "在资源管理器中定位",
            &[TargetKind::File],
            "打开所在文件夹并选中",
        );
        add(
            "file.copy_path",
            "main.file.copyPath",
            "复制路径",
            &[TargetKind::File, TargetKind::Selection],
            "把路径复制到剪贴板",
        );
        add(
            "file.copy_file",
            "main.file.copyFile",
            "复制文件",
            &[TargetKind::File],
            "把文件本身放到剪贴板",
        );
        add(
            "file.add_buffer",
            "main.file.addBuffer",
            "加入文件缓冲",
            &[TargetKind::File],
            "加入文件缓冲窗口",
        );
        add(
            "file.transfer_copy",
            "main.file.copyTo",
            "复制到…",
            &[TargetKind::File],
            "选择目标文件夹后复制",
        );
        add(
            "file.transfer_move",
            "main.file.moveTo",
            "移动到…",
            &[TargetKind::File],
            "选择目标文件夹后移动",
        );
        add(
            "file.delete",
            "main.file.delete",
            "删除到回收站",
            &[TargetKind::File],
            "移到回收站",
        );
        // 从文件缓冲移除（只在文件缓冲里出现，但 ID 与 file_action 的短名保持一致）
        add(
            "file.remove_buffer",
            "main.file.removeBuffer",
            "从文件缓冲移除",
            &[TargetKind::File],
            "只在文件缓冲里由缓冲窗口调用",
        );
        // 应用
        add(
            "app.launch",
            "actions.app.launch",
            "打开",
            &[TargetKind::App],
            "启动该应用",
        );
        add(
            "app.reveal",
            "actions.app.reveal",
            "打开所在位置",
            &[TargetKind::App],
            "在资源管理器中定位",
        );
        add(
            "app.copy_path",
            "actions.app.copyPath",
            "复制路径",
            &[TargetKind::App],
            "复制目标路径",
        );
        // 窗口
        add(
            "window.focus",
            "actions.window.focus",
            "切换到此窗口",
            &[TargetKind::Window],
            "把窗口切到前台",
        );
        add(
            "window.minimize",
            "actions.window.minimize",
            "最小化",
            &[TargetKind::Window],
            "最小化该窗口",
        );
        // 选区（与通用动作的 ID 一致）
        add(
            "selection.copy",
            "actions.copy",
            "复制",
            &[TargetKind::Selection],
            "复制到剪贴板",
        );
        add(
            "selection.paste",
            "actions.paste",
            "粘贴回前台窗口",
            &[TargetKind::Selection],
            "复制并粘贴回原窗口",
        );
        add(
            "selection.web",
            "actions.web",
            "用浏览器搜索",
            &[TargetKind::Selection],
            "打开浏览器搜索",
        );
        add(
            "selection.translate",
            "actions.translate",
            "翻译选中文本",
            &[TargetKind::Selection],
            "用翻译插件",
        );
        add(
            "selection.ai",
            "actions.ai",
            "用 AI 追问",
            &[TargetKind::Selection],
            "打开 AI 插件",
        );
        add(
            "selection.open",
            "actions.open",
            "打开链接或路径",
            &[TargetKind::Selection],
            "内容像链接或已存在路径时可用",
        );
        // 选中即处理（spec 2026-12-27-selection-json）：只对完整的 JSON 对象/数组推荐
        add(
            "json.pretty",
            "actions.json.pretty",
            "格式化 JSON",
            &[TargetKind::Selection],
            "两空格缩进，保留大整数、重复键与键序",
        );
        add(
            "json.compact",
            "actions.json.compact",
            "压缩 JSON",
            &[TargetKind::Selection],
            "只去除字符串外的非必要空白",
        );
        r
    }
}

/// 动作执行前的复查结果（目标 / 插件 / 权限三件事）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecCheck {
    Ok,
    /// 动作不存在（菜单过期）
    UnknownAction(String),
    /// 目标已失效（文件被删 / 窗口已关）
    StaleTarget(String),
    /// 动作来自插件，但插件已停用/卸载
    PluginDisabled(String),
    /// 权限不足（未声明 / 未授权 / 内容变化）
    Denied(String),
}

impl ExecCheck {
    pub fn is_ok(&self) -> bool {
        matches!(self, ExecCheck::Ok)
    }
    pub fn message(&self) -> String {
        match self {
            ExecCheck::Ok => String::new(),
            ExecCheck::UnknownAction(id) => format!("动作已不存在: {id}"),
            ExecCheck::StaleTarget(what) => format!("目标已失效: {what}"),
            ExecCheck::PluginDisabled(p) => format!("插件 {p} 已停用或卸载，无法执行它的动作"),
            ExecCheck::Denied(e) => e.clone(),
        }
    }
}

/// 执行前复查：动作在不在、目标还在不在、插件是否启用、权限是否够。
///
/// 菜单打开后到点击之间状态可能变化（窗口被关、插件被停用、授权被撤销）——
/// 这里统一拦，四条路径（搜索 / 文件缓冲 / 窗口菜单 / 通用动作）共用。
pub fn check_execute(
    registry: &ActionRegistry,
    action_id: &str,
    target_ok: bool,
    plugin_enabled: impl Fn(&str) -> bool,
    permission_ok: impl Fn(&Action) -> Result<(), String>,
) -> ExecCheck {
    let Some(action) = registry.get(action_id) else {
        return ExecCheck::UnknownAction(action_id.to_string());
    };
    if !target_ok {
        return ExecCheck::StaleTarget(target_kind_label(action).to_string());
    }
    if let Some(plugin) = action.source.plugin() {
        if !plugin_enabled(plugin) {
            return ExecCheck::PluginDisabled(plugin.to_string());
        }
    }
    if let Err(e) = permission_ok(action) {
        return ExecCheck::Denied(e);
    }
    ExecCheck::Ok
}

fn target_kind_label(a: &Action) -> &'static str {
    a.targets
        .first()
        .map(|t| t.as_str())
        .unwrap_or("target")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample(id: &str, targets: Vec<TargetKind>) -> Action {
        Action {
            id: id.into(),
            title_key: "k".into(),
            title: id.into(),
            targets,
            source: ActionSource::Builtin,
            permission: None,
            hint: String::new(),
        }
    }

    #[test]
    fn builtin_registry_has_the_documented_ids_and_order() {
        let r = ActionRegistry::builtin();
        for id in [
            "file.open",
            "file.open_with",
            "file.reveal",
            "file.copy_path",
            "file.copy_file",
            "file.add_buffer",
            "file.transfer_copy",
            "file.transfer_move",
            "file.delete",
        ] {
            assert!(r.get(id).is_some(), "缺少内置文件动作 {id}");
        }
        // 同一文件从搜索与文件缓冲打开时，共有动作 ID 必须一致（验收 1）：
        // 文件缓冲用的 copy/delete 在统一表里是 file.copy_file / file.delete 等；
        // 这里断言文件动作 ID 是稳定的字典序。
        let ids: Vec<&str> = r.for_target(TargetKind::File).iter().map(|a| a.id.as_str()).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        assert_eq!(ids, sorted, "同组必须按 ID 稳定排序: {ids:?}");
        // 选区与通用动作的 ID 对齐
        for id in ["selection.copy", "selection.paste", "selection.web", "selection.translate", "selection.ai", "selection.open", "json.pretty", "json.compact"] {
            assert!(r.get(id).is_some(), "缺少选区动作 {id}");
        }
        // 应用 / 窗口也都有
        assert!(!r.for_target(TargetKind::App).is_empty());
        assert!(!r.for_target(TargetKind::Window).is_empty());
    }

    #[test]
    fn duplicate_id_is_rejected_builtin_and_plugin_alike() {
        let mut r = ActionRegistry::builtin();
        let e = r.register(sample("file.open", vec![TargetKind::File])).unwrap_err();
        assert!(matches!(e, RegisterError::Duplicate(_)), "{e:?}");
        assert!(e.message().contains("重复"), "{}", e.message());
        // 插件动作与内置同名也拒绝
        let mut p = Action {
            id: "file.open".into(),
            source: ActionSource::Plugin { plugin: "p".into() },
            ..sample("file.open", vec![TargetKind::File])
        };
        p.source = ActionSource::Plugin { plugin: "p".into() };
        assert!(matches!(r.register(p).unwrap_err(), RegisterError::Duplicate(_)));
        // 插件之间的重复也拒绝
        let plugin_action = |id: &str| Action {
            id: id.into(),
            title_key: "k".into(),
            title: id.into(),
            targets: vec![TargetKind::File],
            source: ActionSource::Plugin { plugin: "p".into() },
            permission: None,
            hint: String::new(),
        };
        assert!(r.register(plugin_action("plugin.shred")).is_ok());
        assert!(matches!(
            r.register(plugin_action("plugin.shred")).unwrap_err(),
            RegisterError::Duplicate(_)
        ));
    }

    #[test]
    fn id_format_and_targets_are_validated() {
        let mut r = ActionRegistry::new();
        // 没有命名空间 / 大写 / 空名字都拒绝
        for bad in ["open", "File.Open", "file.", ".open", "file.a.b", "", "file .open"] {
            let e = r.register(sample(bad, vec![TargetKind::File])).unwrap_err();
            assert!(matches!(e, RegisterError::BadId(_)), "{bad}: {e:?}");
        }
        // 没有适用类型也拒绝
        let e = r.register(sample("file.x", vec![])).unwrap_err();
        assert!(matches!(e, RegisterError::NoTargets(_)), "{e:?}");
        // 合法 ID 接受
        assert!(r.register(sample("file.x", vec![TargetKind::File])).is_ok());
        assert!(is_valid_action_id("window.focus"));
        assert!(is_valid_action_id("plugin.my-action_2"));
        assert!(!is_valid_action_id("nope"));
    }

    #[test]
    fn builtin_actions_sort_before_plugin_actions() {
        let mut r = ActionRegistry::builtin();
        r.register(Action {
            id: "aaa.plugin".into(),
            title_key: "k".into(),
            title: "插件动作".into(),
            targets: vec![TargetKind::File],
            source: ActionSource::Plugin { plugin: "p".into() },
            permission: None,
            hint: String::new(),
        })
        .unwrap();
        let list = r.for_target(TargetKind::File);
        // 即使插件动作 ID 字典序更靠前，也必须排在内置之后
        assert!(list[0].source.is_builtin(), "内置必须先行");
        assert_eq!(list.last().unwrap().id, "aaa.plugin");
    }

    #[test]
    fn manifest_actions_are_pure_data_and_carry_permission() {
        let raw = json!([
            { "id": "file.shred", "title": "彻底删除", "targets": ["file"], "permission": "exec" },
            { "id": "selection.uppercase", "title": "转大写", "targets": ["selection"] }
        ]);
        let actions = ActionRegistry::from_manifest("demo", &raw).unwrap();
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0].id, "file.shred");
        assert_eq!(actions[0].source, ActionSource::Plugin { plugin: "demo".into() });
        assert_eq!(actions[0].permission, Some(Permission::Exec));
        assert!(actions[0].applies_to(TargetKind::File));
        assert_eq!(actions[1].permission, None);
        assert_eq!(actions[1].title_key, "actions.plugin.selection_uppercase");
        // 非数组拒绝
        assert!(ActionRegistry::from_manifest("demo", &json!({"id": "x"})).is_err());
        // 缺 id 拒绝
        assert!(ActionRegistry::from_manifest("demo", &json!([{ "title": "x" }])).is_err());
    }

    #[test]
    fn execute_recheck_covers_missing_stale_disabled_and_denied() {
        let mut r = ActionRegistry::builtin();
        r.register(Action {
            id: "plugin.shred".into(),
            title_key: "k".into(),
            title: "彻底删除".into(),
            targets: vec![TargetKind::File],
            source: ActionSource::Plugin { plugin: "demo".into() },
            permission: Some(Permission::Exec),
            hint: String::new(),
        })
        .unwrap();
        let ok = || |_: &Action| Ok(());
        // 动作不存在（菜单过期）
        let c = check_execute(&r, "gone.action", true, |_| true, ok());
        assert!(matches!(c, ExecCheck::UnknownAction(_)), "{c:?}");
        // 目标失效（文件被删 / 窗口已关）
        let c = check_execute(&r, "file.open", false, |_| true, ok());
        assert!(matches!(c, ExecCheck::StaleTarget(_)), "{c:?}");
        assert!(c.message().contains("已失效"));
        // 插件停用
        let c = check_execute(&r, "plugin.shred", true, |_| false, ok());
        assert_eq!(c, ExecCheck::PluginDisabled("demo".into()));
        assert!(c.message().contains("已停用"));
        // 权限被撤
        let c = check_execute(&r, "plugin.shred", true, |_| true, |_| Err("权限 exec 未授权".into()));
        assert!(matches!(c, ExecCheck::Denied(_)), "{c:?}");
        // 全部通过
        assert!(check_execute(&r, "plugin.shred", true, |_| true, ok()).is_ok());
        // 内置动作不受插件启用状态影响
        assert!(check_execute(&r, "file.open", true, |_| false, ok()).is_ok());
    }
}
