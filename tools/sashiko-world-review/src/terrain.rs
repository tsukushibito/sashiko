//! Embed the same local inbox in a project's CLI and interactive editor.
use crate::{Digest, Result, invalid, storage, terrain_store};
use clap::Subcommand;
use sashiko_world_cook::terrain::{Geology, TerrainDocument, TerrainOperation, heightmap};
use sashiko_world_review_core::terrain::TerrainReview;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Subcommand, Debug)]
pub enum TerrainCommand {
    /// Show the current source digest, pending requests and layer IDs.
    Status,
    /// Validate the prepared surface and referenced materials without publishing.
    Validate,
    Palette {
        file: PathBuf,
    },
    /// Apply a JSON array of direct TerrainOperation edits and retain undo history.
    Edit {
        #[arg(long)]
        file: PathBuf,
    },
    /// Start a local case and print the prompt to copy into chat.
    Request {
        #[arg(long, allow_hyphen_values = true)]
        x: f32,
        #[arg(long, allow_hyphen_values = true)]
        z: f32,
        #[arg(long)]
        radius: f32,
        text: String,
    },
    /// Return one or more independent proposal parts without accepting anything.
    Propose {
        key: String,
        #[arg(long)]
        base: Digest,
        #[arg(long)]
        file: PathBuf,
    },
    /// Compute a candidate from the exact set of parts and return a review token.
    Preview {
        #[arg(required = true)]
        keys: Vec<String>,
    },
    /// Adopt the preview only if the case, selection and operations still match.
    Accept {
        #[arg(long)]
        token: Digest,
        #[arg(required = true)]
        keys: Vec<String>,
    },
    Reject {
        key: String,
        #[arg(long)]
        rework: bool,
    },
    Undo,
    Redo,
    /// Publish the current source as a verified runtime package in world/.
    Publish {
        #[arg(long)]
        maps: Option<PathBuf>,
    },
    Export {
        #[arg(long)]
        base: Option<Digest>,
        #[arg(long)]
        target: Digest,
        destination: PathBuf,
    },
    Import {
        patch: PathBuf,
    },
    Rollback {
        expected: Digest,
        target: Digest,
    },
    /// Write the final surface. PNG requires a range. Raw .f32 uses metres.
    HeightOut {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        low: Option<f32>,
        #[arg(long, allow_hyphen_values = true)]
        high: Option<f32>,
    },
    /// Replace generation and layers with an imported heightmap. Undo is available.
    HeightIn {
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        low: Option<f32>,
        #[arg(long, allow_hyphen_values = true)]
        high: Option<f32>,
    },
}

fn height_range(file: &Path, lo: Option<f32>, hi: Option<f32>) -> Result<Option<[f32; 2]>> {
    match (file.extension().and_then(|e| e.to_str()), lo, hi) {
        (Some("f32"), None, None) => Ok(None),
        (Some("png"), Some(a), Some(b)) => Ok(Some([a, b])),
        _ => Err(invalid("use .f32 or .png --low <m> --high <m>")),
    }
}
fn publication(p: terrain_store::Publication) -> Value {
    json!({"revision":p.revision,"written":p.written,"object_bytes":p.bytes})
}

impl TerrainCommand {
    pub fn run(self, folder: &Path, initial: impl FnOnce() -> TerrainDocument) -> Result<Value> {
        let mut desk = TerrainReview::open(folder, initial)?;
        let package = desk.folder().join("world");
        match self {
            Self::Status => (),
            Self::Validate => {
                desk.cook().prepared()?;
            }
            Self::Palette { file } => {
                let mut doc = desk.cook().document().clone();
                doc.palette = storage::read(&file)?;
                if &doc != desk.cook().document() {
                    desk.replace(doc)?;
                }
            }
            Self::Edit { file } => {
                let ops: Vec<TerrainOperation> = storage::read(&file)?;
                desk.edit(&ops)?;
            }
            Self::Request { x, z, radius, text } => {
                let y = desk
                    .surface()
                    .height([x, z])
                    .ok_or_else(|| invalid("outside terrain"))?;
                let key = desk.request(&text, [x, z], radius, [x, y + 2., z])?;
                return Ok(json!({"key":key,"base":desk.data().base,"prompt":desk.prompt(&key)?}));
            }
            Self::Propose { key, base, file } => {
                let parts = desk.propose(&key, base, storage::read(&file)?)?;
                return Ok(json!({"parts":parts,"revision":desk.data().revision}));
            }
            Self::Preview { keys } => {
                let candidate = desk.preview(&keys)?;
                let change = candidate.changes();
                return Ok(
                    json!({"token":candidate.token(),"parts":candidate.keys(),"changed_tiles":change.samples,"shading":change.shading,"contacts":change.collision,"drainage":change.drainage}),
                );
            }
            Self::Accept { keys, token } => {
                let preview = desk.preview(&keys)?;
                if preview.token() != token {
                    return Err(invalid("preview no longer matches this selection"));
                }
                desk.accept(preview)?;
            }
            Self::Reject { key, rework } => desk.reject(&key, rework)?,
            Self::Undo => {
                desk.history(false)?;
            }
            Self::Redo => {
                desk.history(true)?;
            }
            Self::Publish { maps } => return Ok(publication(desk.publish_with(maps.as_deref())?)),
            Self::Export {
                target,
                base,
                destination,
            } => {
                return Ok(publication(terrain_store::export(
                    &package,
                    &destination,
                    base,
                    target,
                )?));
            }
            Self::Import { patch } => {
                return Ok(publication(terrain_store::import(&package, &patch)?));
            }
            Self::Rollback { expected, target } => {
                terrain_store::rollback(&package, expected, target)?;
                return Ok(json!({"revision":target}));
            }
            Self::HeightOut { file, low, high } => {
                let bytes = match height_range(&file, low, high)? {
                    None => heightmap::raw_f32(desk.surface()),
                    Some(range) => heightmap::png16(desk.surface(), range)?,
                };
                storage::atomic(&file, &bytes)?;
                return Ok(json!({"file":file,"bytes":bytes.len()}));
            }
            Self::HeightIn { file, low, high } => {
                let bytes = fs::read(&file)?;
                let mut recipe = desk.cook().document().recipe.clone();
                recipe.source = match height_range(&file, low, high)? {
                    None => heightmap::read_f32(recipe.grid, &bytes, Geology::Alluvium)?,
                    Some(range) => {
                        heightmap::read_png16(recipe.grid, &bytes, range, Geology::Alluvium)?
                    }
                };
                recipe.erosion.steps = 0;
                let mut doc = TerrainDocument::new(recipe);
                doc.rivers = desk.cook().document().rivers.map(|mut r| {
                    r.min_catchment_m2 = None;
                    r
                });
                desk.replace(doc)?;
            }
        }
        let source = desk.cook().document();
        Ok(
            json!({"case":desk.data(),"folder":desk.folder(),"grid":source.recipe.grid,
            "layers":source.layers.iter().map(|l|json!({"name":l.name,"id":l.id,"locked":l.locked,"enabled":l.enabled})).collect::<Vec<_>>()}),
        )
    }
}
