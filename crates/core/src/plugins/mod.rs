//! 插件：清单解析（[`manifest`]）、目录发现/搜索（[`registry`]）与导入（[`import`]）。

pub mod distribution;
pub mod grants;
pub mod import;
pub mod manifest;
pub mod output;
pub mod pipeline;
pub mod registry;
pub mod scaffold;

pub use import::{import_path, ImportBatch, ImportFailure, ImportReport};
pub use grants::{permission_for, Grant, GrantsFile, Permission, Verdict};
pub use manifest::{
    check_host_requirement, has_manifest, load_descriptor, CmdType, PluginCmd, PluginDescriptor,
    PluginManifest, PlatformSpec, HOST_VERSION, NATIVE_MANIFEST,
};
pub use output::hits_from_rows;
pub use distribution::{
    evaluate_update, verify_index_signature, IndexEntry, InstallLedger, InstallRecord,
    InstallSource, PendingUpdate, RemoteSource, SourceConfig, SourceIndex, UpdateError,
};
pub use pipeline::{Content, ContentKind, OfferBoard, TakeError};
pub use registry::{extract_feature, PluginRegistry};
