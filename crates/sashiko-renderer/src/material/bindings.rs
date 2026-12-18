//! Graph-local material bindings and the typed terrain, leaf and character inputs.
use super::{AlphaMode, ArgumentLayout, MaterialProjection, MaterialUniform};
use sashiko_renderer_core::{
    graph::{Binding, BindingResource, Graph, GraphError, ImageView},
    program::SamplerDescriptor,
};

/// Resource slots reserved for terrain, leaf atlases and characters.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MaterialTextures<T = ImageView> {
    pub base_color: T,
    pub normal: T,
    pub orm: T,
    pub emissive: T,
}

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

impl<T> MaterialTextures<T> {
    pub fn map<U>(self, mut f: impl FnMut(T) -> U) -> MaterialTextures<U> {
        MaterialTextures {
            base_color: f(self.base_color),
            normal: f(self.normal),
            orm: f(self.orm),
            emissive: f(self.emissive),
        }
    }
}

impl<T: Copy> MaterialTextures<Option<T>> {
    /// Fill omitted maps. Complete sets need no defaults.
    pub fn resolve(self, defaults: Option<MaterialTextures<T>>) -> Option<MaterialTextures<T>> {
        Some(MaterialTextures {
            base_color: self.base_color.or(defaults.map(|d| d.base_color))?,
            normal: self.normal.or(defaults.map(|d| d.normal))?,
            orm: self.orm.or(defaults.map(|d| d.orm))?,
            emissive: self.emissive.or(defaults.map(|d| d.emissive))?,
        })
    }
}

/// Sampling state for each material map. Masked shadows use the base-color sampler.
pub type MaterialSamplers = MaterialTextures<SamplerDescriptor>;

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

    /// Write the material portion only. The caller owns geometry and lighting.
    /// Coverage uses the exact same prefix of the resolved arguments and views.
    pub(crate) fn write_bindings(
        self,
        graph: &Graph,
        projection: MaterialProjection,
        argument_bytes: u64,
        bindings: &mut [Binding],
    ) -> Result<usize, GraphError> {
        bindings[0] = self.factors.binding(graph)?;
        let image = |binding, view| Binding {
            group: 1,
            binding,
            resource: BindingResource::ImageView(view),
        };
        let sampler = |binding, state| Binding {
            group: 1,
            binding,
            resource: BindingResource::Sampler(state),
        };
        match self.inputs {
            Inputs::Compiled(c) => {
                if let BindingResource::Buffer { ref mut size, .. } = bindings[0].resource {
                    *size = argument_bytes;
                }
                let count = c.map_count(projection != MaterialProjection::Surface);
                for (i, (view, state)) in graph.sampled_image_pairs(c.maps)?.take(count).enumerate()
                {
                    bindings[1 + 2 * i] = image(i as u32, view);
                    bindings[2 + 2 * i] = sampler(ArgumentLayout::sampler_slot(i), state);
                }
                Ok(1 + 2 * count)
            }
            Inputs::Standard(maps, samplers) => {
                bindings[1] = image(0, maps.base_color);
                if projection == MaterialProjection::Coverage {
                    bindings[2] = sampler(4, samplers.base_color);
                    return Ok(3);
                }
                bindings[2..9].copy_from_slice(&[
                    image(1, maps.normal),
                    image(2, maps.orm),
                    image(3, maps.emissive),
                    sampler(4, samplers.base_color),
                    sampler(5, samplers.normal),
                    sampler(6, samplers.orm),
                    sampler(7, samplers.emissive),
                ]);
                Ok(9)
            }
        }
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
