//! Project selections and immutable packages, local or shared across Git worktrees.
use crate::{Error, retention::StoreGuard};
use sashiko_asset::Digest;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) struct Workspace {
    pub root: PathBuf,
    pub git_dir: PathBuf,
    pub prefix: String,
}

impl Workspace {
    fn local(directory: &Path) -> Result<Self, Error> {
        let private = directory.join(".sashiko");
        std::fs::create_dir_all(&private)?;
        if private.canonicalize()? != private {
            return Err("expected a private project cache, not a link".into());
        }
        Ok(Self {
            root: private.join("renderer-assets/v1"),
            git_dir: private,
            prefix: String::new(),
        })
    }

    pub fn open(directory: &Path) -> Result<Self, Error> {
        let output = Command::new("git")
            .current_dir(directory)
            .args([
                "rev-parse",
                "--path-format=absolute",
                "--git-common-dir",
                "--git-dir",
                "--show-prefix",
            ])
            .output()?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
        }
        let mut paths = std::str::from_utf8(&output.stdout)?.lines();
        Ok(Self {
            root: Path::new(paths.next().ok_or("missing shared Git directory")?)
                .join("renderer-assets/v1"),
            git_dir: PathBuf::from(paths.next().ok_or("missing worktree Git directory")?),
            prefix: paths.next().ok_or("missing source prefix")?.to_owned(),
        })
    }
}

pub(super) fn project(args: &[OsString]) -> Result<(), Error> {
    let path = args
        .windows(2)
        .take_while(|pair| pair[0] != "--")
        .find(|pair| pair[0] == "--project")
        .ok_or("expected --project MANIFEST")?;
    let manifest = Path::new(&path[1]).canonicalize()?;
    let directory = manifest.parent().ok_or("expected a project file")?;
    let local = args
        .iter()
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "--local");
    let ws = if local {
        Workspace::local(directory)?
    } else {
        Workspace::open(directory)?
    };
    let namespace = Digest::of(b"asset-project-v1");
    drop(StoreGuard::lock(&ws.root, namespace)?);
    let scratch = crate::store::Scratch::new(&std::env::temp_dir())?;
    let script = scratch.0.join("project.py");
    std::fs::write(&script, include_bytes!("../project.py"))?;
    let python = std::env::var_os("PYTHON")
        .unwrap_or_else(|| if cfg!(windows) { "python" } else { "python3" }.into());
    let status = Command::new(python)
        .arg("-B")
        .arg(script)
        .arg(std::env::current_exe()?)
        .arg(&ws.root)
        .arg(&ws.git_dir)
        .arg(&ws.prefix)
        .args(args)
        .status()?;
    if !status.success() {
        return Err(format!("asset project command exited with {status}").into());
    }
    if args[0] == "gc" {
        StoreGuard::lock(&ws.root, namespace)?.gc()?;
    }
    Ok(())
}
