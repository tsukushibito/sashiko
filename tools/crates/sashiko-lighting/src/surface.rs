//! Lowered transport surfaces. The reference projection and the compute
//! packer consume the same template, map indices and scalar defaults.
use crate::{BakeError, Texture};
use sashiko_material as ir;
use std::cell::RefCell;

thread_local! {
    // Reuse per worker across bounces, rays and materials.
    static SCRATCH:RefCell<sashiko_material_cook::ProjectionScratch>=RefCell::default();
}

/// A material specialized for the bake. Texture IDs index the scene texture table.
#[derive(Clone, Debug)]
pub struct BakeMaterial {
    pub(crate) instance: ir::MaterialInstance,
    pub(crate) images: Vec<Option<usize>>,
}

impl Default for BakeMaterial {
    fn default() -> Self {
        Self::diffuse([1.; 3], [0.; 3]).expect("default dielectric")
    }
}

fn graph_sample<'a>(
    images: &'a [Option<usize>],
    textures: &'a [Texture],
) -> impl Fn(usize, &ir::MapBinding, [f32; 2]) -> [f32; 4] + 'a {
    |i, binding, coord| {
        textures[images[i].expect("validated non-normal binding")]
            .sample(coord, binding.texture.sampler)
    }
}

impl BakeMaterial {
    /// An untextured dielectric for procedural diffuse geometry.
    pub fn diffuse(color: [f32; 3], emission_nits: [f32; 3]) -> Result<Self, BakeError> {
        let surface = ir::Material {
            base_color: color.into(),
            emission_nits: emission_nits.into(),
            ..Default::default()
        };
        let t = ir::MaterialGraph::from(surface)
            .compile()
            .map_err(|_| BakeError("invalid diffuse material"))?;
        Self::from_template(&t, Vec::new())
    }

    /// Keep indices aligned with the shading template. Normal maps are unused
    /// by geometric ray intersections and need no decoded CPU image.
    pub fn from_template(
        t: &ir::MaterialTemplate,
        images: Vec<Option<usize>>,
    ) -> Result<Self, BakeError> {
        if t.maps().len() != images.len()
            || t.maps()
                .iter()
                .zip(&images)
                .any(|(m, i)| m.kind != ir::SampleKind::Normal && i.is_none())
        {
            return Err(BakeError("invalid transport material texture list"));
        }
        Ok(Self {
            instance: t.instantiate(),
            images,
        })
    }

    pub fn masked(&self) -> bool {
        self.instance.template().coverage().mode == ir::AlphaMode::Mask
    }

    /// Only an opaque, texture-independent projection is suitable for
    /// explicit emitter sampling in the constant diffuse estimator.
    pub fn constant(&self) -> Option<sashiko_material_cook::Response> {
        if self.instance.template().coverage().mode != ir::AlphaMode::Opaque
            || !self.images.is_empty()
        {
            return None;
        }
        self.evaluate([[0.; 2]; 2], &[])
    }

    pub(crate) fn empty_mask(&self) -> bool {
        let c = self.instance.template().coverage();
        self.masked() && c.maps == 0 && !self.covered(|| [[0.; 2]; 2], &[])
    }
    pub(crate) fn validate(&self, textures: &[Texture]) -> Result<(), BakeError> {
        if self.images.iter().flatten().any(|&id| id >= textures.len()) {
            return Err(BakeError("invalid diffuse bake material texture"));
        }
        Ok(())
    }

    /// Opaque rays need no UV interpolation, scratch or texture fetches.
    pub(crate) fn covered(&self, uv: impl FnOnce() -> [[f32; 2]; 2], textures: &[Texture]) -> bool {
        self.instance.template().coverage().mode == ir::AlphaMode::Opaque
            || SCRATCH.with_borrow_mut(|scratch| {
                scratch
                    .covered(&self.instance, uv(), graph_sample(&self.images, textures))
                    .unwrap_or(false)
            })
    }

    pub(crate) fn evaluate(
        &self,
        uv: [[f32; 2]; 2],
        textures: &[Texture],
    ) -> Option<sashiko_material_cook::Response> {
        SCRATCH
            .with_borrow_mut(|scratch| {
                scratch.project(&self.instance, uv, graph_sample(&self.images, textures))
            })
            .ok()
            .flatten()
    }
}
