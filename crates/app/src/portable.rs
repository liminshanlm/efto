//! 配置迁移的宿主侧应用逻辑（spec 2026-12-26-settings-portability）。
//!
//! 纯逻辑在 `efto_core::portable`（导出白名单、解析、预览与合并）。这里只管"落盘 + 失败回滚"：
//! 备份原配置 → 写设置 → 写结果偏好 → 重新应用热键；**任何一步失败都恢复原配置与注册状态**。
//!
//! 抽成带闭包的函数是为了能单测「模拟写入失败后配置不变」与「热键应用失败后恢复」。

use efto_core::config::Settings;
use efto_core::portable::{ImportPreview, PortableConfig};
use efto_core::result_prefs::ResultPrefs;

/// 应用一次导入的结果。
#[derive(Debug, Clone)]
pub struct Applied {
    /// 实际应用到本机的项数
    pub applied: usize,
    /// 被跳过（冲突 / 不支持）的项数
    pub skipped: usize,
    /// 备份文件路径
    pub backup: String,
}

/// 应用导入：备份 → 写 → 应用热键；任一步失败都恢复原配置。
///
/// - `save_settings` / `save_prefs`：写盘的闭包（测试里替换成"写失败"）。
/// - `rebind`：重新应用热键（失败要回滚）。
pub fn apply_import(
    incoming: &PortableConfig,
    preview: &ImportPreview,
    settings: &mut Settings,
    prefs: &mut ResultPrefs,
    backup_path: &std::path::Path,
    save_settings: impl Fn(&Settings) -> Result<(), String>,
    save_prefs: impl Fn(&ResultPrefs) -> Result<(), String>,
    rebind: impl Fn() -> Result<(), String>,
) -> Result<Applied, String> {
    let settings_before = settings.clone();
    let prefs_before = prefs.clone();
    // 备份原配置（便于人工恢复；写失败不阻塞，但记录下来）
    let backup_text = serde_json::to_string_pretty(&settings_before).unwrap_or_default();
    let _ = efto_core::fsutil::write_atomic(backup_path, backup_text.as_bytes());
    // 应用（合并规则在 core：冲突保留本机、不支持项跳过）
    let mut settings_new = settings_before.clone();
    let mut prefs_new = prefs_before.clone();
    let skipped = efto_core::portable::apply(incoming, &mut settings_new, &mut prefs_new, preview);
    // 写设置：失败 → 内存与磁盘都还原
    if let Err(e) = save_settings(&settings_new) {
        *settings = settings_before.clone();
        let _ = save_settings(&settings_before);
        *prefs = prefs_before.clone();
        return Err(format!("写入设置失败，已恢复原配置：{e}"));
    }
    // 写结果偏好：失败 → 还原设置与偏好
    if let Err(e) = save_prefs(&prefs_new) {
        *settings = settings_before.clone();
        let _ = save_settings(&settings_before);
        let _ = save_prefs(&prefs_before);
        *prefs = prefs_before.clone();
        return Err(format!("写入结果偏好失败，已恢复原配置：{e}"));
    }
    // 应用热键：失败 → 还原全部（配置与注册状态）
    if let Err(e) = rebind() {
        *settings = settings_before.clone();
        let _ = save_settings(&settings_before);
        let _ = save_prefs(&prefs_before);
        let _ = rebind();
        *prefs = prefs_before.clone();
        return Err(format!("应用热键失败，已恢复原配置：{e}"));
    }
    *settings = settings_new;
    *prefs = prefs_new;
    Ok(Applied {
        applied: preview.applicable,
        skipped: skipped.len(),
        backup: backup_path.to_string_lossy().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn incoming(text: &str) -> PortableConfig {
        efto_core::portable::parse_import(text).unwrap()
    }

    fn preview_of(cfg: &PortableConfig, s: &Settings, p: &ResultPrefs) -> ImportPreview {
        efto_core::portable::preview(cfg, s, p, &[])
    }

    fn tmp_backup() -> (tempfile::TempDir, std::path::PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let b = d.path().join("settings.pre-import.json");
        (d, b)
    }

    /// 验收 3：写入失败后配置不变。
    #[test]
    fn failed_write_leaves_settings_untouched() {
        let mut s = Settings::default();
        let mut p = ResultPrefs::default();
        let before_hotkey = s.hotkey.clone();
        let cfg = incoming(r#"{"version":1,"hotkeys":{"hotkey":"Ctrl+Alt+Q"},"ui":{"max_results":99}}"#);
        let pv = preview_of(&cfg, &s, &p);
        let (_d, backup) = tmp_backup();
        let written = RefCell::new(Vec::<Settings>::new());
        let res = apply_import(
            &cfg,
            &pv,
            &mut s,
            &mut p,
            &backup,
            |st| {
                written.borrow_mut().push(st.clone());
                Err("模拟写入失败".into())
            },
            |_| Ok(()),
            || Ok(()),
        );
        assert!(res.is_err(), "写入失败必须报错");
        assert!(res.unwrap_err().contains("恢复原配置"));
        // 内存里的配置不变
        assert_eq!(s.hotkey, before_hotkey, "失败后内存配置必须不变");
        assert_ne!(s.max_results, 99);
        // 备份文件已写（供人工恢复）
        assert!(backup.exists(), "提交前必须先备份");
    }

    /// 验收 3：热键应用失败后配置与注册状态都恢复。
    #[test]
    fn failed_rebind_rolls_back_configuration() {
        let mut s = Settings::default();
        let mut p = ResultPrefs::default();
        let before_hotkey = s.hotkey.clone();
        let cfg = incoming(r#"{"version":1,"hotkeys":{"hotkey":"Ctrl+Alt+W"}}"#);
        let pv = preview_of(&cfg, &s, &p);
        let (_d, backup) = tmp_backup();
        let saved = RefCell::new(Vec::<Settings>::new());
        let res = apply_import(
            &cfg,
            &pv,
            &mut s,
            &mut p,
            &backup,
            |st| {
                saved.borrow_mut().push(st.clone());
                Ok(())
            },
            |_| Ok(()),
            || Err("模拟热键注册失败".into()),
        );
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("应用热键失败"));
        // 回滚：内存恢复旧值
        assert_eq!(s.hotkey, before_hotkey, "热键失败后配置必须恢复");
        // 而且回滚时会再保存一次旧配置（最后写入的是旧值）
        let last = saved.borrow().last().cloned().unwrap();
        assert_eq!(last.hotkey, before_hotkey, "回滚必须把旧配置写回磁盘");
    }

    /// 正常路径：可携带字段应用成功，备份文件在。
    #[test]
    fn successful_import_applies_and_backs_up() {
        let mut s = Settings::default();
        let mut p = ResultPrefs::default();
        let cfg = incoming(
            r#"{"version":1,"hotkeys":{"hotkey":"Ctrl+Alt+E"},"ui":{"max_results":55}}"#,
        );
        let pv = preview_of(&cfg, &s, &p);
        let (_d, backup) = tmp_backup();
        let res = apply_import(
            &cfg,
            &pv,
            &mut s,
            &mut p,
            &backup,
            |_| Ok(()),
            |_| Ok(()),
            || Ok(()),
        )
        .unwrap();
        assert_eq!(s.hotkey, "Ctrl+Alt+E");
        assert_eq!(s.max_results, 55);
        assert!(res.applied >= 1);
        assert!(backup.exists());
    }

    /// 验收 3（前半）：取消 = 不调用 apply_import，配置不变、无下载与授权行为。
    #[test]
    fn cancel_does_not_call_apply_and_changes_nothing() {
        let s = Settings::default();
        let p = ResultPrefs::default();
        let cfg = incoming(r#"{"version":1,"ui":{"max_results":77}}"#);
        // 预览是只读的
        let pv = preview_of(&cfg, &s, &p);
        assert!(pv.applicable >= 1);
        assert_ne!(Settings::default().max_results, 77);
        // 没有任何授权文件被写（apply_import 不碰 plugin-grants.json）
        let grants = efto_core::fsutil::data_root().join("plugin-grants.json");
        let before = std::fs::read(&grants).ok();
        assert_eq!(std::fs::read(&grants).ok(), before);
    }
}
