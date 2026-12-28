use super::*;
use base64::Engine;
use serde_json::json;

// .NET ZipArchive, Deflate. Payloads are text ("new", "cli", "license") and a receipt.
// No executable from the archive is run.
const PORTABLE: &str = "UEsDBBQAAAAIAFKSm10Z9GhXCQAAAAcAAAAHAAAATElDRU5TRcvJTE7NK04FAFBLAwQUAAAACABSkptdPFH2SAUAAAADAAAADAAAAGVmdG8tY2xpLmV4ZUvOyQQAUEsDBBQAAAAIAFKSm11FRONrBQAAAAMAAAAIAAAAZWZ0by5leGXLSy0HAFBLAwQUAAAACABSkptd5Jum6XAAAACKAAAAGgAAAC5lZnRvLXVwZGF0ZXItcmVjZWlwdC5qc29uTc07DsIwDADQu3guVX522t7GTmxRCUiUVgwg7o7YWN/y3vDUceztARuE2c0OJjiuHJBgA+/RZXYaDJXWitU4OabAXmoWUsWsJKUuWCiXVZYUvUQys+BLihkmsDbufMIGvY2T5aaX195/R2ld/xg+X1BLAQIUABQAAAAIAFKSm10Z9GhXCQAAAAcAAAAHAAAAAAAAAAAAAAAAAAAAAABMSUNFTlNFUEsBAhQAFAAAAAgAUpKbXTxR9kgFAAAAAwAAAAwAAAAAAAAAAAAAAAAALgAAAGVmdG8tY2xpLmV4ZVBLAQIUABQAAAAIAFKSm11FRONrBQAAAAMAAAAIAAAAAAAAAAAAAAAAAF0AAABlZnRvLmV4ZVBLAQIUABQAAAAIAFKSm13km6bpcAAAAIoAAAAaAAAAAAAAAAAAAAAAAIgAAAAuZWZ0by11cGRhdGVyLXJlY2VpcHQuanNvblBLBQYAAAAABAAEAO0AAAAwAQAAAAA=";

fn fixture(root: &Path) -> store::UpdateState {
    let dir = root.join("install");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("efto.exe"), b"old").unwrap();
    fs::write(dir.join("prefs"), b"user").unwrap();
    let receipt = json!({"version":"1.0.0","scope":"portable","format":"portable-zip",
        "sha256":sha256_file(&dir.join("efto.exe")).unwrap()});
    fs::write(dir.join(".efto-updater-receipt.json"), receipt.to_string()).unwrap();
    let path = root.join("downloads/app.zip");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, base64::engine::general_purpose::STANDARD.decode(PORTABLE).unwrap()).unwrap();
    let a = Asset { kind:"app".into(), format:"portable-zip".into(), platform:"windows-x64".into(),
        id:String::new(), name:"app.zip".into(), version:"2.0.0".into(), size:path.metadata().unwrap().len(),
        sha256:sha256_file(&path).unwrap(), content_sha256:String::new(), permissions:vec![],
        url:format!("https://github.com/{REPO}/releases/download/v2.0.0/app.zip") };
    let m = Manifest { schema:1, version:a.version.clone(), tag:"v2.0.0".into(), channel:"stable".into(),
        notes:String::new(), next_keys:vec![], assets:vec![a.clone()] };
    let (key,secret) = new_keypair("test").unwrap();
    let raw = serde_json::to_string(&m).unwrap();
    let signatures = json!({"signatures":[{"key_id":"test","signature":sign(&secret,raw.as_bytes()).unwrap()}]});
    let st = store::UpdateState { available:Some(m), signed_manifest:raw, signatures:signatures.to_string(),
        signing_keys:vec![key.clone()], trusted:vec![key], approved_assets:vec![a.name.clone()],
        staged:vec![store::StagedAsset { asset:a, path:path.to_string_lossy().into_owned() }], ..Default::default() };
    store::save_state(root, &st).unwrap();
    st
}

#[cfg(all(windows,feature="official-update"))]
fn switch(root: &Path) -> store::RebootPlan {
    fixture(root);
    prepare_plan(root,&root.join("install"),"1.0.0",false).unwrap();
    let mut st = store::read_state(root).unwrap();
    let plan = st.reboot.clone().unwrap();
    execute_transaction(root,&mut st,&plan).unwrap();
    assert!(execute_transaction(root,&mut st,&plan).is_err());
    st.reboot.unwrap()
}

#[test]
#[cfg(all(windows,feature="official-update"))]
fn portable_commit_and_rollback() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let dir = root.join("install");
    switch(root);
    assert_eq!(actual_exe_version(&dir).as_deref(),Some("2.0.0"));
    assert!(store::acknowledge_started(root,"2.0.0"));
    assert!(store::snapshot(root,"2.0.0").unwrap()["rollback_available"].as_bool().unwrap());
    prepare_rollback(root,&dir,"2.0.0",None).unwrap();
    let mut st = store::read_state(root).unwrap();
    let ready = st.rollback_ready.clone().unwrap();
    finish_rollback(root,&mut st,&ready).unwrap();
    assert_eq!(actual_exe_version(&dir).as_deref(),Some("1.0.0"));
    assert!(!dir.join("LICENSE").exists());
    assert_eq!(fs::read(dir.join("prefs")).unwrap(),b"user");
}

#[test]
#[cfg(all(windows,feature="official-update"))]
fn missing_and_modified_backup_leave_install_intact() {
    let tmp = tempfile::tempdir().unwrap();
    let plan = switch(tmp.path());
    let app = &plan.applications[0];
    let file = app.backup.join("efto.exe");
    fs::remove_file(&file).unwrap();
    assert!(rollback_files(&[], &plan.applications).is_err());
    fs::write(file,b"changed").unwrap();
    assert!(rollback_files(&[], &plan.applications).is_err());
    assert_eq!(fs::read(app.target.join("efto.exe")).unwrap(),b"new");
    assert!(app.target.join("LICENSE").exists());
}

#[test]
fn independent_versions_and_staging() {
    let tmp = tempfile::tempdir().unwrap();
    let mut st = fixture(tmp.path());
    let mut m = st.available.clone().unwrap();
    let mut plugin = st.staged[0].clone();
    plugin.asset.kind="plugin".into();
    plugin.asset.id="demo".into();
    plugin.asset.name="demo.zip".into();
    plugin.asset.version="1.1.0".into();
    plugin.asset.format="zip".into();
    m.assets.push(plugin.asset.clone());
    let p = json!({"id":"demo","version":"1.0.0","digest":"abc","installed_path":"demo","catalog_path":"demo",
        "catalog_digest":"abc","managed":true,"eligible":true,"reason":"","granted":[],"declared":[],"revoked":false});
    st.offers.push(serde_json::from_value(p.clone()).unwrap());
    st.receipts.push(serde_json::from_value(p).unwrap());
    store::merge_staged(&mut st,vec![plugin.clone()]);
    store::merge_staged(&mut st,vec![plugin]);
    store::select_updates(&mut st,m.clone(),"1.0.0","portable-zip");
    assert_eq!(st.staged.len(),2);
    store::select_updates(&mut st,m.clone(),"2.0.0","portable-zip");
    assert_eq!(st.staged.len(),1);
    assert_eq!(st.available.as_ref().unwrap().assets[0].id,"demo");
    st.offers[0].eligible=false;
    store::select_updates(&mut st,m,"2.0.0","portable-zip");
    assert!(st.available.is_none());
}

#[cfg(all(windows,feature="official-update"))]
#[test]
fn occupied_program_keeps_old_files() {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join("install");
    fixture(root);
    prepare_plan(root,&dir,"1.0.0",false).unwrap();
    let _held = fs::OpenOptions::new().read(true).share_mode(1).open(dir.join("efto.exe")).unwrap();
    let mut st = store::read_state(root).unwrap();
    let plan = st.reboot.clone().unwrap();
    assert!(execute_transaction(root,&mut st,&plan).is_err());
    assert_eq!(actual_exe_version(&dir).as_deref(),Some("1.0.0"));
    assert!(store::read_state(root).unwrap().reboot.is_none());
}

#[cfg(all(windows,feature="official-update"))]
#[test]
fn early_child_exit_restores_old_files() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut plan = switch(root);
    let spawn = || Command::new(std::env::current_exe().unwrap())
        .args(["--exact","no_matching_tests"]).spawn().unwrap();
    let mut parent = spawn();
    plan.parent_pid = parent.id();
    plan.parent_created = None;
    wait_parent(&plan).unwrap();
    assert!(parent.wait().unwrap().success());
    let actual = store::read_state(root).unwrap().reboot.unwrap();
    // The restored test "exe" is plain text, so the final relaunch must fail.
    assert!(monitor_start(root,&actual,Ok(spawn())).is_err());
    assert_eq!(actual_exe_version(&root.join("install")).as_deref(),Some("1.0.0"));
    assert!(store::read_state(root).unwrap().reboot.is_none());
}

#[cfg(all(windows,feature="official-update"))]
#[test]
#[ignore = "requires a local NSIS compiler in EFTO_TEST_MAKENSIS"]
fn nsis_current_user_switch() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join("test install");
    let mut st = fixture(root);
    fs::rename(root.join("install"), &dir).unwrap();
    let receipt = dir.join(".efto-updater-receipt.json");
    let nsis = |p:&Path| {
        let s = fs::read_to_string(p).unwrap().replace("portable-zip","nsis").replace("portable","currentUser");
        fs::write(p,s).unwrap();
    };
    nsis(&receipt);
    let payload = root.join("new");
    extract_zip(Path::new(&st.staged[0].path), &payload, MAX_APP_BYTES).unwrap();
    nsis(&payload.join(".efto-updater-receipt.json"));
    fs::write(root.join("test.nsi"), r#"
        Name "efto test"
        OutFile "setup.exe"
        RequestExecutionLevel user
        SilentInstall silent
        Section
          SetOutPath "$INSTDIR"
          File "new\efto.exe"
          File "new\efto-cli.exe"
          File "new\.efto-updater-receipt.json"
        SectionEnd
    "#).unwrap();
    assert!(Command::new(std::env::var_os("EFTO_TEST_MAKENSIS").unwrap()).current_dir(root)
        .args(["/V1","test.nsi"]).status().unwrap().success());
    let setup = root.join("setup.exe");
    let a = &mut st.staged[0].asset;
    a.format = "nsis".into();
    a.name = "setup.exe".into();
    a.url = a.url.replace("app.zip","setup.exe");
    a.sha256 = sha256_file(&setup).unwrap();
    a.size = fs::metadata(&setup).unwrap().len();
    st.available.as_mut().unwrap().assets = vec![a.clone()];
    st.approved_assets = vec![a.name.clone()];
    st.staged[0].path = setup.to_string_lossy().into();
    let (key, secret) = new_keypair("nsis").unwrap();
    st.signed_manifest = serde_json::to_string(st.available.as_ref().unwrap()).unwrap();
    st.signatures = json!({"signatures":[{"key_id":"nsis","signature":sign(&secret,st.signed_manifest.as_bytes()).unwrap()}]}).to_string();
    st.signing_keys = vec![key.clone()];
    st.trusted = vec![key];
    store::save_state(root,&st).unwrap();
    prepare_plan(root,&dir,"1.0.0",false).unwrap();
    let mut st = store::read_state(root).unwrap();
    let plan = st.reboot.clone().unwrap();
    execute_transaction(root,&mut st,&plan).unwrap();
    assert_eq!(install_receipt(&dir,"2.0.0").unwrap().0,"nsis");
    assert!(store::acknowledge_started(root,"2.0.0"));
    prepare_rollback(root,&dir,"2.0.0",None).unwrap();
    let mut st = store::read_state(root).unwrap();
    let ready = st.rollback_ready.clone().unwrap();
    finish_rollback(root,&mut st,&ready).unwrap();
    assert_eq!(install_receipt(&dir,"1.0.0").unwrap().0,"nsis");
    assert_eq!(fs::read(dir.join("prefs")).unwrap(),b"user");
}

#[cfg(all(windows,feature="official-update"))]
#[test]
fn deferred_claim_is_single_use() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fixture(root);
    prepare_plan(root,&root.join("install"),"1.0.0",true).unwrap();
    let plan = store::read_state(root).unwrap().reboot.unwrap();
    assert!(plan.deferred);
    assert!(!claim_deferred(root,&plan,"1.0.0").unwrap().deferred);
    assert!(claim_deferred(root,&plan,"1.0.0").is_err());
    assert_eq!(actual_exe_version(&root.join("install")).as_deref(),Some("1.0.0"));
}

#[cfg(all(windows,debug_assertions,feature="official-update"))]
#[test]
fn plugin_only_switch_and_rollback() {
    // Isolate the global grants path without changing the environment of parallel tests.
    if std::env::var_os("EFTO_PLUGIN_TEST_CHILD").is_none() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(Command::new(std::env::current_exe().unwrap())
            .args(["--exact","update_apply::tests::plugin_only_switch_and_rollback","--nocapture"])
            .env("EFTO_PLUGIN_TEST_CHILD","1").env("EFTO_UPDATE_TEST_DATA_ROOT",tmp.path())
            .status().unwrap().success());
        return;
    }
    let data = efto_core::fsutil::data_root();
    assert!(data.starts_with(std::env::temp_dir()));
    let root = store::root();
    fixture(&root);
    let catalog = data.join("catalog");
    let old = catalog.join("demo");
    fs::create_dir_all(&old).unwrap();
    let archive = root.join("downloads/demo.zip");
    fs::write(&archive,base64::engine::general_purpose::STANDARD.decode("UEsDBBQAAAAIALKTm13rkL/LBwAAAAUAAAAJAAAAZXh0cmEudHh0S0xJSU0BAFBLAwQUAAAACACyk5tdgQGEXncAAACjAAAAEAAAAGVmdG8tcGx1Z2luLmpzb25FTrsOwjAM/JebrYqumfkL1CFNPBjiJIoDCFX9d2QxMJ3udK8DNSojILM2EF48TFpFwLqsywWEzJaG9PlTJ9sEofNQMXcawg2pSN9bHBmEyvPdxgMbQaN4xmG5GwhJs/sPzE/3Uan96XVJ8/9CiTsXBFydntv5BVBLAwQUAAAACACyk5td/Jw5MAgAAAAGAAAABwAAAG1haW4uanPT11fISy0HAFBLAQIUABQAAAAIALKTm13rkL/LBwAAAAUAAAAJAAAAAAAAAAAAAAAAAAAAAABleHRyYS50eHRQSwECFAAUAAAACACyk5tdgQGEXncAAACjAAAAEAAAAAAAAAAAAAAAAAAuAAAAZWZ0by1wbHVnaW4uanNvblBLAQIUABQAAAAIALKTm138nDkwCAAAAAYAAAAHAAAAAAAAAAAAAAAAANMAAABtYWluLmpzUEsFBgAAAAADAAMAqgAAAAABAAAAAA==").unwrap()).unwrap();
    let new = data.join("new");
    extract_zip(&archive,&new,MAX_PLUGIN_BYTES).unwrap();
    let manifest = fs::read_to_string(new.join("efto-plugin.json")).unwrap()
        .replace("1.1.0","1.0.0").replace(r#""clipboard","network""#,"");
    fs::write(old.join("efto-plugin.json"),manifest).unwrap();
    fs::write(old.join("main.js"),"// old").unwrap();
    store::seed_official_plugins(&root,Some(&catalog),&data).unwrap();
    let service = store::Service { root:root.clone(), current:"1.0.0".into() };
    let target = data.join("plugins/demo");
    let registry = efto_core::plugins::PluginRegistry::discover(&[data.join("plugins")]);
    let loaded = registry.get("demo").unwrap();
    store::refresh_receipts(&service,&[("demo".into(),"1.0.0".into(),loaded.root.clone(),vec![])]).unwrap();
    let mut st = store::read_state(&root).unwrap();
    let a = Asset {kind:"plugin".into(),format:"zip".into(),id:"demo".into(),name:"demo.zip".into(),
        platform:"windows-x64".into(),version:"1.1.0".into(),permissions:vec!["clipboard".into(),"network".into()],
        sha256:sha256_file(&archive).unwrap(),size:archive.metadata().unwrap().len(),
        content_sha256:efto_core::plugins::grants::content_digest(&new),
        url:format!("https://github.com/{REPO}/releases/download/v1.0.0/demo.zip")};
    let m = Manifest {schema:1,channel:"stable".into(),version:"1.0.0".into(),tag:"v1.0.0".into(),
        notes:String::new(),assets:vec![a.clone()],next_keys:vec![]};
    let (key,secret) = new_keypair("test").unwrap();
    st.signed_manifest = serde_json::to_string(&m).unwrap();
    st.signatures = json!({"signatures":[{"key_id":"test","signature":sign(&secret,st.signed_manifest.as_bytes()).unwrap()}]}).to_string();
    st.signing_keys = vec![key.clone()]; st.trusted=vec![key];
    st.staged = vec![store::StagedAsset{asset:a.clone(),path:archive.to_string_lossy().into()}];
    assert!(st.offers.iter().any(|o| o.eligible), "offers={:?}, receipts={:?}, error={:?}",st.offers,st.receipts,st.last_error);
    store::select_updates(&mut st,m,"1.0.0","portable-zip");
    store::save_state(&root,&st).unwrap();
    store::approve_asset(&service,"demo.zip",None).unwrap();
    assert_eq!(store::read_state(&root).unwrap().permissions["demo"].granted,a.permissions);
    store::stage(&service,&[a.name],&Default::default()).unwrap();
    let dir = root.join("install");
    prepare_plan(&root,&dir,"1.0.0",false).unwrap();
    let mut st = store::read_state(&root).unwrap();
    let plan = st.reboot.clone().unwrap();
    execute_transaction(&root,&mut st,&plan).unwrap();
    assert_eq!(actual_version(&target).as_deref(),Some("1.1.0"));
    let pending=store::read_state(&root).unwrap();
    let pending_digest=&pending.receipts[0].pending_grant.as_ref().unwrap().digest;
    let scope=[efto_core::plugins::Permission::Network];
    let decision=crate::plugin_trust::resolve("demo",&target,pending_digest,&scope,true,&Default::default()).unwrap();
    assert!(decision.granted.is_empty());
    assert!(store::acknowledge_started(&root,"1.0.0"));
    let current=store::read_state(&root).unwrap();
    assert_eq!(current.verified_trees["demo"],crate::plugin_tree::checksum(&target).unwrap());
    let grants=efto_core::plugins::GrantsFile::load(&data.join("plugin-grants.json"));
    assert!(crate::plugin_trust::resolve("demo",&target,pending_digest,&scope,true,&grants).unwrap().check(&scope,scope[0]).is_ok());
    prepare_rollback(&root,&dir,"1.0.0",None).unwrap();
    let mut st = store::read_state(&root).unwrap();
    let ready = st.rollback_ready.clone().unwrap();
    finish_rollback(&root,&mut st,&ready).unwrap();
    assert_eq!(actual_version(&target).as_deref(),Some("1.0.0"));
    assert!(!target.join("extra.txt").exists());
}
