use std::{
    env,
    fs::File,
    io,
    path::{Component, Path, PathBuf},
};

/// One immutable package selected at startup. Keep it alive while loading assets.
pub struct AssetPackage {
    root: PathBuf,
    _lease: Option<File>,
}

impl AssetPackage {
    /// Open a standalone package, including an exported distribution.
    pub fn open(directory: impl AsRef<Path>) -> io::Result<Self> {
        let root = directory.as_ref().canonicalize()?;
        if !root.is_dir() {
            return Err(io::Error::other("asset package must be a directory"));
        }
        Ok(Self { root, _lease: None })
    }

    /// Open the generation selected by the project launcher and pin it through GC.
    pub fn from_env() -> io::Result<Self> {
        let directory = env::var_os("SASHIKO_ASSET_PACKAGE")
            .ok_or_else(|| io::Error::other("missing SASHIKO_ASSET_PACKAGE"))?;
        let lease = env::var_os("SASHIKO_ASSET_LEASE")
            .map(File::open)
            .transpose()?;
        if let Some(file) = &lease {
            file.lock_shared()?;
        }
        let mut package = Self::open(directory)?;
        package._lease = lease;
        Ok(package)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Open a package-relative logical file, including nested directories.
    pub fn open_file(&self, name: impl AsRef<Path>) -> io::Result<File> {
        let name = name.as_ref();
        if !name
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        {
            return Err(io::Error::other("invalid package-relative asset path"));
        }
        let file = self.root.join(name).canonicalize()?;
        if !file.starts_with(&self.root) || !file.is_file() {
            return Err(io::Error::other("expected a file inside the asset package"));
        }
        File::open(file)
    }
}
