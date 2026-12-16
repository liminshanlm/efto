//! 宿主侧文案（托盘、窗口标题）与语言解析。
//!
//! 词典与前端共用同一份 `frontend/locales/<tag>.json`，构建时嵌入二进制，
//! 避免页面上和托盘里出现两套翻译、各自漂移。

use std::collections::BTreeMap;

use efto_core::config::{Language, Settings};
use efto_core::search::{HitPayload, SearchHit};
use once_cell::sync::Lazy;

const ZH_CN: &str = include_str!("../../../frontend/locales/zh-CN.json");
const EN_US: &str = include_str!("../../../frontend/locales/en-US.json");

type Dict = BTreeMap<String, String>;

static DICTS: Lazy<(Dict, Dict)> = Lazy::new(|| (parse(ZH_CN), parse(EN_US)));

fn parse(src: &str) -> Dict {
    serde_json::from_str(src).unwrap_or_else(|e| panic!("locales 词典不是合法 JSON: {e}"))
}

/// 设置 + 系统语言 → 实际使用的语言代码（`zh-CN` / `en-US`）。
pub fn resolve(settings: &Settings) -> &'static str {
    match settings.language {
        Language::ZhCn => "zh-CN",
        Language::EnUs => "en-US",
        Language::Auto => {
            if system_is_chinese() {
                "zh-CN"
            } else {
                "en-US"
            }
        }
    }
}

/// 系统首选语言是否是中文。
///
/// 环境变量优先（CLI/测试可控），Windows 询问系统首选 UI 语言，macOS 走 CFLocale；
/// 都没有可靠信号时按英文处理（与 `auto` 的"非中文回退英文"一致）。
pub fn system_is_chinese() -> bool {
    for k in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(k) {
            if !v.is_empty() {
                return v.to_lowercase().starts_with("zh");
            }
        }
    }
    #[cfg(windows)]
    {
        // LANGID 的低 10 位是主语言 ID；0x04 = LANG_CHINESE
        let langid = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        return (langid & 0x03ff) == 0x04;
    }
    #[cfg(target_os = "macos")]
    {
        return macos_prefers_chinese();
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        false
    }
}

/// macOS 的语言首选项（CFLocale，"zh-Hans-CN" / "en-US" …）。
/// GUI 应用不继承 LANG 环境变量，从 Finder/`open` 启动时上面的环境变量检查
/// 一律落空——CFLocale 是这里的可靠信号（此前误按"无信号"回退英文）。
#[cfg(target_os = "macos")]
fn macos_prefers_chinese() -> bool {
    use std::ffi::{c_char, c_void, CStr};
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFLocaleCopyPreferredLanguages() -> *const c_void;
        fn CFArrayGetCount(arr: *const c_void) -> isize;
        fn CFArrayGetValueAtIndex(arr: *const c_void, idx: isize) -> *const c_void;
        fn CFStringGetCString(str: *const c_void, buf: *mut c_char, size: isize, enc: u32) -> u8;
        fn CFRelease(cf: *const c_void);
    }
    /// kCFStringEncodingUTF8
    const UTF8: u32 = 0x0800_0100;
    // SAFETY: CFLocaleCopyPreferredLanguages 返回 +1 引用的 CFArray，用完 Release；
    // 内部元素由数组持有，只读不释放。
    unsafe {
        let langs = CFLocaleCopyPreferredLanguages();
        if langs.is_null() {
            return false;
        }
        let mut zh = false;
        if CFArrayGetCount(langs) > 0 {
            let first = CFArrayGetValueAtIndex(langs, 0);
            let mut buf = [0u8; 64];
            if !first.is_null()
                && CFStringGetCString(first, buf.as_mut_ptr() as *mut c_char, buf.len() as isize, UTF8)
                    != 0
            {
                let s = CStr::from_ptr(buf.as_ptr() as *const c_char).to_string_lossy();
                zh = s.to_lowercase().starts_with("zh");
            }
        }
        CFRelease(langs);
        zh
    }
}

/// 取一条文案；缺失时回退中文，再缺失时返回 key（并记录一次日志）。
/// 不做键位装饰的 key：讲"热键录入语法"的文案必须保持 Tauri 语法原样
/// （存储/录入值就是 `Alt`/`Ctrl`），不能被翻译成平台叫法。
const NO_KEY_DECOR: &[&str] = &["settings.hotkey.desc"];

/// 平台键位叫法装饰：把 `Alt`/`Ctrl`/`Super`/`CmdOrCtrl` 换成 macOS 的
/// `Option`/`Control`/`Command`。只作用于展示文案，按**非字母数字段**切词，
/// 不会误伤 `Altitude` 这类普通词。与前端 i18n.js 的 decorateKeys 同规则
/// （词典共用、出口各装饰一次；改一侧对齐另一侧）。
fn decorate_keys(s: &str) -> String {
    if cfg!(windows) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    for piece in s.split_inclusive(|c: char| !c.is_alphanumeric()) {
        let (word, tail) = match piece.char_indices().find(|(_, c)| !c.is_alphanumeric()) {
            Some((i, _)) => (&piece[..i], &piece[i..]),
            None => (piece, ""),
        };
        let word = match word {
            "CmdOrCtrl" => "Command",
            "Ctrl" => "Control",
            "Alt" => "Option",
            "Super" => "Command",
            _ => word,
        };
        out.push_str(word);
        out.push_str(tail);
    }
    out
}

pub fn tr(lang: &str, key: &str) -> String {
    let (zh, en) = &*DICTS;
    let primary = if lang.eq_ignore_ascii_case("en-US") { en } else { zh };
    let v = primary
        .get(key)
        .or_else(|| {
            if zh.contains_key(key) {
                tracing::warn!("i18n 词典缺少 key: {key}（语言 {lang}），已回退中文");
            } else {
                tracing::warn!("i18n 词典缺少 key: {key}");
            }
            zh.get(key)
        })
        .cloned()
        .unwrap_or_else(|| key.to_string());
    if NO_KEY_DECOR.contains(&key) {
        v
    } else {
        decorate_keys(&v)
    }
}

/// 内置动作命中按当前语言翻译标题与副标题。
///
/// 动作 id（[`efto_core::search::BuiltinAction::name`]）是稳定契约，标题只在搜索出口翻；
/// 词典缺 key 时 `tr` 回退中文，`every_builtin_action_has_title_key` 测试守住 id 与 key 的对应。
/// 副标题只在普通搜索结果里翻：默认面板的命中另有分组标题，卡片上也不展示副标题。
pub fn localize_action_hits(hits: &mut [SearchHit], lang: &str) {
    for hit in hits {
        let HitPayload::Action { name } = &hit.payload else {
            continue;
        };
        hit.title = tr(lang, &format!("action.{name}.title"));
        if hit.group.is_none() && !hit.subtitle.is_empty() {
            hit.subtitle = tr(lang, "action.subtitle");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decorate_keys_rewrites_modifiers_by_word() {
        if cfg!(windows) {
            return;
        }
        assert_eq!(decorate_keys("efto · Alt+Space 唤起"), "efto · Option+Space 唤起");
        assert_eq!(decorate_keys("Ctrl+Alt+1…7"), "Control+Option+1…7");
        // 非字母数字段之外的普通词不能误伤
        assert_eq!(decorate_keys("Altitude Altitude"), "Altitude Altitude");
        // CmdOrCtrl 必须整词先于 Ctrl 处理，不能变成 CmdOrControl
        assert_eq!(decorate_keys("CmdOrCtrl+S"), "Command+S");
    }

    #[test]
    fn hotkey_syntax_key_is_not_decorated() {
        let zh = tr("zh-CN", "settings.hotkey.desc");
        assert!(zh.contains("Alt+Space"), "语法说明必须保持 Tauri 语法: {zh}");
    }

    /// macOS 语言探测：环境变量未设时必须走 CFLocale（GUI 不继承 LANG）。
    #[cfg(target_os = "macos")]
    #[test]
    fn mac_locale_detection_matches_cfl() {
        for k in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if std::env::var_os(k).map(|v| !v.is_empty()).unwrap_or(false) {
                println!("skip: {k} 已设置，走环境变量路径");
                return;
            }
        }
        assert_eq!(system_is_chinese(), macos_prefers_chinese());
    }

    #[test]
    fn dictionaries_have_identical_keys() {
        let (zh, en) = &*DICTS;
        for k in zh.keys() {
            assert!(en.contains_key(k), "en-US 缺少 key: {k}");
        }
        for k in en.keys() {
            assert!(zh.contains_key(k), "zh-CN 缺少 key: {k}");
        }
    }

    #[test]
    fn tray_and_window_keys_exist() {
        for k in [
            "tray.show",
            "tray.settings",
            "tray.help",
            "tray.quit",
            "tray.tooltip",
            "window.settings",
            "window.clipboard",
            "window.help",
        ] {
            assert!(!tr("zh-CN", k).is_empty());
            assert!(!tr("en-US", k).is_empty());
        }
    }

    #[test]
    fn missing_key_falls_back_to_itself() {
        assert_eq!(tr("zh-CN", "no.such.key"), "no.such.key");
    }

    /// 内置动作 id 与词典 key 必须一一对应：漏一条会在英文界面回退成中文标题。
    #[test]
    fn every_builtin_action_has_title_key() {
        let (zh, en) = &*DICTS;
        for action in efto_core::search::BuiltinAction::ALL {
            let key = format!("action.{}.title", action.name());
            assert!(zh.contains_key(&key), "zh-CN 缺少 key: {key}");
            assert!(en.contains_key(&key), "en-US 缺少 key: {key}");
        }
    }

    #[test]
    fn action_hits_follow_language() {
        let mut hits = vec![
            efto_core::search::SearchHit::new(
                efto_core::ItemKind::Action,
                "action:screenshot",
                "截图",
                1.0,
                efto_core::search::HitPayload::Action {
                    name: "screenshot".into(),
                },
            )
            .subtitle("内置指令"),
        ];
        localize_action_hits(&mut hits, "en-US");
        assert_eq!(hits[0].title, "Screenshot");
        assert_eq!(hits[0].subtitle, "Built-in command");
        localize_action_hits(&mut hits, "zh-CN");
        assert_eq!(hits[0].title, "截图");
        assert_eq!(hits[0].subtitle, "内置指令");
    }
}
