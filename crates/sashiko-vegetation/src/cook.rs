//! Offline tree cooker. All parts use the same Y-up, root-relative space.
//! The input can be authored levels, the output of growth, or a static scan.
//! No renderer, scene, species name or GPU is needed to build the distant views.
mod bake;
mod reduce;
mod storage;

use crate::{Error, Mesh, tree::TreeAsset};
pub use bake::{Canopy, VIEW_COUNT, ViewLayout};
use std::sync::Arc;

/// A tightly packed, straight-alpha sRGB image and the linear base colour
/// multiplier. None for the cutoff means opaque, including when the image
/// happens to contain a transparent alpha channel.
#[derive(Clone, Debug, PartialEq)]
pub struct Surface {
    pub extent: [u32; 2],
    pub rgba: Arc<[u8]>,
    pub factor: [f32; 4],
    pub cutoff: Option<f32>,
}

impl Surface {
    pub fn solid(color: [u8; 4]) -> Self {
        Self {
            extent: [1, 1],
            rgba: color.into(),
            factor: [1.; 4],
            cutoff: None,
        }
    }

    fn validate(&self) -> Result<(), Error> {
        let [w, h] = self.extent;
        if !(1..=8192).contains(&w)
            || !(1..=8192).contains(&h)
            || self.rgba.len() != (w * h * 4) as usize
            || !self
                .factor
                .into_iter()
                .chain(self.cutoff)
                .all(|x| (0.0..=1.).contains(&x))
        {
            return Err(Error::Invalid("tree base colour"));
        }
        Ok(())
    }
}

/// Each primitive keeps its own UV chart and material at all mesh levels.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub levels: [Arc<Mesh>; 3],
    pub surface: Surface,
}

pub enum TreeSource<'a> {
    Generated(&'a TreeAsset, [Surface; 2]),
    /// Model-space primitives with node transforms already applied.
    Static(Vec<(Arc<Mesh>, Surface)>),
    /// Use a supplied chain, for instance the chart-preserving LODs of a scan.
    Levels(Vec<Part>),
}

#[derive(Debug, PartialEq)]
pub struct CookedTree {
    pub parts: Vec<Part>,
    pub canopy: Canopy,
}

fn validate(mesh: &Mesh) -> Result<(), Error> {
    if mesh.indices.is_empty()
        || u32::try_from(mesh.vertices.len()).is_err()
        || u32::try_from(mesh.indices.len()).is_err()
        || !mesh.indices.len().is_multiple_of(3)
        || mesh
            .indices
            .iter()
            .any(|&i| i as usize >= mesh.vertices.len())
        || mesh.vertices.iter().any(|v| {
            !v.position
                .to_array()
                .into_iter()
                .chain(v.uv)
                .chain(v.tangent)
                .chain(v.wind)
                .all(f32::is_finite)
                || !(0.99..=1.01).contains(&v.normal.dot(v.normal))
                || v.position
                    .to_array()
                    .into_iter()
                    .any(|x| x.abs() > 100_000.)
        })
    {
        return Err(Error::Invalid("tree primitive"));
    }
    Ok(())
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
