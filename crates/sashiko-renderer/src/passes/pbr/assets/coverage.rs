//! Auxiliary raster passes share the projected opacity prefix of the frame's
//! resolved arguments. No second texture import or material upload is needed.
use super::*;
use crate::material::RasterMaterialKey;
use crate::material::{AlphaMode, ArgumentLayout, GraphMaterial, MaterialProjection};
use sashiko_renderer_core::{
    capacity::WorkingSet,
    graph::{Binding, BindingResource, Graph, RasterBindings, SampleCount},
    program::{
        D3D12InlineConstantBinding, MAX_RASTER_BINDINGS, RasterPipelineRequest, RasterStageAssets,
    },
};

#[derive(Clone, Debug, Default)]
pub(crate) struct CoveragePrograms(HashMap<RasterMaterialKey, ManagedRasterProgram>);

impl CoveragePrograms {
    /// Called only with the static shadow and object motion descriptors. Each
    /// vertex shader uses a single b7 inline range and the PBR position stream.
    pub(crate) fn prepare(
        assets: &PbrShaderAssets,
        template: &'static RasterProgramDescriptor<'static>,
        (vertex, fragment): (&'static str, &'static str),
    ) -> Result<Self, GraphError> {
        let stages = RasterStageAssets {
            vertex,
            fragment,
            inline_constants: Some(D3D12InlineConstantBinding {
                register: 7,
                space: 0,
            }),
            nonfiltering: &[],
        };
        let mut variants = HashMap::new();
        for t in assets.material_templates() {
            if t.coverage().mode != AlphaMode::Blend {
                let program =
                    assets.specialize(t, template, &stages, MaterialProjection::Coverage)?;
                variants.insert(RasterMaterialKey::from(t), program);
            }
        }
        Ok(Self(variants))
    }

    pub(crate) fn reserve(&self, prep: &mut Preparation) -> Result<(), GraphError> {
        for program in self.0.values() {
            prep.add_requirements(
                Default::default(),
                WorkingSet {
                    raster: &[RasterPipelineRequest {
                        program: program.clone(),
                        sample_count: SampleCount::X1,
                    }],
                    ..Default::default()
                },
            )?;
        }
        Ok(())
    }

    pub(crate) fn widest(&self) -> Option<&ManagedRasterProgram> {
        self.0.values().max_by_key(|p| p.bindings().len())
    }

    fn get(&self, key: RasterMaterialKey) -> Result<&ManagedRasterProgram, GraphError> {
        self.0
            .get(&key)
            .ok_or_else(|| GraphError::invalid_input("unprepared coverage projection"))
    }

    pub(crate) fn select<'a>(
        &'a self,
        fallback: &'a ManagedRasterProgram,
        material: GraphMaterial,
    ) -> Result<&'a ManagedRasterProgram, GraphError> {
        match material.compiled() {
            Some(c) => self.get(c.key),
            None => Ok(fallback),
        }
    }

    /// The static virtual shadow pass reads at most the base map and sampler.
    /// The graph opacity input is also a single scalar or one texture channel.
    pub(crate) fn bind(
        graph: &mut Graph,
        program: &ManagedRasterProgram,
        material: GraphMaterial,
        geometry: &[Binding],
    ) -> Result<RasterBindings, GraphError> {
        let mut factors = material.factors().binding(graph)?;
        let mut bindings = [factors; MAX_RASTER_BINDINGS];
        let mut count = 1 + geometry.len();
        bindings[1..count].copy_from_slice(geometry);
        let (map, sampler_slot) = if let Some(c) = material.compiled() {
            if let BindingResource::Buffer { ref mut size, .. } = factors.resource {
                *size = program.binding_bytes()[1];
            }
            bindings[0] = factors;
            let pair = graph
                .sampled_image_pairs(c.maps)?
                .take(c.map_count(true))
                .next();
            (pair, ArgumentLayout::sampler_slot(0))
        } else {
            let (images, samplers) = material.standard_maps()?;
            (Some((images.base_color, samplers.base_color)), 4)
        };
        if let Some((image, state)) = map {
            bindings[count] = Binding {
                group: 1,
                binding: 0,
                resource: BindingResource::ImageView(image),
            };
            bindings[count + 1] = Binding {
                group: 1,
                binding: sampler_slot,
                resource: BindingResource::Sampler(state),
            };
            count += 2;
        }
        graph.raster_bindings(program, &bindings[..count])
    }
}
