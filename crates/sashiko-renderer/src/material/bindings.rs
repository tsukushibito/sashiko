//! Standard surface maps and their graph-local bindings.
use super::{AlphaMode, MaterialUniform};
use sashiko_renderer_core::{
    graph::{GraphError, ImageView},
    program::SamplerDescriptor,
};

/// The standard material maps. Base color and emissive use sRGB views for
/// sRGB-encoded assets. Normal and ORM use linear views. ORM stores occlusion,
/// roughness and metallic in the red, green and blue channels.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MaterialTextures<T = ImageView> {
    pub base_color: T,
    pub normal: T,
    pub orm: T,
    pub emissive: T,
}

/// Sampling state for each material map. Masked shadows use the base-color sampler.
pub type MaterialSamplers = MaterialTextures<SamplerDescriptor>;

impl<T: Copy> MaterialTextures<T> {
    pub const fn uniform(value: T) -> Self {
        Self {
            base_color: value,
            normal: value,
            orm: value,
            emissive: value,
        }
    }
}

impl MaterialTextures<Option<ImageView>> {
    /// Fill omitted material maps. Complete sets do not need defaults.
    pub fn resolve(
        self,
        defaults: Option<MaterialTextures>,
    ) -> Result<MaterialTextures, GraphError> {
        let resolve = |view: Option<ImageView>, fallback| {
            view.or(fallback)
                .ok_or_else(|| GraphError::invalid_input("missing material texture defaults"))
        };
        Ok(MaterialTextures {
            base_color: resolve(self.base_color, defaults.map(|d| d.base_color))?,
            normal: resolve(self.normal, defaults.map(|d| d.normal))?,
            orm: resolve(self.orm, defaults.map(|d| d.orm))?,
            emissive: resolve(self.emissive, defaults.map(|d| d.emissive))?,
        })
    }
}

/// Graph-local factors and texture views. The alpha mode comes from the same
/// upload that supplies the shader factors.
#[derive(Clone, Copy, Debug)]
pub struct GraphMaterial {
    factors: MaterialUniform,
    textures: MaterialTextures,
    samplers: MaterialSamplers,
}

impl GraphMaterial {
    /// Use linear filtering and repeat addressing on all material maps.
    pub const fn new(factors: MaterialUniform, textures: MaterialTextures) -> Self {
        Self {
            factors,
            textures,
            samplers: MaterialSamplers::uniform(SamplerDescriptor::LinearRepeat),
        }
    }

    #[must_use]
    pub const fn with_samplers(mut self, samplers: MaterialSamplers) -> Self {
        self.samplers = samplers;
        self
    }

    pub const fn alpha_mode(self) -> AlphaMode {
        self.factors.alpha_mode()
    }

    pub const fn factors(self) -> MaterialUniform {
        self.factors
    }
    pub const fn samplers(self) -> MaterialSamplers {
        self.samplers
    }
    pub const fn textures(self) -> MaterialTextures {
        self.textures
    }
}
