//! Auxiliary raster passes share the projected opacity prefix of the frame's
//! resolved arguments. No second texture import or material upload is needed.
use super::*;
use crate::material::RasterMaterialKey;
use crate::material::{AlphaMode, GraphMaterial, MaterialPass, MaterialProjection};
use sashiko_renderer_core::{
    capacity::WorkingSet,
    graph::{Binding, Graph, RasterBindings, SampleCount},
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
        pass: MaterialPass,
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
                let program = assets.specialize(t, template, &stages, pass)?;
                variants.insert(RasterMaterialKey::from(t), program);
            }
        }
        Ok(Self(variants))
    }

    pub(crate) fn reserve(&self, prep: &mut Preparation, sets: usize) -> Result<(), GraphError> {
        // A draw selects exactly one projection. Templates with identical
        // layouts draw from the same per-pass quota.
        let mut requests = Vec::<RasterPipelineRequest>::new();
        for program in self.0.values() {
            let shared = requests
                .iter()
                .any(|r| r.program.bindings() == program.bindings());
            requests.push(RasterPipelineRequest {
                binding_sets: Some(if shared { 0 } else { sets }),
                program: program.clone(),
                sample_count: SampleCount::X1,
            });
        }
        prep.add_working_set(WorkingSet {
            raster: &requests,
            ..Default::default()
        })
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
    pub(crate) fn bind<const N: usize>(
        graph: &mut Graph,
        program: &ManagedRasterProgram,
        material: GraphMaterial,
        geometry: &[Binding; N],
    ) -> Result<RasterBindings, GraphError> {
        const { assert!(N >= 1 && N + 3 <= MAX_RASTER_BINDINGS) };
        let mut bindings = [geometry[0]; MAX_RASTER_BINDINGS];
        bindings[..geometry.len()].copy_from_slice(geometry);
        let count = geometry.len()
            + material.write_bindings(
                graph,
                MaterialProjection::Coverage,
                program.binding_bytes()[1],
                &mut bindings[geometry.len()..],
            )?;
        graph.raster_bindings(program, &bindings[..count])
    }
}
