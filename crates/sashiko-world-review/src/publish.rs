//! Durable publication. The source and the active pointer can be on different
//! volumes. Prepare each under its own parent, then replace only by rename.
//! Repeating the same (case, revision, token) resumes each interrupted step.
use crate::{
    Digest, Project, Result, Review, Version, invalid,
    storage::{self, Files, Stage, changed, lock, sources},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
struct Owner {
    review: PathBuf,
    revision: u64,
    token: Digest,
    new: Files,
}

impl Project {
    /// Used by asset preparation as well as by the reviewer. Only a fully
    /// verified generation can become visible to a new game process.
    pub fn prepare(&self, assets: &Path) -> Result<Digest> {
        let _source = self.source_lock()?;
        if self.transaction().exists() {
            return Err(invalid(
                "finish interrupted publication before preparing assets",
            ));
        }
        let active = assets.join("world");
        fs::create_dir_all(&active)?;
        let _destination = lock(&active.join(".publish.lock"))?;
        self.activate(&active, &sources(&self.source())?, None)
    }
    fn activate(
        &self,
        active: &Path,
        files: &Files,
        expected: Option<(Digest, Digest)>,
    ) -> Result<Digest> {
        let source = self.source();
        if sources(&source)? != *files {
            return Err(invalid("source changed before activation"));
        }
        let stage = Stage::new(active)?;
        let prepared = stage.path().join("prepared");
        let revision = self.compile(&source, &prepared, &[])?.revision;
        if let Some((base, approved)) = expected {
            let current = self.verify(active)?;
            if revision != approved || (current != base && current != approved) {
                return Err(invalid("unexpected active or recooked world"));
            }
            if current == approved {
                return Ok(approved);
            }
        }
        let name = revision.to_string();
        let destination = active.join(&name);
        let binary = prepared.join("world");
        if let Some(prepare) = self.prepare_assets {
            let snapshot = sashiko::asset::world::Layers::open(&binary, &self.grid, self.limits)?;
            prepare(
                active
                    .parent()
                    .ok_or_else(|| invalid("missing asset directory"))?,
                &snapshot,
            )?;
        }
        if destination.exists() {
            // Verify a previously staged generation before reusing it, without
            // moving the pointer or modifying any file a running game may read.
            if storage::tree_hashes(&destination)? != storage::tree_hashes(&binary.join(&name))? {
                return Err(invalid("damaged existing generation"));
            }
        } else {
            fs::rename(binary.join(&name), destination)?;
        }
        if sources(&source)? != *files {
            return Err(invalid("source changed before pointer exchange"));
        }
        storage::atomic(&active.join("current"), format!("{revision}\n").as_bytes())?;
        Ok(revision)
    }
}

impl Review {
    fn stage(&self, preview: &Version, token: Digest) -> Result<Owner> {
        let project = &self.project;
        let stage = Stage::new(&project.game)?;
        let txn = stage.path().join("transaction");
        fs::create_dir(&txn)?;
        let new = txn.join("new");
        let original = sources(&project.source())?;
        if original != self.data.original {
            return Err(invalid("source changed while staging"));
        }
        storage::copy_files(&project.source(), &new, &original)?;
        let proposed = self.version(preview.revision).join("source");
        let files = sources(&proposed)?;
        if files != preview.files || changed(&self.data.snapshot, &files) != preview.changed {
            return Err(invalid("preview files changed"));
        }
        // Iterate filesystem-derived paths only. Unchanged text (including
        // its whitespace and line endings) must remain byte-identical.
        for key in changed(&self.data.snapshot, &files) {
            let path = new.join(&key);
            if let Some(hash) = files.get(&key) {
                let bytes = fs::read(proposed.join(&key))?;
                if Digest::of(&bytes) != *hash {
                    return Err(invalid("preview changed during copy"));
                }
                fs::create_dir_all(path.parent().unwrap())?;
                fs::write(path, bytes)?;
            } else {
                fs::remove_file(&path)?;
                let parent = path.parent().unwrap();
                if fs::read_dir(parent)?.next().is_none() {
                    fs::remove_dir(parent)?;
                }
            }
        }
        let check = project.compile(&new, &stage.path().join("verified"), &[])?;
        if check.revision != preview.revision {
            return Err(invalid("staged version differs from preview"));
        }
        let owner = Owner {
            review: self.path(),
            revision: self.data.revision,
            token,
            new: sources(&new)?,
        };
        storage::write(&txn.join("owner.json"), &owner)?;
        fs::rename(txn, project.transaction())?;
        Ok(owner)
    }
    fn install(&self, owner: &Owner) -> Result<()> {
        let txn = self.project.transaction();
        let source = self.project.source();
        let old = txn.join("original");
        let new = txn.join("new");
        if !old.exists() {
            if sources(&source)? != self.data.original {
                return Err(invalid("original changed during publication"));
            }
            fs::rename(&source, &old)?;
        }
        if !source.exists() {
            let exchange = (|| {
                if sources(&old)? != self.data.original || sources(&new)? != owner.new {
                    return Err(invalid("source changed during directory exchange"));
                }
                fs::rename(new, &source)
            })();
            if let Err(e) = exchange {
                if !source.exists() {
                    fs::rename(&old, &source)?;
                }
                return Err(e);
            }
        }
        if sources(&source)? != owner.new || sources(&old)? != self.data.original {
            return Err(invalid(
                "changed files after exchange; inspect both directories",
            ));
        }
        Ok(())
    }

    pub fn finalize(&mut self, expected: u64, token: Digest) -> Result<()> {
        let _case = lock(&self.folder.join(".lock"))?;
        let _source = self.project.source_lock()?;
        let active = self.data.original_world();
        let _destination = lock(&active.join(".publish.lock"))?;
        let mut r = self.reload()?;
        if r.data.assets != self.data.assets {
            return Err(invalid("unexpected publication destination"));
        }
        let txn = r.project.transaction();
        let owner = if txn.exists() {
            let owner: Owner = storage::read(&txn.join("owner.json"))?;
            if owner.review != r.path() || owner.token != token || owner.revision != expected {
                return Err(invalid(format!(
                    "別の確定処理を先に復旧してください。{}",
                    owner.review.display()
                )));
            }
            Some(owner)
        } else {
            None
        };
        if let Some(published) = &r.data.published {
            if expected.checked_add(1) != Some(r.data.revision)
                || published.token != Some(token)
                || r.project.verify(&active)? != published.revision
            {
                return Err(invalid("review already published"));
            }
        } else {
            let preview = r
                .data
                .preview
                .as_ref()
                .ok_or_else(|| invalid("採用分のプレビューが必要です。"))?;
            if expected != r.data.revision
                || preview.token != Some(token)
                || r.data.token()? != token
                || r.data.ordered(&r.project.grid, false)? != preview.instructions
            {
                return Err(invalid(
                    "確認した採用案か版が変わりました。もう一度プレビューしてください。",
                ));
            }
            let owner = if let Some(owner) = owner {
                owner
            } else {
                r.check(expected)?;
                for key in &preview.instructions {
                    r.frame(&r.data.instructions[key].note.frame)?;
                }
                let mut rebuilt = r.build(preview.instructions.clone())?;
                rebuilt.token = Some(token);
                if rebuilt != *preview {
                    return Err(invalid("accepted operations do not reproduce preview"));
                }
                r.stage(preview, token)?
            };
            r.install(&owner)?;
            r.project.activate(&active,&owner.new,Some((r.data.base,preview.revision)))
                .map_err(|e|invalid(format!("原本の交換後に起動版の更新を中断しました。同じトークンで再試行してください。{e}")))?;
            r.data.published = Some(preview.clone());
            r.data.revision += 1;
            storage::write(&r.path(), &r.data)?;
        }
        if txn.exists() {
            let backup = r.folder.join("publication");
            // The inbox may be on another volume. Preserve the old originals
            // beside the case, then retire the transaction under its lock.
            if !backup.exists() {
                let stage = Stage::new(&r.folder)?;
                let copy = stage.path().join("publication");
                fs::create_dir(&copy)?;
                let original = sources(&txn.join("original"))?;
                if original != r.data.original {
                    return Err(invalid("publication backup changed"));
                }
                storage::copy_files(&txn.join("original"), &copy.join("original"), &original)?;
                fs::copy(txn.join("owner.json"), copy.join("owner.json"))?;
                fs::rename(copy, &backup)?;
            }
            if sources(&backup.join("original"))? != r.data.original {
                return Err(invalid("publication backup incomplete"));
            }
            let garbage = Stage::new(&r.project.game)?;
            fs::rename(txn, garbage.path().join("published"))?;
        }
        self.committed(r);
        Ok(())
    }
}
