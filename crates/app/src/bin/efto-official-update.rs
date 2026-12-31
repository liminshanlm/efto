//! Offline maintainer CLI, compiled only with the explicit official-update feature.
//! Never receives private keys from CI and never uploads.
use std::{fs, path::{Path, PathBuf}};
use efto_core::updates::*;
use serde_json::json;

fn arg(args: &[String], key: &str) -> Option<String> {
    args.iter().position(|x| x == key).and_then(|i| args.get(i+1)).cloned()
}
fn need(args: &[String], key: &str) -> Result<String, String> { arg(args, key).ok_or(format!("missing {key}")) }
fn within(dir: &Path, p: &Path) -> Result<(), String> {
    let dir = dir.canonicalize().map_err(|e| e.to_string())?; let p = p.canonicalize().map_err(|e| e.to_string())?;
    if !p.starts_with(&dir) { return Err("path escapes output directory".into()); }
    if fs::symlink_metadata(&p).map(|m| m.file_type().is_symlink()).unwrap_or(false) { return Err("symbolic links are not accepted".into()); }
    Ok(())
}

/// `--trusted-keys` 接受文件路径（内联 JSON 数组或 `id:base64[,id2:base64]`）或直接内联 `id:base64[,id2:base64]`。
/// 路径不存在时保持报错，不把 Windows 盘符路径或 `.json` 误当内联公钥。
fn read_trusted_keys(arg: &str) -> Result<String, String> {
    match fs::read_to_string(arg) {
        Ok(text) => Ok(text),
        Err(read_err) => {
            let b = arg.as_bytes();
            let drive_path = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/');
            let path_like = arg.contains('\\') || arg.starts_with('/') || arg.to_ascii_lowercase().ends_with(".json") || drive_path;
            let inline = arg.split(',').all(|part| part.trim().split_once(':').is_some_and(|(id, key)| !id.is_empty() && !key.is_empty()));
            if path_like || !inline { return Err(read_err.to_string()); }
            Ok(arg.to_string())
        }
    }
}

/// Reproducible helper for permissions/content digest. No secrets; hardlinks and hidden files excluded like content_digest.
fn main() {
    if let Err(e) = run() { eprintln!("{e}"); std::process::exit(1); }
}
fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).ok_or("keygen | manifest | sign | inspect | verify")?;
    match cmd {
        "keygen" => {
            let id = need(&args, "--id")?;
            let out = PathBuf::from(need(&args, "--private-output")?);
            if out.exists() { return Err("refusing to overwrite an existing private key".into()); }
            if out.parent().map(|p| !p.exists()).unwrap_or(true) { return Err("private key parent directory must already exist".into()); }
            let (public, private) = new_keypair(&id)?;
            fs::write(&out, private.as_bytes()).map_err(|e| e.to_string())?;
            #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; fs::set_permissions(&out, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?; }
            println!("{}", serde_json::to_string_pretty(&json!({"id":public.id,"public_key":public.public_key,"next_public_keys":format!("{}:{}",public.id,public.public_key)})).unwrap());
            eprintln!("Private key written only to the explicit owner-only path; back it up separately, never commit it.");
        }
        "sign" => {
            let input = PathBuf::from(need(&args, "--input")?);
            let private = PathBuf::from(need(&args, "--private-key")?);
            let id = need(&args, "--id")?;
            let output = PathBuf::from(need(&args, "--output")?);
            let existing = arg(&args, "--signatures");
            let mut signatures = if let Some(p) = existing {
                let set: SignatureSet = serde_json::from_slice(&fs::read(p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                set.signatures
            } else { Vec::new() };
            if signatures.iter().any(|s| s.key_id == id) { return Err("key id already signed this signature set".into()); }
            let raw = fs::read(&input).map_err(|e| e.to_string())?;
            if raw.is_empty() || raw.len() as u64 > MAX_MANIFEST_BYTES { return Err("invalid manifest size".into()); }
            let keytext = fs::read_to_string(&private).map_err(|e| e.to_string())?;
            signatures.push(Signature { key_id: id, signature: sign(keytext.trim(), &raw)? });
            fs::write(output, serde_json::to_vec_pretty(&SignatureSet { signatures }).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        }
        "verify" => {
            let raw = fs::read(need(&args, "--manifest")?).map_err(|e| e.to_string())?;
            let sig = fs::read(need(&args, "--signatures")?).map_err(|e| e.to_string())?;
            let trusted_arg = need(&args, "--trusted-keys")?;
            let keytext = read_trusted_keys(&trusted_arg)?;
            let keys: Vec<TrustedKey> = if keytext.trim_start().starts_with('[') {
                serde_json::from_str(&keytext).map_err(|e| e.to_string())?
            } else {
                keytext.split(',').map(|part| {
                    let (id, key) = part.trim().split_once(':').ok_or("trusted key must be id:base64 or a JSON array")?;
                    Ok(TrustedKey { id: id.to_string(), public_key: key.to_string() })
                }).collect::<Result<_, String>>()?
            };
            let v = verify_manifest(&raw, &sig, &keys)?;
            println!("{}", serde_json::to_string_pretty(&json!({"version":v.manifest.version,"trusted":v.trusted})).unwrap());
        }
        "manifest" => {
            let dir = PathBuf::from(need(&args, "--dist")?).canonicalize().map_err(|e| e.to_string())?;
            let version = need(&args, "--version")?;
            if !is_stable(&version) { return Err("--version must be stable x.y.z without v".into()); }
            let tag = format!("v{version}");
            let notes_file = arg(&args, "--notes").map(PathBuf::from);
            let notes = if let Some(p) = notes_file { fs::read_to_string(&p).map_err(|e| e.to_string())? } else { need(&args, "--notes-text")? };
            if notes.len() > 100_000 { return Err("notes exceed 100000 bytes".into()); }
            let mut assets = Vec::new();
            let dirs = need(&args, "--plugin-dirs")?;
            let plugins_dir = fs::canonicalize(&dirs).map_err(|e| e.to_string())?;
            let candidates = [dir.join(format!("efto_{}_x64-setup.exe", version)), dir.join(format!("efto-{}-windows-x64-portable.zip", version))];
            for (idx,p) in candidates.iter().enumerate() {
                let mut a = make_asset(p, "app", if idx == 0 {"nsis"} else {"portable-zip"}, &version, "", vec![], &version)?;
                a.content_sha256 = String::new();
                assets.push(a);
            }
            for p in fs::read_dir(&plugins_dir).map_err(|e| e.to_string())? {
                let p = p.map_err(|e| e.to_string())?.path();
                let name = p.file_name().and_then(|s| s.to_str()).ok_or("bad name")?.to_string();
                if p.is_dir() || p.extension().and_then(|s| s.to_str()) != Some("zip") { continue; }
                if name.ends_with("-darwin-arm64.zip") { continue; }
                let unpack = tempfile_dir("efto-plugin-hash")?;
                let result = extract_zip(&p, &unpack, MAX_PLUGIN_BYTES + 1);
                if let Err(e) = result { let _ = fs::remove_dir_all(&unpack); return Err(format!("{name}: {e}")); }
                let d = efto_core::plugins::load_descriptor(&unpack);
                let d = match d { Ok(d) if d.problems.is_empty() => d, _ => { let _ = fs::remove_dir_all(&unpack); return Err(format!("{name}: invalid plugin descriptor")); } };
                if !name.starts_with(&format!("{}-", d.manifest.name)) { let _ = fs::remove_dir_all(&unpack); return Err(format!("unexpected archive filename for {}", d.manifest.name)); }
                let engine = d.manifest.host_requirement.as_deref();
                if let Some(req) = engine { if efto_core::plugins::check_host_requirement(req).is_err() { return Err(format!("{} does not support this host version", d.manifest.name)); } }
                let id = d.manifest.name.clone(); let ver = d.manifest.version.clone();
                if !is_stable(&ver) { let _ = fs::remove_dir_all(&unpack); continue; }
                let mut permissions: Vec<String> = d.manifest.permissions.iter().map(|p| p.as_str().to_string()).collect();
                permissions.sort();
                let mut a = make_asset(&p, "plugin", "zip", &ver, &id, permissions, &version)?;
                a.content_sha256 = efto_core::plugins::grants::content_digest(&unpack);
                let _ = fs::remove_dir_all(&unpack);
                assets.push(a);
            }
            if assets.len() < 2 { return Err("stable manifest requires Windows installer and portable ZIP".into()); }
            let mut next = Vec::new();
            if let Some(path) = arg(&args, "--transition-keys") { next = serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?; }
            let manifest = Manifest { schema: 1, channel: "stable".into(), tag: tag.clone(), version: version.clone(), notes, assets, next_keys: next };
            let text = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
            let path = dir.join("efto-update.json");
            if path.exists() { return Err("output exists; choose a clean output directory".into()); }
            for a in &manifest.assets {
                if a.kind == "app" { within(&dir, &dir.join(&a.name))?; }
                else { within(&plugins_dir, &plugins_dir.join(&a.name))?; }
            }
            fs::write(&path, text).map_err(|e| e.to_string())?;
            println!("{}", path.display());
        }
        _ => return Err("keygen | manifest | sign | verify".into()),
    }
    Ok(())
}
fn make_asset(p: &Path, kind: &str, format: &str, version: &str, id: &str, permissions: Vec<String>, release: &str) -> Result<Asset,String> {
    let metadata = fs::symlink_metadata(p).map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.file_type().is_symlink() { return Err(format!("not a regular artifact: {}", p.display())); }
    let name = p.file_name().and_then(|s| s.to_str()).ok_or("invalid filename")?.to_string();
    let size = metadata.len();
    let hash = sha256_file(p)?;
    let placeholder = if kind == "plugin" { "0".repeat(64) } else { String::new() };
    let a = Asset { kind:kind.into(), format:format.into(), platform:"windows-x64".into(), version:version.into(), id:id.into(), name:name.clone(), size, sha256:hash, content_sha256:placeholder, permissions,
        url:format!("https://github.com/{REPO}/releases/download/v{release}/{name}") };
    validate_asset(&a, release)?;
    Ok(a)
}
fn tempfile_dir(tag: &str) -> Result<PathBuf,String> {
    let p = std::env::temp_dir().join(format!("{tag}-{}-{}", std::process::id(), chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()));
    fs::create_dir_all(&p).map_err(|e| e.to_string())?; Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trusted_keys_accept_inline_or_existing_file_only() {
        // 内联 `id:base64`：工具输出里说可用，验签必须真的走通
        assert_eq!(read_trusted_keys("dev-test:AAAA").unwrap(), "dev-test:AAAA");
        assert_eq!(read_trusted_keys("a:AAAA,b:BBBB").unwrap(), "a:AAAA,b:BBBB");
        // 真实文件：读取其中内容（JSON 数组形式）
        let dir = std::env::temp_dir().join(format!("efto-ou-keys-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let file = dir.join("keys.json");
        fs::write(&file, r#"[{"id":"dev-test","public_key":"AAAA"}]"#).unwrap();
        let path = file.to_str().unwrap().to_string();
        assert_eq!(read_trusted_keys(&path).unwrap(), r#"[{"id":"dev-test","public_key":"AAAA"}]"#);
        // 不存在的路径与不像公钥的串仍然报错，不被当成内联
        assert!(read_trusted_keys(&dir.join("missing.json").to_str().unwrap().to_string()).is_err());
        assert!(read_trusted_keys(r"E:\nope\keys").is_err());
        assert!(read_trusted_keys("notakey").is_err());
        assert!(read_trusted_keys("id:").is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
