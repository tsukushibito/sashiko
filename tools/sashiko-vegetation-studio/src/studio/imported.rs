//! Prepare the same rendered levels as the editable tree, without
//! constructing a new specimen or trusting a filename for the tree type.
use super::{CookedTree, Result};
use sashiko_vegetation_cook::cooked::{TreeMap, woodland};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub struct Imported {
    pub model: CookedTree,
    pub woodland: Option<Woodland>,
}
pub struct Woodland {
    pub lobes: woodland::volume::Volumes,
    pub bank: Vec<u8>,
    pub height: f32,
    pub shoot_span: f32,
}

impl Imported {
    pub fn read(path: &Path) -> Result<Self> {
        if fs::metadata(path)?.len() > 512 << 20 {
            return Err("tree file exceeds 512 MiB".into());
        }
        let (model, library) = CookedTree::decode_with_library(&fs::read(path)?)?;
        let woodland = if let Some(library) = library {
            let shoots = library.shoot_count();
            let height = library.height;
            let shoot_span = super::shoot_span(&library);
            drop(library);
            let file = bank_path(path)?;
            let length = TreeMap::ALL
                .into_iter()
                .map(TreeMap::mip_bytes)
                .sum::<usize>();
            if fs::metadata(&file)?.len() != length as u64 {
                return Err(
                    format!("unexpected woodland material size at {}", file.display()).into(),
                );
            }
            let bank = fs::read(file)?;
            woodland::check(&model, &bank)?;
            let lobes = woodland::volume::build(
                &model.canopy,
                &model.parts[0].levels[2],
                &model.parts[1].levels[2],
                shoots,
            )?;
            Some(Woodland {
                lobes,
                bank,
                height,
                shoot_span,
            })
        } else {
            None
        };
        Ok(Self { model, woodland })
    }
}

fn bank_path(path: &Path) -> Result<PathBuf> {
    // Studio's model.tree and model.foliage take precedence. The meadow
    // also packages <species>-<seed>.tree beside <species>.foliage.
    let single = path.with_extension("foliage");
    if single.try_exists()? {
        return Ok(single);
    }
    if let Some((name, id)) = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.rsplit_once('-'))
        && !name.is_empty()
        && id.parse::<u64>().is_ok()
    {
        let shared = path.with_file_name(format!("{name}.foliage"));
        if shared.try_exists()? {
            return Ok(shared);
        }
    }
    Err(format!(
        "woodland tree requires its matching .foliage beside {}",
        path.display()
    )
    .into())
}
