//! Resolve trust for the loaded copy, independently of the plugin's self-reported identity.
use crate::{official_update as update, update_apply::is_link};
use efto_core::{
    fsutil::data_root,
    plugins::{
        grants::{GrantReview, Verdict},
        GrantsFile, Permission,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

const BUILT: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/bundled.rs"));
fn expected(id: &str) -> Option<&'static str> {
    BUILT
        .iter()
        .find(|(key, _)| *key == id)
        .map(|(_, hash)| *hash)
}
#[derive(Serialize, Deserialize)]
struct Binding {
    path: PathBuf,
    digest: String,
    declared: Vec<Permission>,
}
type Bindings = BTreeMap<String, Binding>;
fn file() -> PathBuf {
    data_root().join("trusted-development.json")
}
fn bindings() -> Result<Bindings, String> {
    match std::fs::read(file()) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("开发信任记录无效: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Bindings::new()),
        Err(e) => Err(e.to_string()),
    }
}
pub fn register(args: &[String], revoke: bool) -> Result<String, String> {
    let mut entries = bindings()?;
    let usage = "plugin-trust <id> <实际插件目录> 或 plugin-trust <id> --revoke";
    let msg = match (args, revoke) {
        ([id], true) => {
            entries.remove(id).ok_or("没有该插件的开发信任记录")?;
            format!("{id}: 已取消开发目录信任")
        }
        ([id, dir], false) => {
            expected(id).ok_or("仅允许构建清单中的自带插件")?;
            let path = Path::new(dir).canonicalize().map_err(|e| e.to_string())?;
            if path.file_name().and_then(|v| v.to_str()) != Some(id.as_str()) {
                return Err("插件目录名与 ID 不一致".into());
            }
            let cfg = efto_core::config::Settings::load();
            let reg = efto_core::plugins::PluginRegistry::discover(&cfg.effective_plugin_dirs());
            let d = reg.get(id).ok_or("未安装该插件")?;
            if d.root != path {
                return Err("目录与生效插件不一致".into());
            }
            crate::plugin_tree::checksum(&path)
                .map_err(|e| format!("开发目录不能含链接或不可读文件: {e}"))?;
            entries.insert(
                id.clone(),
                Binding {
                    digest: efto_core::plugins::grants::content_digest(&path),
                    declared: d.manifest.permissions.clone(),
                    path: path.clone(),
                },
            );
            format!("{id}: 已信任 {}，新增声明权限默认开放", path.display())
        }
        _ => return Err(usage.into()),
    };
    update::write_atomic(
        &file(),
        &serde_json::to_vec_pretty(&entries).map_err(|e| e.to_string())?,
    )?;
    Ok(msg)
}

pub struct Decision {
    pub source: &'static str,
    pub granted: Vec<Permission>,
    pub review: GrantReview,
    pub default_open: bool,
}
impl Decision {
    pub fn for_display(result: Result<Self, String>) -> (Self, Option<String>) {
        match result {
            Ok(v) => (v, None),
            Err(message) => (
                Self {
                    source: "",
                    granted: vec![],
                    review: GrantReview::NotGranted,
                    default_open: false,
                },
                Some(message),
            ),
        }
    }
    pub fn trusted(&self) -> bool {
        !self.source.is_empty() && self.source != "更新待确认"
    }

    pub fn check(&self, declared: &[Permission], p: Permission) -> Result<(), String> {
        if !declared.contains(&p) {
            return Err(Verdict::Undeclared(p).message(p));
        }
        if self.granted.contains(&p) {
            return Ok(());
        }
        if self.review == GrantReview::DigestChanged {
            return Err(Verdict::DigestChanged(p).message(p));
        }
        Err(Verdict::NotGranted(p).message(p))
    }
}

fn exact(base: &Path, id: &str, root: &Path) -> bool {
    let path = base.join(id);
    !is_link(base) && !is_link(&path) && path.canonicalize().is_ok_and(|v| v == root)
}

pub fn resolve(
    id: &str,
    path: &Path,
    digest: &str,
    declared: &[Permission],
    present: bool,
    grants: &GrantsFile,
) -> Result<Decision, String> {
    resolve_with(
        id,
        path,
        digest,
        declared,
        present,
        grants,
        crate::plugin_tree::checksum,
    )
}

pub fn resolve_with(
    id: &str,
    path: &Path,
    digest: &str,
    declared: &[Permission],
    present: bool,
    grants: &GrantsFile,
    checksum: impl Fn(&Path) -> std::io::Result<String>,
) -> Result<Decision, String> {
    let root = path.canonicalize().map_err(|e| e.to_string())?;
    let st = update::read_state(&update::root())?;
    let receipt = st.receipts.iter().find(|r| {
        r.id == id
            && Path::new(&r.installed_path)
                .canonicalize()
                .is_ok_and(|p| p == root)
    });
    if receipt.is_some_and(|r| {
        r.pending_grant
            .as_ref()
            .is_some_and(|g| g.digest == digest && digest != r.digest)
    }) {
        return Ok(Decision {
            source: "更新待确认",
            granted: vec![],
            review: GrantReview::DigestChanged,
            default_open: false,
        });
    }
    let mut source = "";
    let mut baseline = None;
    if let Some(hash) = expected(id) {
        let dev = bindings()?.remove(id);
        if let Some(binding) = dev.filter(|b| b.path == root) {
            checksum(&root).map_err(|e| format!("开发目录校验失败: {e}"))?;
            source = "可信开发目录";
            baseline = Some((binding.digest, binding.declared));
        } else {
            let user = data_root().join("plugins");
            let managed = receipt.filter(|r| {
                r.digest == digest
                    && exact(&user, id, &root)
                    && r.approved.as_ref().is_some_and(|g| g.digest == digest)
            });
            let bundled = efto_core::config::Settings::bundled_plugin_dir()
                .is_some_and(|base| exact(&base, id, &root));
            if bundled || managed.is_some() {
                let actual = checksum(&root).map_err(|e| e.to_string())?;
                if actual == hash {
                    source = "内置清单已校验";
                } else if managed
                    .is_some_and(|r| r.approved.as_ref().is_some_and(|g| g.approved_at > 0))
                    && st.verified_trees.get(id) == Some(&actual)
                {
                    source = "官方更新已确认";
                }
            }
        }
    }
    Ok(decide(
        id, digest, declared, present, grants, source, baseline,
    ))
}

pub(crate) fn decide(
    id: &str,
    digest: &str,
    declared: &[Permission],
    present: bool,
    grants: &GrantsFile,
    source: &'static str,
    baseline: Option<(String, Vec<Permission>)>,
) -> Decision {
    let mut result = Decision {
        source,
        review: grants.review(id, digest, present, declared, false),
        granted: grants.effective_granted(id, digest, declared, false),
        default_open: false,
    };
    if !present || grants.is_revoked(id) {
        result.granted.clear();
        return result;
    }
    if source.is_empty() {
        return result;
    }
    let record = grants.grants.iter().find(|g| g.plugin == id);
    let denied = match record {
        None => vec![],
        Some(g) => match &g.denied {
            Some(v) => v.clone(),
            None if declared.iter().all(|p| g.granted.contains(p)) => vec![],
            None if g.digest == digest => return result,
            None => match baseline.filter(|(d, _)| d == &g.digest) {
                Some((_, old)) => old.into_iter().filter(|p| !g.granted.contains(p)).collect(),
                None => {
                    result.granted = declared
                        .iter()
                        .copied()
                        .filter(|p| g.granted.contains(p))
                        .collect();
                    return result;
                }
            },
        },
    };
    result.granted = declared
        .iter()
        .copied()
        .filter(|p| !denied.contains(p))
        .collect();
    result.default_open = result.granted.len() == declared.len();
    result.review = GrantReview::None;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use Permission::{Clipboard, File, Network};
    #[test]
    fn trusted_grants_keep_exclusions_and_add_new_permissions() {
        let mut g = GrantsFile::default();
        let d = [File, Network, Clipboard];
        let view = |g: &GrantsFile| decide("ai-chat", "v2", &d, true, g, "可信开发目录", None);
        assert_eq!(view(&g).granted, d);
        g.approve_scope("ai-chat", "v1", &d[..2], &[File], 1)
            .unwrap();
        let mut restored: GrantsFile =
            serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
        assert_eq!(view(&restored).granted, [File, Clipboard]);
        assert!(view(&restored).check(&d, Permission::Exec).is_err());
        assert!(decide("ai-chat", "v2", &d, true, &restored, "", None)
            .granted
            .is_empty());
        restored.revoke("ai-chat");
        assert_eq!(view(&restored).review, GrantReview::Revoked);
        assert!(view(&restored).granted.is_empty());
    }
    #[test]
    fn legacy_scope_requires_evidence_for_new_permissions() {
        let mut g = GrantsFile::default();
        g.approve("ai-chat", "v1", &[Network], 0).unwrap();
        let view = |baseline| {
            decide(
                "ai-chat",
                "v2",
                &[File, Network, Clipboard],
                true,
                &g,
                "可信开发目录",
                baseline,
            )
        };
        assert_eq!(view(None).review, GrantReview::DigestChanged);
        assert_eq!(view(None).granted, [Network]);
        assert_eq!(
            view(Some(("v1".into(), vec![Network, File]))).granted,
            [Network, Clipboard]
        );
    }
    #[test]
    fn built_tree_includes_hidden_files_and_checks_location() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("ai-chat");
        std::fs::create_dir(&root).unwrap();
        let dir = root.canonicalize().unwrap();
        assert!(exact(base.path(), "ai-chat", &dir));
        assert!(!exact(base.path(), "other", &dir));
        let h = crate::plugin_tree::checksum(&dir).unwrap();
        std::fs::write(dir.join(".hidden"), "changed").unwrap();
        assert_ne!(h, crate::plugin_tree::checksum(&dir).unwrap());
    }
}
