//! Offline tree cooker. All parts use the same Y-up, root-relative space.
//! The input can be authored levels, the output of growth, or a static scan.
//! No renderer, scene, species name or GPU is needed to build the distant views.
mod bake;
mod reduce;

use crate::{Error, Mesh, tree::TreeAsset};
use sashiko_vegetation::model::validate;
pub use sashiko_vegetation::model::{Canopy, CookedTree, Part, Surface, VIEW_COUNT, ViewLayout};
use std::sync::Arc;

pub enum TreeSource<'a> {
    Generated(&'a TreeAsset, [Surface; 2]),
    /// Model-space primitives with node transforms already applied.
    Static(Vec<(Arc<Mesh>, Surface)>),
    /// Use a supplied chain, for instance the chart-preserving LODs of a scan.
    Levels(Vec<Part>),
}

// Share the triangle budget across materials. Even one million triangles
// overflows a 32-bit intermediate when scaling by the middle LOD budget.
fn triangle_targets(count: usize, total: u64) -> [usize; 2] {
    [4_800, 1_600].map(|limit| (limit * count as u64 / total.max(10_000)).max(1) as usize)
}

/// Bake three solid mesh levels, a depth-fitted 256-triangle crown and
/// directional impostors. LOD selection uses the height of the actual asset.
pub fn cook_tree(source: TreeSource<'_>) -> Result<CookedTree, Error> {
    let count = match &source {
        TreeSource::Generated(_, surfaces) => surfaces.len(),
        TreeSource::Static(primitives) => primitives.len(),
        TreeSource::Levels(parts) => parts.len(),
    };
    if !(1..=256).contains(&count) {
        return Err(Error::Invalid("tree part count"));
    }
    let parts = match source {
        TreeSource::Generated(tree, surfaces) => surfaces
            .into_iter()
            .enumerate()
            .map(|(i, surface)| Part {
                levels: tree.lods.each_ref().map(|l| {
                    if i == 0 {
                        l.wood.clone()
                    } else {
                        l.foliage.clone()
                    }
                }),
                surface,
            })
            .collect(),
        TreeSource::Static(primitives) => {
            let mut total = 0;
            for (mesh, surface) in &primitives {
                validate(mesh)?;
                surface.validate()?;
                total += (mesh.indices.len() / 3) as u64;
            }
            let mut parts = Vec::with_capacity(count);
            for (source, surface) in primitives {
                let [mid_target, far_target] = triangle_targets(source.indices.len() / 3, total);
                let middle = reduce::simplify(&source, mid_target);
                let far = reduce::simplify(&middle, far_target);
                parts.push(Part {
                    levels: [source, middle, far],
                    surface,
                });
            }
            parts
        }
        TreeSource::Levels(parts) => parts,
    };
    for part in &parts {
        part.surface.validate()?;
        for mesh in &part.levels {
            validate(mesh)?;
        }
    }
    let canopy = bake::bake(&parts)?;
    Ok(CookedTree { parts, canopy })
}

#[cfg(test)]
mod tests;
