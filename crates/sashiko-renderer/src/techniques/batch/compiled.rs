//! Projection selection and capacity for precompiled surface expressions.
use super::*;
use crate::material::{MaterialPass, RasterMaterialKey};
use crate::techniques::scene::LightmapVariant;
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
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Pass {
    Shadow,
    Depth,
    Color {
        local: bool,
    },
    Lightmap {
        local: bool,
        variant: LightmapVariant,
    },
}

impl Pass {
    fn material_pass(self, model: bool) -> MaterialPass {
        match self {
            Self::Shadow if model => MaterialPass::Caster,
            Self::Shadow | Self::Depth => MaterialPass::Coverage,
            Self::Lightmap { variant, .. } if variant.stage == ShadowStage::Receiver => {
                MaterialPass::Receiver
            }
            _ => MaterialPass::Surface,
        }
    }
}

#[derive(Clone)]
pub(super) struct Selected {
    model: bool,
    pass: Pass,
    program: ManagedRasterProgram,
}

type Programs = HashMap<(RasterMaterialKey, bool, Pass), ManagedRasterProgram>;

#[derive(Clone, Default)]
pub(in crate::techniques) struct CompiledPrograms(Option<Arc<Programs>>);

impl CompiledPrograms {
    pub(in crate::techniques) fn prepare(
        config: &PbrConfig,
        limits: SceneLimits,
        tier: Option<InstanceTier>,
        preparation: &mut Preparation,
    ) -> Result<Self, GraphError> {
        let assets = &config.shader_assets;
        if assets.material_templates().is_empty() {
            return Ok(Self::default());
        }
        for sampler in assets.material_samplers() {
            preparation.reserve_sampler(*sampler);
        }
        let mut programs = Programs::new();
        let mut requests = Vec::new();
        let mut max_maps = 0;
        let mut max_slots = 0;
        for t in assets.material_templates() {
            let layout = ArgumentLayout::for_template(t, MaterialProjection::Surface)?;
            max_maps = max_maps.max(layout.maps);
            let transparent = t.coverage().mode == AlphaMode::Blend;
            for model in std::iter::once(None).chain(tier.map(Some)) {
                let mut add = |pass: Pass, base, sample_count| {
                    let program =
                        assets.material_program(t, base, pass.material_pass(model.is_some()))?;
                    max_slots = max_slots.max(program.bindings().len());
                    // All templates in this pass share the same material/page
                    // caches. Charge each compatible layout once per pass.
                    let shared = programs.iter().any(|((_, transformed, stage), previous)| {
                        *transformed == model.is_some()
                            && *stage == pass
                            && previous.bindings() == program.bindings()
                    });
                    requests.push(RasterPipelineRequest {
                        binding_sets: Some(match pass {
                            _ if shared => 0,
                            Pass::Lightmap { .. } => limits.max_lightmapped_draws,
                            _ => crate::techniques::scene::material_sets(
                                config,
                                limits,
                                model,
                                pass == Pass::Shadow,
                                pass == Pass::Depth,
                            ),
                        }),
                        program: program.clone(),
                        sample_count,
                    });
                    programs.insert((RasterMaterialKey::from(t), model.is_some(), pass), program);
                    Ok::<_, GraphError>(())
                };
                if !transparent && (config.shadows.is_some() || limits.max_shadowed_rect_lights > 0)
                {
                    let base = model.map_or_else(pbr::shadow_program, |tier| {
                        pbr::transformed_programs(tier, TransformTechnique::Sun).shadow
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
                        let method = if local {
                            TransformTechnique::Tiled
                        } else {
                            TransformTechnique::Sun
                        };
                        let family = pbr::transformed_programs(tier, method);
                        if transparent {
                            family.blend
                        } else {
                            family.opaque
                        }
                    } else if local {
                        pbr::forward_plus::raster_program(transparent)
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
                    if transparent {
                        continue;
                    }
                    for variant in
                        LightmapVariant::variants(model.is_some(), limits, config.samples)
                    {
                        if local && variant.stage == ShadowStage::Receiver {
                            continue;
                        }
                        if let Some(surface) = variant.program(&base, config.depth_prepass) {
                            add(Pass::Lightmap { local, variant }, surface, config.samples)?;
                        }
                    }
                }
            }
        }
        let mats = limits.max_materials;
        // Dynamic blocks share a physical class even on exact-size caches.
        // Immutable revisions are accounted for once by the asset preparation.
        let max_bytes = assets.material_argument_capacity();
        preparation.reserve_buffer(
            BufferDesc {
                size: max_bytes as u64,
            },
            mats,
        )?;
        let product = |a: usize, b| {
            a.checked_mul(b)
                .ok_or_else(|| GraphError::invalid_input("material capacity overflow"))
        };
        let images = product(mats, max_maps)?;
        // The standard recipe already reserves camera/depth/shadow reads.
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

    pub(super) fn cache(&self, materials: usize) -> Result<Vec<Option<Selected>>, GraphError> {
        let mut cache = Vec::new();
        if self.0.is_some() {
            cache.try_reserve_exact(materials).map_err(|_| {
                GraphError::capacity_error(GraphCapacityKind::Bindings, materials, None)
            })?;
            cache.resize(materials, None);
        }
        Ok(cache)
    }

    pub(super) fn select(
        &self,
        cache: &mut [Option<Selected>],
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
                local_lights,
                stage,
                ..
            } => {
                let local = stage != ShadowStage::Receiver && local_lights;
                match surface {
                    Some(s) => Pass::Lightmap {
                        local,
                        variant: LightmapVariant::new(s.packed, stage, s.auxiliary.is_some()),
                    },
                    None => Pass::Color { local },
                }
            }
        };
        let Some(programs) = &self.0 else {
            return Err(GraphError::invalid_input(
                "no compiled material programs were prepared",
            ));
        };
        // The batch resets this cache together with its per-material bindings.
        // Switching geometry layouts within a batch is legal and replaces one slot.
        let slot = &mut cache[draw.material()];
        if let Some(hit) = slot
            && hit.model == model
            && hit.pass == pass
        {
            return Ok(Some(hit.program.clone()));
        }
        let program = programs.get(&(c.key, model, pass)).ok_or_else(|| {
            GraphError::invalid_input(format!(
                "unprepared material projection for {}",
                c.key.shader
            ))
        })?;
        *slot = Some(Selected {
            model,
            pass,
            program: program.clone(),
        });
        Ok(Some(program.clone()))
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
