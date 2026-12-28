#[path = "src/plugin_tree.rs"]
mod plugin_tree;

fn main() {
    println!("cargo:rerun-if-env-changed=EFTO_PLUGIN_BUILD_DIR");
    let root = std::env::var_os("EFTO_PLUGIN_BUILD_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "../../plugins".into());
    println!("cargo:rerun-if-changed={}", root.display());
    let mut catalog = Vec::new();
    for entry in root.read_dir().expect("bundled plugin directory") {
        let path = entry.unwrap().path();
        if !path.join("efto-plugin.json").is_file() {
            continue;
        }
        let id = path.file_name().unwrap().to_str().unwrap();
        let digest = plugin_tree::checksum(&path).expect("invalid bundled tree");
        catalog.push((id.to_owned(), digest));
    }
    catalog.sort();
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("bundled.rs"), format!("&{catalog:?}")).unwrap();

    println!("cargo:rerun-if-env-changed=EFTO_UPDATE_PUBLIC_KEYS");
    // tauri-build 会读取 tauri.conf.json、生成窗口的 Windows 资源（需要 icons/icon.ico 与 rc.exe）
    tauri_build::build()
}
