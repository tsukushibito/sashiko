//! Match a comparison to immutable originals, a candidate and a backend.
//! No review lock is held while a camera streams or the GPU completes work.
use crate::{
    Digest, Frame, Image, Result, Review, Version, Viewpoint, invalid,
    storage::{self, Stage},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RenderRequest {
    pub base: PathBuf,
    pub candidate: Option<PathBuf>,
    pub output: PathBuf,
    pub viewpoint: Viewpoint,
    #[serde(default)]
    pub shots: VecDeque<Shot>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Shot {
    pub viewpoint: Viewpoint,
    pub after: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Scope {
    #[default]
    Candidate,
    Preview,
}

pub struct Pair {
    pub folder: PathBuf,
    pub before: Image,
    pub after: Image,
}

#[derive(Serialize, Deserialize)]
struct Colors {
    before: Digest,
    after: Digest,
}
impl Review {
    /// Keep transient captures and derived comparisons below the watched
    /// directory. Dropping a stage must not look like a review.json rename.
    pub fn render_stage(&self) -> Result<Stage> {
        let dir = self.folder.join("comparisons");
        fs::create_dir_all(&dir)?;
        Stage::new(&dir)
    }
    pub fn chosen(&self, scope: Scope) -> Result<&Version> {
        match scope {
            Scope::Candidate => self.data.candidate.as_ref(),
            Scope::Preview => self.data.preview.as_ref(),
        }
        .ok_or_else(|| invalid("比較できる修正案がありません。"))
    }
    pub fn comparison_frames(&self, scope: Scope) -> Result<Vec<String>> {
        let mut frames = Vec::new();
        for k in &self.chosen(scope)?.instructions {
            let i = self
                .data
                .instructions
                .get(k)
                .ok_or_else(|| invalid("missing instruction"))?;
            if !frames.contains(&i.note.frame) {
                frames.push(i.note.frame.clone());
            }
        }
        Ok(frames)
    }
    pub fn request(
        &self,
        viewpoint: Viewpoint,
        scope: Option<Scope>,
        live: bool,
        output: PathBuf,
    ) -> Result<RenderRequest> {
        viewpoint.validate().map_err(invalid)?;
        let world = |revision: Digest| -> Result<PathBuf> {
            let root = self.version(revision).join("world");
            if self.project.verify(&root)? != revision {
                return Err(invalid("captured generation changed"));
            }
            Ok(root)
        };
        let base = world(self.data.base)?;
        let candidate = scope.map(|s| world(self.chosen(s)?.revision)).transpose()?;
        let mut shots = VecDeque::new();
        if !live {
            shots.push_back(Shot {
                viewpoint,
                after: false,
            });
            if candidate.is_some() {
                shots.push_back(Shot {
                    viewpoint,
                    after: true,
                });
            }
        }
        Ok(RenderRequest {
            base,
            candidate,
            output,
            viewpoint,
            shots,
        })
    }
    fn pair_path(&self, key: &str, scope: Scope) -> Result<PathBuf> {
        let original = self
            .data
            .frames
            .get(key)
            .ok_or_else(|| invalid("unknown comparison frame"))?;
        let hash = Digest::of(&serde_json::to_vec(&(
            original,
            self.data.base,
            self.chosen(scope)?.revision,
        ))?);
        Ok(self.folder.join("comparisons").join(hash.to_string()))
    }
    pub fn comparison(&self, key: &str, scope: Scope) -> Result<Option<Pair>> {
        let folder = self.pair_path(key, scope)?;
        if !folder.exists() {
            return Ok(None);
        }
        let frame = self.frame(key)?;
        let colors: Colors = storage::read(&folder.join("compare.json"))?;
        let read = |name: &str, hash: Digest| -> Result<Image> {
            let bytes = fs::read(folder.join(name))?;
            if Digest::of(&bytes) != hash {
                return Err(invalid("damaged comparison"));
            }
            let image = Image::decode(&bytes)?;
            if image.size != frame.image.size {
                return Err(invalid("wrong comparison extent"));
            }
            Ok(image)
        };
        let before = read("before.png", colors.before)?;
        let after = read("after.png", colors.after)?;
        Ok(Some(Pair {
            folder,
            before,
            after,
        }))
    }
    /// Read the numbered before and after subdirectories of a single render batch.
    pub fn store_comparison(
        &self,
        key: &str,
        scope: Scope,
        output: &Path,
        pair_index: usize,
    ) -> Result<Pair> {
        let first = pair_index
            .checked_mul(2)
            .ok_or_else(|| invalid("invalid comparison index"))?;
        let original = self.frame(key)?;
        let stage = self.render_stage()?;
        let pair = stage.path().join("pair");
        fs::create_dir(&pair)?;
        let write = |after: bool, revision: Digest, name: &str| -> Result<Digest> {
            let dir = output.join(format!("{:04}", first + usize::from(after)));
            let frame = Frame::open(&dir, revision)?;
            let a = &original.info;
            let b = &frame.info;
            if b.after != after
                || a.viewpoint != b.viewpoint
                || a.backend != b.backend
                || a.focus_cell != b.focus_cell
                || a.viewport != b.viewport
                || a.exposure_ev != b.exposure_ev
                || a.clip_from_world != b.clip_from_world
                || a.grid != b.grid
            {
                return Err(invalid(
                    "camera, exposure or world changed during comparison",
                ));
            }
            let bytes = fs::read(dir.join("color.png"))?;
            let digest = Digest::of(&bytes);
            if digest != frame.hashes["color.png"] {
                return Err(invalid("image changed while loading"));
            }
            fs::write(pair.join(name), bytes)?;
            Ok(digest)
        };
        let colors = Colors {
            before: write(false, self.data.base, "before.png")?,
            after: write(true, self.chosen(scope)?.revision, "after.png")?,
        };
        storage::write(&pair.join("compare.json"), &colors)?;
        let folder = self.pair_path(key, scope)?;
        let _lock = storage::lock(&self.folder.join(".lock"))?;
        if self.reload()?.data.revision != self.data.revision {
            return Err(invalid("render result belongs to a previous revision"));
        }
        if !folder.exists() {
            fs::rename(pair, &folder)?;
        }
        self.comparison(key, scope)?
            .ok_or_else(|| invalid("missing comparison"))
    }
}
