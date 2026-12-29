//! Projection selection and capacity for precompiled surface expressions.
use super::*;
use crate::core::{
    capacity::{GraphRequirements, Preparation, WorkingSet},
    graph::{BufferDesc, SampleCount},
    program::RasterPipelineRequest,
};
use crate::material::{MaterialPass, RasterMaterialKey};
use crate::techniques::scene::LightmapVariant;
use crate::{
    material::{AlphaMode, ArgumentLayout, MaterialProjection},
    passes::pbr::{self, TransformTechnique},
    pbr::{SceneLimits, instances::InstanceTier},
    techniques::PbrConfig,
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

/// Per-stage excess over the non-specialised material already budgeted
/// by the scene. Each set binds exactly one of the two layouts.
#[derive(Default)]
struct ProjectionSlots {
    camera: usize,
    depth: usize,
    shadow: usize,
    chart: usize,
}
impl ProjectionSlots {
    fn note(&mut self, pass: Pass, ordinary: usize, projected: usize) {
        let delta = match pass {
            Pass::Color { .. } => &mut self.camera,
            Pass::Lightmap { .. } => &mut self.chart,
            Pass::Depth => &mut self.depth,
            Pass::Shadow => &mut self.shadow,
        };
        *delta = (*delta).max(projected.saturating_sub(ordinary));
    }

    fn additional(
        &self,
        config: &PbrConfig,
        limits: SceneLimits,
        tier: Option<InstanceTier>,
    ) -> Result<usize, GraphError> {
        let many = || GraphError::invalid_input("material projection capacity overflow");
        let sets = crate::techniques::scene::camera_sets(config, limits, tier);
        let mut slots = self.camera.checked_mul(sets).ok_or_else(many)?;
        // Chart variants have independent lookup images and may render
        // again for indirect shadow receivers. Keep both complete layouts.
        for (width, count, repeats) in [
            (self.chart, limits.max_lightmapped_draws, 2),
            (
                self.depth,
                limits.max_draws,
                1 + usize::from(config.shader_assets.two_pass_occlusion),
            ),
            (
                self.shadow,
                limits.max_shadow_casters,
                usize::from(config.shadows.cascades().is_some()) * crate::pbr::CASCADE_COUNT,
            ),
            (
                self.shadow,
                limits.max_shadow_casters,
                limits
                    .max_shadowed_rect_lights
                    .saturating_mul(crate::pbr::rect_shadows::FACES),
            ),
        ] {
            let n = width
                .checked_mul(count)
                .and_then(|v| v.checked_mul(repeats))
                .ok_or_else(many)?;
            slots = slots.checked_add(n).ok_or_else(many)?;
        }
        Ok(slots)
    }
}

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
        let mut extra = ProjectionSlots::default();
        for t in assets.material_templates() {
            let layout = ArgumentLayout::for_template(t, MaterialProjection::Surface)?;
            max_maps = max_maps.max(layout.maps);
            let transparent = t.coverage().mode == AlphaMode::Blend;
            for model in std::iter::once(None).chain(tier.map(Some)) {
                let mut add = |pass: Pass, base: ManagedRasterProgram, sample_count| {
                    // Projection *replaces* the ordinary program. Compare
                    // resolved layouts, including enablement of GI, fog etc.
                    let ordinary = if matches!(pass, Pass::Lightmap { .. }) {
                        0
                    } else {
                        assets.resolve(base.clone())?.bindings().len()
                    };
                    let program =
                        assets.material_program(t, base, pass.material_pass(model.is_some()))?;
                    extra.note(pass, ordinary, program.bindings().len());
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
                if !transparent
                    && (config.shadows.cascades().is_some() || limits.max_shadowed_rect_lights > 0)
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
        let extra = extra.additional(config, limits, tier)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::techniques::CameraStorage;

    #[test]
    fn specialised_materials_replace_standard_sets_and_charge_wider_layouts() {
        let mut config = PbrConfig {
            shader_assets: Default::default(),
            extent: [1920, 1080],
            clear_color: [0., 0., 0., 1.],
            shadows: Default::default(),
            output: None,
            samples: SampleCount::X1,
            depth_prepass: true,
            camera_storage: CameraStorage::Transient,
        };
        let mut limits = SceneLimits {
            frames_in_flight: std::num::NonZeroUsize::MIN,
            max_draws: 3000,
            max_visibility_groups: None,
            max_materials: 12,
            max_transforms: 1025,
            max_character_draws: 0,
            max_lightmapped_draws: 0,
            max_indirect_shadow_capsules: 0,
            max_shadowed_rect_lights: 1,
            max_shadow_casters: 200,
            max_local_lights: 1,
        };
        let tier = InstanceTier::for_limit(limits.max_transforms).unwrap();
        let mut slots = ProjectionSlots::default();
        slots.note(Pass::Color { local: false }, 28, 28);
        slots.note(Pass::Color { local: true }, 31, 27);
        assert_eq!(slots.additional(&config, limits, tier).unwrap(), 0);
        slots.note(Pass::Color { local: true }, 31, 33);
        slots.note(Pass::Color { local: false }, 28, 29);
        slots.note(Pass::Shadow, 3, 5);
        slots.note(Pass::Depth, 4, 5);
        let colour = 2 * 12 * (1 + 2) * 2;
        let sunless = 2 * 200 * crate::pbr::rect_shadows::FACES;
        assert_eq!(
            slots.additional(&config, limits, tier).unwrap(),
            colour + sunless + 3000
        );
        config.shader_assets.two_pass_occlusion = true;
        assert_eq!(
            slots.additional(&config, limits, tier).unwrap(),
            2 * 12 * (1 + 3) * 2 + sunless + 6000
        );
        limits.max_draws = usize::MAX;
        assert!(slots.additional(&config, limits, tier).is_err());
    }
}
