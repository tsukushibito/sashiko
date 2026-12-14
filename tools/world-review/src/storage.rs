//! Directory-local staging, process locks and fingerprints of the original text.
use crate::{Digest, Result, invalid};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

pub type Files = BTreeMap<String, Digest>;

pub(crate) fn unique() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!(
        "{}-{}-{}",
        time.as_micros(),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

pub fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    serde_json::from_slice(&fs::read(path)?)
        .map_err(|e| invalid(format!("{}: {e}", path.display())))
}

pub fn write<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let mut json = serde_json::to_vec_pretty(value)?;
    json.push(b'\n');
    atomic(path, &json)
}

pub(crate) fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_file_name(format!(".write-{}", unique()));
    let mut f = File::create_new(&tmp)?;
    let result = (|| {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub(crate) fn lock(path: &Path) -> Result<File> {
    let f = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    f.try_lock()
        .map_err(|e| io::Error::other(format!("{} は使用中です ({e})", path.display())))?;
    Ok(f)
}

/// A unique private directory. A rename of its child commits prepared output.
pub struct Stage(pub(crate) PathBuf);
impl Stage {
    pub fn new(parent: &Path) -> Result<Self> {
        let path = parent.join(format!(".stage-{}", unique()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn sources(dir: &Path) -> Result<Files> {
    fn visit(root: &Path, dir: &Path, files: &mut Files) -> Result<()> {
        for e in fs::read_dir(dir)? {
            let e = e?;
            let path = e.path();
            let ty = e.file_type()?;
            if ty.is_file() {
                let name = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_str()
                    .ok_or_else(|| invalid("invalid source name"))?;
                files.insert(name.replace('\\', "/"), Digest::of(&fs::read(path)?));
            } else if ty.is_dir() {
                visit(root, &path, files)?
            } else {
                return Err(invalid("linked or non-regular world source"));
            }
        }
        Ok(())
    }
    if dir.is_symlink() || !dir.join("world.json").is_file() {
        return Err(invalid(format!("missing world source {}", dir.display())));
    }
    let mut result = Files::new();
    visit(dir, dir, &mut result)?;
    Ok(result)
}

pub(crate) fn changed(a: &Files, b: &Files) -> Vec<String> {
    a.keys()
        .chain(b.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|k| a.get(*k) != b.get(*k))
        .cloned()
        .collect()
}

pub(crate) fn copy_files(src: &Path, dest: &Path, files: &Files) -> Result<()> {
    fs::create_dir(dest)?;
    for (key, digest) in files {
        let path = dest.join(key);
        fs::create_dir_all(path.parent().unwrap())?;
        let bytes = fs::read(src.join(key))?;
        if Digest::of(&bytes) != *digest {
            return Err(invalid("source changed during staging"));
        }
        fs::write(path, bytes)?;
    }
    Ok(())
}
