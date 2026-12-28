// Shared between build.rs and the host. Include even hidden files and dependencies.
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

pub fn checksum(root: &Path) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut stack = vec![root.to_owned()];
    let mut files = Vec::new();
    while let Some(path) = stack.pop() {
        let md = fs::symlink_metadata(&path)?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if md.file_attributes() & 0x400 != 0 {
                return Err(io::Error::other("reparse point"));
            }
        }
        if md.is_dir() {
            for child in path.read_dir()? {
                stack.push(child?.path());
            }
        } else if md.is_file() {
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .ok_or_else(|| io::Error::other("invalid plugin path"))?
                .replace('\\', "/");
            files.push((name, path, md.len()));
        } else {
            return Err(io::Error::other("unexpected file type"));
        }
    }
    files.sort();
    for (name, path, len) in files {
        hash.update(name.as_bytes());
        hash.update([0]);
        hash.update(len.to_le_bytes());
        if io::copy(&mut fs::File::open(path)?, &mut hash)? != len {
            return Err(io::Error::other("plugin changed during verification"));
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}
