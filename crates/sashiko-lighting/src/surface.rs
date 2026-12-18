//! Lowered transport surfaces. The reference projection and the compute
//! packer consume the same template, map indices and scalar defaults.
use crate::{BakeError, Material, Texture};
use sashiko_material as ir;
use std::cell::RefCell;

thread_local! {
    // Reuse per worker across bounces, rays and materials.
    static SCRATCH:RefCell<ir::ProjectionScratch>=RefCell::default();
}

#[derive(Debug)]
pub(crate) enum Source {
    Standard(Material, f32),
    Graph {
        instance: ir::MaterialInstance,
        images: Vec<Option<usize>>,
    },
}

/// A material specialized for the bake. Texture IDs index the scene texture table.
#[derive(Debug)]
pub struct BakeMaterial(pub(crate) Source);

impl From<Material> for BakeMaterial {
    fn from(value: Material) -> Self {
        Self(Source::Standard(value, 0.))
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
        if let Some(f) = t.standard_surface() {
            let slots = f.slots.map(|slot| slot.and_then(|i| images[i]));
            return Ok(Self(Source::Standard(
                Material {
                    diffuse: f.base_color[..3].try_into().unwrap(),
                    emissive_nits: f.emissive_nits,
                    samplers: f.samplers,
                    base_texture: slots.base_color,
                    orm_texture: slots.orm,
                    emission_texture: slots.emissive,
                    metallic: f.metallic,
                    roughness: f.roughness,
                    opacity: f.base_color[3],
                    alpha_cutoff: (f.alpha_mode == ir::AlphaMode::Mask).then_some(f.alpha_cutoff),
                },
                f.occlusion_strength,
            )));
        }
        Ok(Self(Source::Graph {
            instance: t.instantiate(),
            images,
        }))
    }

    pub fn masked(&self) -> bool {
        match &self.0 {
            Source::Standard(m, _) => m.alpha_cutoff.is_some(),
            Source::Graph { instance, .. } => {
                instance.template().coverage().mode == ir::AlphaMode::Mask
            }
        }
    }

    pub fn constant(&self) -> Option<Material> {
        match self.0 {
            Source::Standard(m, _)
                if m.alpha_cutoff.is_none()
                    && m.base_texture.is_none()
                    && m.orm_texture.is_none()
                    && m.emission_texture.is_none() =>
            {
                Some(m)
            }
            _ => None,
        }
    }

    pub(crate) fn empty_mask(&self) -> bool {
        match &self.0 {
            Source::Standard(m, _) => m
                .alpha_cutoff
                .is_some_and(|cutoff| m.base_texture.is_none() && m.opacity < cutoff),
            Source::Graph { instance, .. } => {
                let c = instance.template().coverage();
                let value = |v: ir::Value| match v.factor {
                    ir::ValueRef::Uniform(n) => instance.values()[n],
                    ir::ValueRef::Literal(v) => v[0],
                };
                self.masked() && c.maps == 0 && value(c.opacity) < value(c.cutoff)
            }
        }
    }
    pub(crate) fn validate(&self, textures: &[Texture]) -> Result<(), BakeError> {
        let valid = |i: &usize| *i < textures.len();
        let ok = match &self.0 {
            Source::Standard(m, _) => {
                crate::nonnegative(m.diffuse)
                    && m.diffuse.into_iter().all(|x| x <= 1.)
                    && crate::nonnegative(m.emissive_nits)
                    && [m.base_texture, m.orm_texture, m.emission_texture]
                        .iter()
                        .flatten()
                        .all(valid)
                    && [m.opacity, m.metallic, m.roughness]
                        .iter()
                        .all(|v| (0.0..=1.0).contains(v))
                    && m.alpha_cutoff.is_none_or(|x| x.is_finite() && x >= 0.)
            }
            Source::Graph { images, .. } => images.iter().flatten().all(valid),
        };
        if !ok {
            return Err(BakeError("invalid diffuse bake material"));
        }
        Ok(())
    }
    /// A candidate only needs opacity. Keep opaque rays free of UV
    /// interpolation, thread-local scratch and texture fetches.
    pub(crate) fn covered(&self, uv: impl FnOnce() -> [[f32; 2]; 2], textures: &[Texture]) -> bool {
        match &self.0 {
            Source::Standard(m, _) => m.alpha_cutoff.is_none_or(|cutoff| {
                let alpha = m.base_texture.map_or(1., |i| {
                    textures[i].sample(uv()[0], m.samplers.base_color)[3]
                });
                m.opacity * alpha >= cutoff
            }),
            Source::Graph { instance, images } => {
                instance.template().coverage().mode == ir::AlphaMode::Opaque
                    || SCRATCH.with_borrow_mut(|scratch| {
                        scratch
                            .covered(instance, uv(), graph_sample(images, textures))
                            .unwrap_or(false)
                    })
            }
        }
    }

    pub(crate) fn evaluate(&self, uv: [[f32; 2]; 2], textures: &[Texture]) -> Option<ir::Response> {
        match &self.0 {
            Source::Standard(m, strength) => {
                let sample = |id: Option<usize>, sampler| {
                    id.map_or([1.; 4], |i| textures[i].sample(uv[0], sampler))
                };
                let tex = sample(m.base_texture, m.samplers.base_color);
                if m.alpha_cutoff
                    .is_some_and(|cutoff| m.opacity * tex[3] < cutoff)
                {
                    return None;
                }
                let orm = sample(m.orm_texture, m.samplers.orm);
                let emitted = sample(m.emission_texture, m.samplers.emissive);
                let metal = m.metallic * orm[2].min(1.);
                let base = |i: usize| m.diffuse[i] * tex[i].min(1.);
                Some(ir::Response {
                    diffuse: std::array::from_fn(|i| base(i) * (1. - metal)),
                    emission_nits: std::array::from_fn(|i| m.emissive_nits[i] * emitted[i]),
                    ao: 1. + strength * (orm[0].min(1.) - 1.),
                    f0: std::array::from_fn(|i| 0.04 * (1. - metal) + metal * base(i)),
                    metallic: metal,
                    roughness: m.roughness * orm[1].min(1.),
                    alpha: 1.,
                    normal: [0., 0., 1.],
                    ..Default::default()
                })
            }
            Source::Graph { instance, images } => SCRATCH
                .with_borrow_mut(|scratch| {
                    scratch.project(instance, uv, graph_sample(images, textures))
                })
                .ok()
                .flatten(),
        }
    }
}
