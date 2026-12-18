//! Exact four-map projection shared by baking, cooking and rasterization.
//! The projection contains no renderer handles or device-specific layout.
use crate::*;

/// The standard material maps. Base color and emissive use sRGB views for
/// sRGB-encoded assets. Normal and ORM use linear views. ORM stores occlusion,
/// roughness and metallic in the red, green and blue channels.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StandardMaps<T> {
    pub base_color: T,
    pub normal: T,
    pub orm: T,
    pub emissive: T,
}

impl<T: Copy> StandardMaps<T> {
    pub const fn uniform(value: T) -> Self {
        Self {
            base_color: value,
            normal: value,
            orm: value,
            emissive: value,
        }
    }
}

impl<T> StandardMaps<T> {
    pub fn map<U>(self, mut f: impl FnMut(T) -> U) -> StandardMaps<U> {
        StandardMaps {
            base_color: f(self.base_color),
            normal: f(self.normal),
            orm: f(self.orm),
            emissive: f(self.emissive),
        }
    }
}

impl<T: Copy> StandardMaps<Option<T>> {
    /// Fill omitted maps. Complete sets need no defaults.
    pub fn resolve(self, defaults: Option<StandardMaps<T>>) -> Option<StandardMaps<T>> {
        Some(StandardMaps {
            base_color: self.base_color.or(defaults.map(|d| d.base_color))?,
            normal: self.normal.or(defaults.map(|d| d.normal))?,
            orm: self.orm.or(defaults.map(|d| d.orm))?,
            emissive: self.emissive.or(defaults.map(|d| d.emissive))?,
        })
    }
}

/// Immutable single surface representable by the standard PBR texture set.
#[derive(Clone, Copy, Debug)]
pub struct StandardSurface {
    pub base_color: [f32; 4],
    pub emissive_nits: Rgb,
    pub normal_scale: f32,
    pub normal_encoding: NormalEncoding,
    pub metallic: f32,
    pub roughness: f32,
    pub diffuse_model: DiffuseModel,
    pub diffuse_roughness: Option<f32>,
    pub occlusion_strength: f32,
    pub alpha_mode: AlphaMode,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    /// Indices in MaterialTemplate::maps, including repeated image uses.
    pub slots: StandardMaps<Option<usize>>,
    pub samplers: StandardMaps<Sampler>,
}

impl MaterialTemplate {
    /// A distant shader can drop its UV1 reads while keeping a wide vertex
    /// stream. That stream cannot be used with the standard UV0 layout.
    pub fn standard_surface(&self) -> Option<StandardSurface> {
        let [Operation::Surface(s)] = self.operations() else {
            return None;
        };
        if self.requires_uv1_layout()
            || !self.parameters().is_empty()
            || self.maps().iter().any(|m| m.texture.uv != Uv::default())
            || s.detail_color.is_some()
            || s.detail_normal.is_some()
        {
            return None;
        }
        let lane = |v: ValueRef, i: usize| match v {
            ValueRef::Uniform(base) => self.defaults()[base + i],
            ValueRef::Literal(x) => x[i],
        };
        let scalar = |v: Value| lane(v.factor, 0);
        let rgb = |v: Value| std::array::from_fn(|i| lane(v.factor, i));
        let constant = |v: Value, x| v.sample.is_none() && scalar(v) == x;
        let coverage = self.coverage();
        let base = s.base_color.sample.map(|(i, _)| i);
        let orm = s.roughness.sample.map(|(i, _)| i);
        if (!constant(s.metallic, 1.)
            && (!constant(s.ior, 1.5)
                || !constant(s.specular, 1.)
                || s.specular_color.sample.is_some()
                || rgb(s.specular_color) != [1.; 3]))
            || s.roughness.sample != orm.map(|i| (i, Channel::G))
            || s.metallic.sample != orm.map(|i| (i, Channel::B))
            || (s.ao.sample.is_some() && s.ao.sample != orm.map(|i| (i, Channel::R)))
            || scalar(s.ao) != 1.
            || s.ao_strength.sample.is_some()
            || s.diffuse_roughness.is_some_and(|v| v.sample.is_some())
            || (coverage.mode != AlphaMode::Opaque
                && coverage.opacity.sample != base.map(|i| (i, Channel::A)))
        {
            return None;
        }
        let slots = StandardMaps {
            base_color: base,
            orm,
            normal: s.normal.map(|n| n.map),
            emissive: s.emission_nits.sample.map(|(i, _)| i),
        };
        let [r, g, b] = rgb(s.base_color);
        Some(StandardSurface {
            base_color: [r, g, b, scalar(coverage.opacity)],
            emissive_nits: rgb(s.emission_nits),
            normal_scale: s.normal.map_or(1., |n| lane(n.scale, 0)),
            normal_encoding: s.normal.map(|n| n.encoding).unwrap_or_default(),
            metallic: scalar(s.metallic),
            roughness: scalar(s.roughness),
            diffuse_model: s.diffuse_model,
            diffuse_roughness: s.diffuse_roughness.map(scalar),
            // glTF leaves R unspecified if only metallicRoughness is bound.
            occlusion_strength: if orm.is_some() && s.ao.sample.is_none() {
                0.
            } else {
                scalar(s.ao_strength)
            },
            alpha_mode: coverage.mode,
            alpha_cutoff: if coverage.mode == AlphaMode::Mask {
                scalar(coverage.cutoff)
            } else {
                0.5
            },
            double_sided: coverage.double_sided,
            slots,
            samplers: slots.map(|slot| {
                slot.map(|i| self.maps()[i].texture.sampler)
                    .unwrap_or_default()
            }),
        })
    }
}
