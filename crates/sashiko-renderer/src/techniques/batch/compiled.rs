//! Projection selection and capacity for precompiled surface expressions.
use super::*;
use crate::material::RasterMaterialKey;
use crate::{
    material::{AlphaMode, ArgumentLayout, MaterialProjection},
    passes::pbr::{self, TransformTechnique},
    pbr::{SceneLimits, instances::InstanceTier},
    techniques::PbrConfig,
};
use sashiko_renderer_core::{
    capacity::{GraphRequirements, Preparation, WorkingSet},
    graph::{BufferDesc, SampleCount},
    program::RasterPipelineRequest,
};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Pass {
    Shadow,
    Depth,
    Color {
        local: bool,
    },
    Lightmap {
        local: bool,
        packed: bool,
        compact: bool,
        stage: u8,
    },
}
type Programs = HashMap<(RasterMaterialKey, bool, Pass), ManagedRasterProgram>;

#[derive(Clone, Default)]
pub(in crate::techniques) struct CompiledPrograms(Option<Arc<Programs>>);

impl CompiledPrograms {
    pub(in crate::techniques) fn prepare(
        config: &PbrConfig,
        limits: SceneLimits,
        tier: Option<InstanceTier>,
        technique: Option<TransformTechnique>,
        preparation: &mut Preparation,
    ) -> Result<Self, GraphError> {
        let assets = &config.shader_assets;
        if assets.material_templates().is_empty() {
            return Ok(Self::default());
        }
        let Some(technique) = technique else {
            return Err(GraphError::invalid_input(
                "graph material requires standard geometry programs",
            ));
        };
        let tiled = matches!(technique, TransformTechnique::ForwardPlus);
        for sampler in assets.material_samplers() {
            preparation.reserve_sampler(*sampler);
        }
        let mut programs = Programs::new();
        let mut requests = Vec::new();
        let mut bytes = BTreeSet::new();
        let mut max_maps = 0;
        let mut max_slots = 0;
        for t in assets.material_templates() {
            let layout = ArgumentLayout::for_template(t, MaterialProjection::Surface)?;
            bytes.insert(layout.bytes);
            max_maps = max_maps.max(layout.maps);
            let transparent = t.coverage().mode == AlphaMode::Blend;
            for model in std::iter::once(None).chain(tier.map(Some)) {
                let mut add = |pass, base, sample_count| {
                    let program = assets.material_program(t, base)?;
                    max_slots = max_slots.max(program.bindings().len());
                    if !requests.iter().any(|r: &RasterPipelineRequest| {
                        r.sample_count == sample_count && r.program.same(&program)
                    }) {
                        requests.push(RasterPipelineRequest {
                            program: program.clone(),
                            sample_count,
                        });
                    }
                    programs.insert((RasterMaterialKey::from(t), model.is_some(), pass), program);
                    Ok::<_, GraphError>(())
                };
                if !transparent && (config.shadows.is_some() || limits.max_shadowed_rect_lights > 0)
                {
                    let base = model.map_or_else(pbr::shadow_program, |tier| {
                        pbr::transformed_programs(tier, TransformTechnique::Forward).shadow
                    });
                    add(Pass::Shadow, base, SampleCount::X1)?;
                }
                if !transparent && config.depth_prepass {
                    let base =
                        model.map_or_else(pbr::world_depth_program, pbr::model_depth_program);
                    add(Pass::Depth, base, config.samples)?;
                }
                for local in [false, true]
                    .into_iter()
                    .take(1 + usize::from(limits.max_local_lights > 0))
                {
                    let base = if let Some(tier) = model {
                        let method = if !local {
                            TransformTechnique::Forward
                        } else if tiled {
                            TransformTechnique::ForwardPlus
                        } else {
                            TransformTechnique::AllLights
                        };
                        let family = pbr::transformed_programs(tier, method);
                        if transparent {
                            family.blend
                        } else {
                            family.opaque
                        }
                    } else if local {
                        pbr::forward_plus::raster_program(tiled, transparent)
                    } else if transparent {
                        pbr::blend_program()
                    } else {
                        pbr::opaque_program()
                    };
                    let color = if !transparent && config.depth_prepass {
                        pbr::after_depth(&base)
                    } else {
                        base.clone()
                    };
                    add(Pass::Color { local }, color, config.samples)?;
                    if limits.max_lightmapped_draws == 0 || transparent {
                        continue;
                    }
                    for packed in [false, true]
                        .into_iter()
                        .take(1 + usize::from(model.is_none()))
                    {
                        for stage in [
                            ShadowStage::Off,
                            ShadowStage::Full,
                            ShadowStage::Receiver,
                            ShadowStage::Resolve,
                        ] {
                            if local && stage == ShadowStage::Receiver {
                                // Half-resolution receivers never evaluate lighting.
                                continue;
                            }
                            if stage != ShadowStage::Off && limits.max_indirect_shadow_capsules == 0
                            {
                                continue;
                            }
                            if matches!(stage, ShadowStage::Receiver | ShadowStage::Resolve)
                                && config.samples != SampleCount::X1
                            {
                                continue;
                            }
                            for compact in [false, true] {
                                if compact && stage == ShadowStage::Receiver {
                                    continue;
                                }
                                let Some(surface) = pbr::lightmapped_program(
                                    &base,
                                    packed,
                                    stage,
                                    compact,
                                    config.depth_prepass,
                                ) else {
                                    continue;
                                };
                                add(
                                    Pass::Lightmap {
                                        local,
                                        packed,
                                        compact,
                                        stage: stage as u8,
                                    },
                                    surface,
                                    config.samples,
                                )?;
                            }
                        }
                    }
                }
            }
        }
        let mats = limits.max_materials;
        let max_bytes = bytes.last().copied().unwrap_or_default();
        for size in bytes {
            preparation.reserve_buffer(BufferDesc { size: size as u64 }, mats)?;
        }
        let product = |a: usize, b| {
            a.checked_mul(b)
                .ok_or_else(|| GraphError::invalid_input("material capacity overflow"))
        };
        let images = product(mats, max_maps)?;
        // The standard recipe already reserves camera/depth/shadow reads.
        // Deferred can redirect an opaque draw to a fully lit surface here.
        let extra = product(
            max_slots,
            limits
                .max_draws
                .checked_add(limits.max_lightmapped_draws)
                .ok_or_else(|| GraphError::invalid_input("material draw capacity overflow"))?,
        )?;
        let bindings = extra
            .checked_add(product(images, 2)?)
            .ok_or_else(|| GraphError::invalid_input("material binding capacity overflow"))?;
        preparation.add_requirements(
            GraphRequirements {
                upload_bytes: product(mats, max_bytes)?,
                accesses: extra,
                bindings,
                ..GraphRequirements::imports("material texture", images, 1)?
            },
            WorkingSet {
                raster: &requests,
                ..Default::default()
            },
        )?;
        Ok(Self(Some(Arc::new(programs))))
    }

    pub(super) fn select(
        &self,
        stage: Bindings<'_>,
        material: GraphMaterial,
        draw: Draw,
    ) -> Result<Option<ManagedRasterProgram>, GraphError> {
        let Some(c) = material.compiled() else {
            return Ok(None);
        };
        let (model, surface) = match draw {
            Draw::Lightmapped { surface, .. } | Draw::LightmappedIndirect { surface, .. } => {
                (surface.transform.is_some(), Some(surface))
            }
            Draw::Instanced { .. } | Draw::TransformedIndirect { .. } => (true, None),
            _ => (false, None),
        };
        let pass = match stage {
            Bindings::CameraDepth { .. } => Pass::Depth,
            Bindings::Shadow { .. } => Pass::Shadow,
            Bindings::Scene {
                lighting, stage, ..
            } => {
                let local = stage != ShadowStage::Receiver && lighting.len() > 11;
                match surface {
                    Some(s) => Pass::Lightmap {
                        local,
                        packed: s.packed,
                        compact: s.auxiliary.is_some() && stage != ShadowStage::Receiver,
                        stage: stage as u8,
                    },
                    None => Pass::Color { local },
                }
            }
        };
        self.0
            .as_ref()
            .and_then(|programs| programs.get(&(c.key, model, pass)))
            .cloned()
            .map(Some)
            .ok_or_else(|| {
                GraphError::invalid_input(format!(
                    "unprepared material projection for {}",
                    c.key.shader
                ))
            })
    }
}

impl Command {
    pub(super) fn specialize(
        self,
        variant: Option<ManagedRasterProgram>,
        stage: Bindings<'_>,
    ) -> Result<Self, GraphError> {
        let Some(program) = variant else {
            return Ok(self);
        };
        Ok(match self {
            Self::Indexed(draw) | Self::Instanced(draw) => Self::Surface { draw, program },
            Self::Indirect {
                args,
                bindings,
                first_transform,
            } => Self::SurfaceIndirect {
                args,
                bindings,
                program,
                params: stage.parameters(first_transform)?,
            },
            other => other,
        })
    }
}
