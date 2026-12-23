//! Immutable tree model and its wire format.
mod canopy;
pub mod relief;
mod storage;
use crate::{Error, Mesh};
pub use canopy::{Canopy, GUTTER, Tile, VIEW_COUNT, ViewLayout, axes, grid};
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

    pub fn validate(&self) -> Result<(), Error> {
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

#[derive(Debug, PartialEq)]
pub struct CookedTree {
    pub parts: Vec<Part>,
    pub canopy: Canopy,
}

pub fn validate(mesh: &Mesh) -> Result<(), Error> {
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
