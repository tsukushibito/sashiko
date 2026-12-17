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
    inputs: Inputs,
}

#[derive(Clone, Copy, Debug)]
enum Inputs {
    Standard(MaterialTextures, MaterialSamplers),
    Compiled(super::compiled::Resolved),
}

impl GraphMaterial {
    /// Use linear filtering and repeat addressing on all standard maps.
    pub const fn new(factors: MaterialUniform, textures: MaterialTextures) -> Self {
        Self::sampled(
            factors,
            textures,
            MaterialSamplers::uniform(SamplerDescriptor::LinearRepeat),
        )
    }
    /// Bind explicit views to a standalone standard uniform. Resolved library
    /// materials retain their own map presence, atlas tags and argument layout.
    pub const fn sampled(
        factors: MaterialUniform,
        textures: MaterialTextures,
        samplers: MaterialSamplers,
    ) -> Self {
        Self {
            factors,
            inputs: Inputs::Standard(textures, samplers),
        }
    }
    pub(super) fn from_graph(factors: MaterialUniform, surface: super::compiled::Resolved) -> Self {
        Self {
            factors,
            inputs: Inputs::Compiled(surface),
        }
    }
    pub(crate) fn compiled(&self) -> Option<super::compiled::Resolved> {
        match self.inputs {
            Inputs::Compiled(surface) => Some(surface),
            _ => None,
        }
    }
    pub const fn alpha_mode(self) -> AlphaMode {
        self.factors.alpha_mode()
    }
    pub(crate) fn vertex_stride(self) -> u32 {
        if self.compiled().is_some_and(|c| c.key.vertex_uv1) {
            crate::pbr::PbrVertex::UV1_STRIDE
        } else {
            crate::pbr::PbrVertex::STRIDE
        }
    }
    /// Override filtering and addressing without changing the resolved map set.
    pub fn with_samplers(self, samplers: MaterialSamplers) -> Result<Self, GraphError> {
        let (textures, _) = self.standard_maps()?;
        Ok(Self::sampled(self.factors, textures, samplers))
    }

    // The material's constants may include absent bindings, atlas tags or a
    // compiled argument block. They are not standalone MaterialFactors.
    pub(crate) const fn factors(self) -> MaterialUniform {
        self.factors
    }
    /// Get the built-in map layout for passes using its fixed interface.
    pub fn standard_maps(&self) -> Result<(MaterialTextures, MaterialSamplers), GraphError> {
        match self.inputs {
            Inputs::Standard(maps, samplers) => Ok((maps, samplers)),
            Inputs::Compiled(_) => Err(GraphError::invalid_input(
                "this pass requires standard material maps",
            )),
        }
    }
}
