//! Graph-local material bindings and the typed terrain, leaf and character inputs.
use super::{AlphaMode, ArgumentLayout, MaterialProjection, MaterialUniform};
use crate::core::{
    graph::{Binding, BindingResource, Graph, GraphError, ImageView},
    program::SamplerDescriptor,
};

/// Resource slots reserved for terrain, leaf atlases and characters.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct SpecialTextures<T = ImageView> {
    pub base_color: T,
    pub normal: T,
    pub orm: T,
    pub emissive: T,
}

impl<T: Copy> SpecialTextures<Option<T>> {
    /// Fill omitted maps. Complete sets need no defaults.
    pub fn resolve(self, defaults: Option<SpecialTextures<T>>) -> Option<SpecialTextures<T>> {
        Some(SpecialTextures {
            base_color: self.base_color.or(defaults.map(|d| d.base_color))?,
            normal: self.normal.or(defaults.map(|d| d.normal))?,
            orm: self.orm.or(defaults.map(|d| d.orm))?,
            emissive: self.emissive.or(defaults.map(|d| d.emissive))?,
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
    Special(SpecialTextures, Option<super::LeafFill>),
    Compiled(super::compiled::Resolved),
}

impl GraphMaterial {
    pub(super) const fn special(
        factors: MaterialUniform,
        textures: SpecialTextures,
        fill: Option<super::LeafFill>,
    ) -> Self {
        Self {
            factors,
            inputs: Inputs::Special(textures, fill),
        }
    }
    /// Preserve eligibility across argument promotion. Both the indirect
    /// grass and the instanced tree programs must see their own atlas type.
    pub(crate) fn meadow_fill(&self) -> Option<[f32; 3]> {
        match &self.inputs {
            Inputs::Special(_, Some(super::LeafFill::Meadow(nits))) => Some(*nits),
            _ => None,
        }
    }
    pub(crate) fn crown_fill(&self) -> Option<[f32; 3]> {
        match &self.inputs {
            Inputs::Special(_, Some(super::LeafFill::Crown(nits))) => Some(*nits),
            _ => None,
        }
    }
    pub fn uniform(&self) -> MaterialUniform {
        self.factors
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
            Inputs::Special(maps, _) => {
                bindings[1] = image(0, maps.base_color);
                if projection == MaterialProjection::Coverage {
                    bindings[2] = sampler(4, SamplerDescriptor::LinearRepeat);
                    return Ok(3);
                }
                bindings[2..9].copy_from_slice(&[
                    image(1, maps.normal),
                    image(2, maps.orm),
                    image(3, maps.emissive),
                    sampler(4, SamplerDescriptor::LinearRepeat),
                    sampler(5, SamplerDescriptor::LinearRepeat),
                    sampler(6, SamplerDescriptor::LinearRepeat),
                    sampler(7, SamplerDescriptor::LinearRepeat),
                ]);
                Ok(9)
            }
        }
    }
}
