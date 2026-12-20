//! No rendering or generator dependencies. A catalog is one immutable read.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
pub struct Record {
    pub id: String,
    pub kind: String,
    pub images: BTreeMap<String, String>,
    pub design: Option<serde_json::Value>,
    #[serde(default)]
    pub trunk: f32,
}
#[derive(Deserialize)]
pub struct Library {
    version: u32,
    #[serde(skip)]
    root: PathBuf,
    pub materials: BTreeMap<String, Record>,
}
fn invalid() -> io::Error {
    io::Error::new(
        ErrorKind::InvalidData,
        "invalid authoring library or content digest",
    )
}
impl Library {
    pub fn open(root: &Path) -> io::Result<Self> {
        let mut lib: Self = serde_json::from_slice(&fs::read(root.join("library.json"))?)?;
        if lib.version != 2
            || lib.materials.iter().any(|(key, r)| {
                key != &r.id
                    || key.is_empty()
                    || key.len() > 63
                    || !key.as_bytes()[0].is_ascii_lowercase()
                    || !key.bytes().all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-'
                    })
            })
        {
            return Err(invalid());
        }
        lib.root = root.canonicalize()?;
        Ok(lib)
    }
    pub fn get(&self, id: &str) -> io::Result<&Record> {
        self.materials.get(id).ok_or_else(|| {
            io::Error::new(ErrorKind::NotFound, format!("missing project asset {id}"))
        })
    }
    pub fn image(&self, record: &Record, role: &str) -> io::Result<Vec<u8>> {
        let digest = record.images.get(role).ok_or_else(invalid)?;
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        let file = self.root.join("images").join(digest).canonicalize()?;
        if !file.starts_with(&self.root) {
            return Err(invalid());
        }
        let data = fs::read(file)?;
        if format!("{:x}", Sha256::digest(&data)) != *digest {
            return Err(invalid());
        }
        Ok(data)
    }
}

/// Edit only the selected record. A second writer must reload its stale design.
pub struct DesignEdit {
    root: PathBuf,
    id: String,
    original: serde_json::Value,
}
impl DesignEdit {
    pub fn open(root: &Path, id: &str) -> io::Result<Self> {
        if root.join("manifest.json").exists() {
            return Err(io::Error::new(
                ErrorKind::PermissionDenied,
                "import the standard pack into your project before editing",
            ));
        }
        let library = Library::open(root)?;
        let record = library.get(id)?;
        let original = record.design.clone().ok_or_else(invalid)?;
        Ok(Self {
            root: library.root,
            id: id.to_owned(),
            original,
        })
    }
    pub fn save(&mut self, design: serde_json::Value) -> io::Result<()> {
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.root.join(".library.lock"))?;
        lock.lock()?;
        let path = self.root.join("library.json");
        let mut document: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        let record = &mut document["materials"][&self.id];
        if record["design"] != self.original {
            return Err(io::Error::other(
                "design changed in another session, reload first",
            ));
        }
        if design["species"]["material"] != self.original["species"]["material"]
            || design["herb"] != self.original["herb"]
        {
            return Err(io::Error::other(
                "duplicate the asset before changing species",
            ));
        }
        record["design"] = design.clone();
        record["version"] = record["version"]
            .as_u64()
            .and_then(|n| n.checked_add(1))
            .ok_or_else(invalid)?
            .into();
        let temp = self
            .root
            .join(format!(".library-{}.tmp", std::process::id()));
        fs::write(&temp, serde_json::to_vec_pretty(&document)?)?;
        fs::rename(temp, path)?;
        self.original = design;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
