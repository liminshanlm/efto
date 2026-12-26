//! 通用动作（Universal Actions）：全局热键抓取前台选中文本，弹出动作菜单。
//!
//! 抓取方式是模拟 Ctrl+C 后读剪贴板——不注入键盘钩子、不读取控件内容。
//! 动作本身（复制 / 纯文本粘贴 / 浏览器搜索 / 打开链接）都在命令层执行。
//!
//! 划词翻译（[`translate_selection`]）复用同一套抓取方式，但不弹菜单：抓到文本后
//! 直接把「翻译 <文本>」预填进搜索框并立即执行，少两跳（弹菜单、点菜单）。

use tauri::{AppHandle, Manager};

use crate::state::Shared;

/// 划词翻译一次能处理的最大字符数。超长多半是误选了整篇文档，
/// 直接把全文喂给模型既慢又没必要；截断后照常翻译并在结果里注明。
pub const MAX_SELECTION_CHARS: usize = 8192;

/// 划词翻译的触发词，必须与 `plugins/translate` 清单里的 cmd 一致。
pub const TRANSLATE_TRIGGER: &str = "翻译";

/// 预填失败的原因：页面据此给不同提示，不能把两者混成一句。
///
/// `NoPermission` 是 macOS 独占场景（Windows 恒有权限），但枚举不按平台切分：
/// 前端只认字符串，宿主侧多一个变体比让前端做平台判断更安全。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefillIssue {
    /// 抓到了空内容：用户没选中文字（多数应用在无选区时不改剪贴板）。
    NoSelection,
    /// 系统拒绝键盘模拟（macOS 未授予辅助功能）：压根没尝试抓取。
    NoPermission,
}

impl PrefillIssue {
    pub fn as_str(self) -> &'static str {
        match self {
            PrefillIssue::NoSelection => "no_selection",
            PrefillIssue::NoPermission => "no_permission",
        }
    }
}

/// 抓取判据：剪贴板在 Ctrl+C 前后有变化才算抓到选区，否则视为没抓到（返回空串）。
///
/// 这样「抓取失败（超时/无选区/剪贴板没变）」绝不会把**旧剪贴板内容**当成这次选区，
/// 从而不会生成旧内容的推荐（spec 边界与失败态）。
pub fn picked_selection(before: &str, after: &str) -> String {
    if after != before {
        after.to_string()
    } else {
        String::new()
    }
}

/// 热键触发：记录前台窗口 → 复制选中内容 → 打开动作窗口。
pub fn capture(app: &AppHandle) {
    crate::guide::remember_foreground();
    let before = read_clipboard_text();
    crate::winclip::send_copy();
    std::thread::sleep(std::time::Duration::from_millis(150));
    let after = read_clipboard_text();
    // 选区抓取失败（剪贴板没变）时**不复用旧剪贴板**：旧内容与这次按键无关，
    // 拿它生成动作推荐会把上一次的内容误当成本次选区（spec 边界与失败态）。
    let picked = picked_selection(&before, &after);
    let text = clip_to_selection(&picked);
    open(app, text);
}

/// 划词翻译热键：抓前台选中文本，预填「翻译 <文本>」并直接执行。
///
/// 抓不到选中文本（剪贴板内容没变或为空）时只打开搜索框并提示，**不**把旧剪贴板
/// 当作选区翻译——旧内容与这次按键无关，误翻译比不翻译更糟。
/// 热键回调在事件线程上，这里要发按键、等剪贴板，所以整体挪到独立线程。
pub fn translate_selection(app: &AppHandle) {
    crate::guide::remember_foreground();
    let app = app.clone();
    std::thread::spawn(move || {
        // 必须先查权限再做任何抓取：没有辅助功能时 CGEvent 一个都不发、剪贴板不变，
        // 下面的"剪贴板没变"判据会把"没授权"谎报成"没选中"，用户会去反复选文字。
        if !crate::permissions::accessibility_trusted() {
            tracing::warn!("划词翻译：缺少辅助功能权限，无法模拟按键抓取选中文本");
            crate::windows::show_main_prefill(
                &app,
                &prefill_query(""),
                Some(PrefillIssue::NoPermission),
            );
            return;
        }
        let before = read_clipboard_text();
        crate::winclip::send_copy();
        std::thread::sleep(std::time::Duration::from_millis(150));
        let after = read_clipboard_text();
        let picked = picked_selection(&before, &after);
        let text = clip_to_selection(&picked);
        let issue = text.is_empty().then_some(PrefillIssue::NoSelection);
        crate::windows::show_main_prefill(&app, &prefill_query(&text), issue);
    });
}

/// 判断这次抓取是否拿到了新选区，并做长度裁剪。
///
/// 与抓取前的剪贴板内容相同时视为没抓到：`Ctrl+C` 无选区时多数应用不会改剪贴板。
fn clip_to_selection(picked: &str) -> String {
    let t = picked.trim();
    if t.is_empty() {
        return String::new();
    }
    let mut out: String = t.chars().take(MAX_SELECTION_CHARS).collect();
    if t.chars().count() > MAX_SELECTION_CHARS {
        out.push('…');
    }
    out
}

/// 搜索框要预填的内容：有文本时「翻译 <文本>」，没有时只填触发词，
/// 让用户能立刻看到"没抓到选区"并自己补输入。
fn prefill_query(text: &str) -> String {
    if text.is_empty() {
        format!("{TRANSLATE_TRIGGER} ")
    } else {
        format!("{TRANSLATE_TRIGGER} {text}")
    }
}

/// 从当前剪贴板文本直接打开动作窗口（内置动作"通用动作"用）。
pub fn from_clipboard(app: &AppHandle) {
    let text = read_clipboard_text();
    open(app, text);
}

fn open(app: &AppHandle, text: String) {
    if let Some(data) = app.try_state::<Shared>() {
        let (translate, ai) = {
            let models_ok = !data.settings.lock().models.is_empty();
            if !models_ok {
                (false, false)
            } else {
                let registry = data.registry.read();
                (
                    registry.get(TRANSLATE_PLUGIN).is_some(),
                    registry.get(AI_PLUGIN).is_some(),
                )
            }
        };
        // 用上下文会话建引用：空选区不建（不留活动引用），推荐动作按类型给出、不带正文。
        let summary = {
            let mut refs = data.context_refs.lock();
            match refs.open_text(&text, efto_core::context::ContextSource::Selection, translate, ai) {
                Some(session) => Some(session.summary()),
                None => {
                    // 抓取失败：释放旧引用，不保留旧会话
                    refs.cancel();
                    None
                }
            }
        };
        *data.selection.lock() = if text.trim().is_empty() {
            None
        } else {
            Some(text)
        };
        let _ = summary;
    }
    crate::windows::show_actions(app);
}

fn read_clipboard_text() -> String {
    arboard::Clipboard::new()
        .and_then(|mut c| c.get_text())
        .unwrap_or_default()
}

/// 通用动作菜单里直接调用的插件 id。是否出现由命令层判定：
/// 模型已配置（`Settings::models` 非空）且插件已安装、启用。
pub const TRANSLATE_PLUGIN: &str = "translate";
pub const AI_PLUGIN: &str = "ai-chat";

/// 动作 id 列表；标题与说明由前端按语言渲染。
///
/// `translate` / `ai` 由 `translate` / `ai` 参数决定（模型已配置 + 插件存在），
/// 且只在有选中文本时出现——拿空文本去问模型没有意义。
/// `open` 只在内容像链接或已存在的路径时出现，避免给出必然失败的动作。
pub fn action_ids(text: &str, translate: bool, ai: bool) -> Vec<&'static str> {
    let mut ids = vec!["copy", "paste", "web"];
    let t = text.trim();
    if !t.is_empty() {
        if translate {
            ids.push("translate");
        }
        if ai {
            ids.push("ai");
        }
    }
    if t.starts_with("http://")
        || t.starts_with("https://")
        || t.starts_with("www.")
        || std::path::Path::new(t).exists()
    {
        ids.push("open");
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_only_for_link_or_existing_path() {
        assert!(action_ids("hello", false, false).contains(&"copy"));
        assert!(!action_ids("hello", false, false).contains(&"open"));
        assert!(action_ids("https://example.com", false, false).contains(&"open"));
        assert!(action_ids("www.example.com", false, false).contains(&"open"));
    }

    #[test]
    fn translate_and_ai_are_opt_in_with_selection() {
        let plain = action_ids("hello", false, false);
        assert!(!plain.contains(&"translate") && !plain.contains(&"ai"));

        let both = action_ids("hello", true, true);
        assert!(both.contains(&"translate") && both.contains(&"ai"));

        // 空选区不出现：没有文本可翻译/追问
        let blank = action_ids("   ", true, true);
        assert!(!blank.contains(&"translate") && !blank.contains(&"ai"));
    }

    #[test]
    fn prefill_carries_trigger_and_text() {
        assert_eq!(prefill_query("hello world"), "翻译 hello world");
        // 没抓到选区时只留触发词（带一个空格），页面据此提示并不自动执行
        assert_eq!(prefill_query(""), "翻译 ");
    }

    /// 两种失败原因必须给出不同的字符串：前端按它选提示文案，
    /// 混成一个值会把"没授权"报成"没选中"。
    #[test]
    fn prefill_issues_have_distinct_reasons() {
        assert_eq!(PrefillIssue::NoSelection.as_str(), "no_selection");
        assert_eq!(PrefillIssue::NoPermission.as_str(), "no_permission");
        assert_ne!(PrefillIssue::NoSelection, PrefillIssue::NoPermission);
    }

    #[test]
    fn clip_trims_and_caps_selection() {
        assert_eq!(clip_to_selection("  hello  "), "hello");
        assert!(clip_to_selection("   ").is_empty());

        let long = "字".repeat(MAX_SELECTION_CHARS + 5);
        let clipped = clip_to_selection(&long);
        // 截断后补一个省略号，长度恰好多 1
        assert_eq!(clipped.chars().count(), MAX_SELECTION_CHARS + 1);
        assert!(clipped.ends_with('…'));

        // 刚好不超长时不加省略号
        let exact = "a".repeat(MAX_SELECTION_CHARS);
        assert_eq!(clip_to_selection(&exact).chars().count(), MAX_SELECTION_CHARS);
    }

    /// 验收 2：模拟抓取超时且剪贴板有旧值，不生成旧内容推荐。
    #[test]
    fn failed_capture_with_stale_clipboard_yields_nothing() {
        // 抓取超时 / 无选区：Ctrl+C 后剪贴板与之前相同（旧值）
        let stale = "旧剪贴板里的内容";
        assert_eq!(picked_selection(stale, stale), "");
        // 空选区（前后都是空）同样拿不到内容
        assert_eq!(picked_selection("", ""), "");
        // 只有真正变化才算抓到
        assert_eq!(picked_selection("old", "new"), "new");
        // 空计数不建上下文会话（推荐为空、无活动引用）
        let mut refs = efto_core::context::ContextRefs::new();
        let picked = picked_selection(stale, stale);
        let session = refs.open_text(
            &clip_to_selection(&picked),
            efto_core::context::ContextSource::Selection,
            true,
            true,
        );
        assert!(session.is_none(), "旧内容不得生成推荐：{session:?}");
        assert!(refs.current().is_none());
    }
}
