//! Resolve program variants and reserve all draw, upload and resource capacity.
use super::*;
use crate::passes::pbr::{TransformTechnique, transformed_programs};
use crate::pbr::instances::InstanceTier;
use sashiko_renderer_core::{
    capacity::{GraphRequirements, WorkingSet},
    program::RasterPipelineRequest,
};

impl ScenePrograms {
    fn new(
        world: ForwardPrograms,
        model: Option<(InstanceTier, TransformTechnique)>,
        characters: bool,
    ) -> Self {
        Self {
            character: model
                .filter(|_| characters)
                .map(|(tier, technique)| crate::passes::pbr::character_program(tier, technique)),
            world,
            model: model.map(|(tier, technique)| transformed_programs(tier, technique)),
            surfaces: Default::default(),
        }
    }

    fn raster_requests(
        &mut self,
        config: &PbrConfig,
        include_shadows: bool,
        limits: SceneLimits,
        standard: bool,
    ) -> Result<Vec<RasterPipelineRequest>, GraphError> {
        let samples = config.samples;
        let imports = &config.shader_assets;
        let mut raster = Vec::new();
        if let Some(character) = self.character.as_mut() {
            if config.depth_prepass {
                *character = crate::passes::pbr::after_depth(character);
            }
            *character = imports.resolve(character.clone())?;
            raster.push(pipeline(character.clone(), SampleCount::X1));
        }
        for (model, programs) in std::iter::once(&mut self.world)
            .chain(self.model.iter_mut())
            .enumerate()
        {
            let base = programs.opaque.clone();
            if config.depth_prepass {
                programs.opaque = crate::passes::pbr::after_depth(&base);
            }
            for (program, count) in [
                (&mut programs.opaque, samples),
                (&mut programs.blend, samples),
            ]
            .into_iter()
            .chain(include_shadows.then_some((&mut programs.shadow, SampleCount::X1)))
            {
                if standard {
                    *program = imports.resolve(program.clone())?;
                }
                raster.push(pipeline(program.clone(), count));
            }
            if limits.max_lightmapped_draws == 0 {
                continue;
            }
            for packed in [false, true]
                .into_iter()
                .take(if model == 0 { 2 } else { 1 })
            {
                for stage in [
                    ShadowStage::Off,
                    ShadowStage::Full,
                    ShadowStage::Receiver,
                    ShadowStage::Resolve,
                ] {
                    if stage != ShadowStage::Off && limits.max_indirect_shadow_capsules == 0 {
                        continue;
                    }
                    if matches!(stage, ShadowStage::Receiver | ShadowStage::Resolve)
                        && samples != SampleCount::X1
                    {
                        continue;
                    }
                    for compact in [false, true] {
                        if compact && stage == ShadowStage::Receiver {
                            continue;
                        }
                        if let Some(template) = crate::passes::pbr::lightmapped_program(
                            &base,
                            packed,
                            stage,
                            compact,
                            config.depth_prepass,
                        ) {
                            let program = imports.resolve(template)?;
                            raster.push(pipeline(program.clone(), samples));
                            self.surfaces[model][usize::from(packed)][stage as usize]
                                [usize::from(compact)] = Some(program);
                        }
                    }
                }
            }
        }
        Ok(raster)
    }
}

impl PreparedLights {
    fn new(
        prep: &mut Preparation,
        config: &PbrConfig,
        limits: SceneLimits,
        technique: TransformTechnique,
        tier: Option<InstanceTier>,
        opaque: &ManagedRasterProgram,
        culling: Option<TileCulling>,
    ) -> Result<Self, GraphError> {
        use crate::passes::pbr::{
            forward_plus::{CULL_PASS, raster_program},
            shadow_program,
        };
        let layout =
            crate::passes::pbr::forward_plus::LocalLightLayout::new(limits.max_local_lights)?;
        let tiled = matches!(technique, TransformTechnique::ForwardPlus);
        let deferred = matches!(technique, TransformTechnique::Deferred);
        let lit = if deferred {
            TransformTechnique::DeferredLights
        } else if tiled {
            TransformTechnique::ForwardPlus
        } else {
            TransformTechnique::AllLights
        };
        let world = ForwardPrograms {
            opaque: if deferred {
                opaque.clone()
            } else {
                raster_program(tiled, false)
            },
            blend: raster_program(tiled, true),
            shadow: shadow_program(),
        };
        let mut programs = ScenePrograms::new(
            world,
            tier.map(|tier| (tier, lit)),
            limits.max_character_draws > 0,
        );
        let mask = if tiled {
            Some((
                layout.tile_mask_desc(config.extent[0], config.extent[1])?,
                culling.ok_or_else(|| {
                    GraphError::invalid_input("missing Forward+ tile culling shader")
                })?,
            ))
        } else {
            None
        };
        let raster = programs.raster_requests(config, false, limits, true)?;
        let compute = mask.as_ref().map(|(_, program)| program.program().clone());
        prep.reserve_image(layout.image_desc(), 1)?;
        if let Some((desc, _)) = &mask {
            prep.reserve_image(*desc, 1)?;
        }
        prep.add_requirements(
            GraphRequirements {
                resources: 1 + usize::from(tiled),
                passes: 1 + usize::from(tiled),
                compute_dispatches: usize::from(tiled),
                accesses: 1 + 3 * usize::from(tiled),
                bindings: 3 * usize::from(tiled),
                name_bytes: "local lightslocal light update".len()
                    + usize::from(tiled) * ("tile light masks".len() + CULL_PASS.len()),
                upload_bytes: layout.byte_len(),
                ..Default::default()
            },
            WorkingSet {
                raster: &raster,
                compute: compute.as_slice(),
                ..Default::default()
            },
        )?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(layout.byte_len())
            .map_err(|_| GraphError::invalid_input("local-light table allocation failed"))?;
        bytes.resize(layout.byte_len(), 0);
        Ok(Self {
            layout,
            bytes,
            mask,
            programs,
        })
    }
}

fn prepare_depth(
    preparation: &mut Preparation,
    config: &PbrConfig,
    limits: SceneLimits,
    tier: Option<InstanceTier>,
    technique: Option<TransformTechnique>,
) -> Result<Option<DepthPrograms>, GraphError> {
    if !config.depth_prepass {
        return Ok(None);
    }
    if !matches!(
        technique,
        Some(TransformTechnique::Forward | TransformTechnique::ForwardPlus)
    ) {
        return Err(GraphError::invalid_input(
            "camera depth prepass requires standard Forward or Forward+",
        ));
    }
    let assets = &config.shader_assets;
    let world = assets.resolve(crate::passes::pbr::world_depth_program())?;
    let model = tier
        .map(|t| assets.resolve(crate::passes::pbr::model_depth_program(t)))
        .transpose()?;
    // The camera, transform upload and D32 attachment are shared with color.
    // Count bindings for each world material and each model material/page pair.
    let slots = model.as_ref().unwrap_or(&world).bindings().len();
    let draws = limits.max_draws;
    let pages = camera_pages(config, limits, tier);
    let pairs = limits.max_materials.saturating_mul(1 + pages).min(draws);
    let raster = std::iter::once(&world)
        .chain(&model)
        .map(|p| pipeline(p.clone(), config.samples))
        .collect::<Vec<_>>();
    let requirements = GraphRequirements {
        passes: 1,
        attachments: 1,
        draws,
        accesses: checked(draws.checked_mul(slots + 3).and_then(|n| n.checked_add(1)))?,
        bindings: checked(pairs.checked_mul(slots))?,
        raster_constant_words: if model.is_some() { draws } else { 0 },
        name_bytes: "scene_depth".len(),
        ..Default::default()
    };
    if config.shader_assets.two_pass_occlusion {
        preparation.add_graph_requirements(GraphRequirements {
            name_bytes: "scene_depth_recovered".len(),
            ..requirements
        })?;
    }
    preparation.add_requirements(
        requirements,
        WorkingSet {
            raster: &raster,
            ..Default::default()
        },
    )?;
    Ok(Some(DepthPrograms { world, model }))
}

fn camera_pages(config: &PbrConfig, limits: SceneLimits, tier: Option<InstanceTier>) -> usize {
    // Multiple surfaces can share an input transform. Compacted camera tables
    // address one record per object, independent of the original sharing.
    let records = if config.shader_assets.two_pass_occlusion {
        limits.max_draws.max(limits.max_transforms)
    } else {
        limits.max_transforms
    };
    tier.map_or(0, |t| records.div_ceil(t.records()))
}

impl PreparedScene {
    pub(in crate::techniques) fn new(
        mut config: PbrConfig,
        limits: SceneLimits,
        programs: ForwardPrograms,
        opaque_uses_lighting: bool,
        mode: DrawMode,
        model_technique: Option<TransformTechnique>,
        culling: Option<TileCulling>,
    ) -> Result<Self, GraphError> {
        let tier = InstanceTier::for_limit(limits.max_transforms)?;
        if tier.is_some() && model_technique.is_none() {
            return Err(GraphError::invalid_input(
                "custom PBR Programs support only world-space indexed draws",
            ));
        }
        let fallback_technique = model_technique.map(|technique| match technique {
            TransformTechnique::ForwardPlus => TransformTechnique::Forward,
            other => other,
        });
        if limits.max_character_draws > 0 {
            if config.samples != SampleCount::X1
                || tier.is_none()
                || limits.max_character_draws > limits.max_draws
            {
                return Err(GraphError::invalid_input(
                    "character surfaces require 1x sampling and model transforms within the draw budget",
                ));
            }
            config.shader_assets.check_character_support()?;
        }
        let mut programs = ScenePrograms::new(
            programs,
            tier.zip(fallback_technique),
            limits.max_character_draws > 0,
        );
        let [width, height] = config.extent;
        if !config.clear_color.into_iter().all(f32::is_finite) {
            return Err(GraphError::invalid_input("PBR clear color must be finite"));
        }
        let mut preparation = Preparation::new(limits.frames_in_flight);
        let compiled = crate::techniques::batch::CompiledPrograms::prepare(
            &config,
            limits,
            tier,
            model_technique,
            &mut preparation,
        )?;
        let prepass = prepare_depth(&mut preparation, &config, limits, tier, model_technique)?;
        let depth_draws = if prepass.is_some() {
            limits.max_draws
        } else {
            0
        };
        let local_lights = if limits.max_local_lights > 0 {
            let technique = model_technique.ok_or_else(|| {
                GraphError::invalid_input("custom Forward shader ABI does not bind local lights")
            })?;
            Some(PreparedLights::new(
                &mut preparation,
                &config,
                limits,
                technique,
                tier,
                &programs.world.opaque,
                culling,
            )?)
        } else {
            None
        };
        let light_tail = local_lights
            .as_ref()
            .filter(|state| state.mask.is_some() && config.samples == SampleCount::X1)
            .map(|state| state.layout.image_desc());
        let shadow_workspace = (limits.max_indirect_shadow_capsules > 0)
            .then(|| {
                crate::pbr::indirect_shadow::Workspace::new(
                    limits.max_indirect_shadow_capsules,
                    light_tail,
                )
            })
            .transpose()?;
        if let Some(workspace) = &shadow_workspace {
            if light_tail.is_some() {
                preparation.add_graph_requirements(GraphRequirements {
                    passes: 1,
                    accesses: 2,
                    name_bytes: "pack Forward+ light table".len(),
                    ..Default::default()
                })?;
            }
            if config.samples == SampleCount::X1 {
                let [w, h] = config.extent.map(|n| n.div_ceil(2));
                preparation.reserve_image(ImageDesc::rgba16_float(w, h), 1)?;
                preparation.reserve_image(ImageDesc::depth32(w, h), 1)?;
                let draws = limits.max_lightmapped_draws;
                let slots = sashiko_renderer_core::program::MAX_RASTER_BINDINGS;
                preparation.add_graph_requirements(GraphRequirements {
                    resources: 2,
                    passes: 1,
                    attachments: 2,
                    draws,
                    accesses: checked(draws.checked_mul(slots + 5).and_then(|v| v.checked_add(2)))?,
                    bindings: checked(draws.checked_mul(slots + 1))?,
                    raster_constant_words: checked(draws.checked_mul(2))?,
                    name_bytes: 96,
                    ..Default::default()
                })?;
            }
            preparation.reserve_image(workspace.desc, 1)?;
            preparation.add_graph_requirements(GraphRequirements {
                resources: 1,
                passes: 1,
                accesses: 1,
                upload_bytes: workspace.bytes.len(),
                name_bytes: "indirect shadow viewindirect shadow upload".len(),
                ..Default::default()
            })?;
        }
        let transient_camera = config.camera_storage == CameraStorage::Transient;
        let upload_camera = config.camera_storage != CameraStorage::PreUploaded;
        if transient_camera {
            preparation.reserve_buffer(camera_desc(), 1)?;
        }
        let msaa = config.samples == SampleCount::X4;
        let hdr = ImageDesc::rgba16_float(width, height);
        preparation.reserve_image(hdr, 1)?;
        if msaa {
            preparation.reserve_image(hdr.with_sample_count(SampleCount::X4), 1)?;
        }
        preparation.reserve_image(
            ImageDesc::depth32(width, height).with_sample_count(config.samples),
            1,
        )?;
        if let Some(settings) = config.shadows {
            settings.validate()?;
            preparation.reserve_image(shadow_desc(settings), CASCADE_COUNT)?;
        }

        let render_shadows = config.shadows.is_some();
        let rect_count = limits.max_shadowed_rect_lights;
        if rect_count > limits.max_local_lights {
            return Err(GraphError::invalid_input(
                "shadowed rectangles exceed local light capacity",
            ));
        }
        let rect_faces = checked(rect_count.checked_mul(crate::pbr::rect_shadows::FACES))?;
        if rect_count > 0 {
            preparation.reserve_image(crate::pbr::rect_shadows::atlas_desc(rect_count)?, 1)?;
            preparation.reserve_buffer(camera_desc(), rect_faces)?;
        }
        let raster = programs.raster_requests(
            &config,
            render_shadows || rect_count > 0,
            limits,
            model_technique.is_some(),
        )?;
        let cascades: usize = if render_shadows { CASCADE_COUNT } else { 0 };
        let casters = if render_shadows || rect_count > 0 {
            limits.max_shadow_casters
        } else {
            0
        };
        let transforms = tier.is_some();
        let pages = camera_pages(&config, limits, tier);
        let instances = tier
            .map(|tier| PreparedInstances::reserve(&mut preparation, tier, limits.max_transforms))
            .transpose()?;

        let shadow_draws =
            checked(casters.checked_mul(checked(cascades.checked_add(rect_faces))?))?;
        let largest_programs = local_lights
            .as_ref()
            .map_or(&programs, |lights| &lights.programs);
        if let Some(program) = &largest_programs.character {
            // Camera draws replace ordinary PBR draws. Only the extra inline
            // words and the direct bindings are unique to this batch.
            preparation.add_graph_requirements(GraphRequirements {
                raster_constant_words: checked(limits.max_character_draws.checked_mul(7))?,
                bindings: checked(
                    limits
                        .max_character_draws
                        .checked_mul(program.bindings().len()),
                )?,
                ..Default::default()
            })?;
        }
        let scene_accesses = std::iter::once(&largest_programs.world)
            .chain(largest_programs.model.iter())
            .map(|programs| {
                programs
                    .opaque
                    .bindings()
                    .len()
                    .max(programs.blend.bindings().len())
            })
            .max()
            .expect("the world-space Programs are always prepared")
            + 2
            + usize::from(limits.max_lightmapped_draws > 0)
            + usize::from(shadow_workspace.is_some())
            + usize::from(shadow_workspace.is_some() && !msaa)
            + usize::from(mode == DrawMode::Indirect);
        let shadow_accesses = programs
            .model
            .as_ref()
            .unwrap_or(&programs.world)
            .shadow
            .bindings()
            .len()
            + 2;
        let accesses = checked(limits.max_draws.checked_mul(scene_accesses))?;
        let accesses =
            checked(accesses.checked_add(checked(shadow_draws.checked_mul(shadow_accesses))?))?;
        let material_bindings: usize = std::iter::once(&largest_programs.world)
            .chain(largest_programs.model.iter())
            .map(|programs| {
                programs.opaque.bindings().len()
                    + programs.blend.bindings().len()
                    + if render_shadows {
                        programs.shadow.bindings().len()
                    } else {
                        0
                    }
            })
            .sum();

        // Each material first uses the usual per-program cache. Additional
        // page/material pairs cannot exceed the number of recorded commands.
        let extra_pairs = limits.max_materials.saturating_mul(pages.saturating_sub(1));
        let extra_bindings = match &largest_programs.model {
            Some(model) => {
                let scene =
                    checked(extra_pairs.min(limits.max_draws).checked_mul(
                        model.opaque.bindings().len() + model.blend.bindings().len(),
                    ))?;
                let shadows = checked(
                    extra_pairs
                        .min(shadow_draws)
                        .checked_mul(model.shadow.bindings().len()),
                )?;
                checked(scene.checked_add(shadows))?
            }
            None => 0,
        };

        preparation.add_requirements(
            GraphRequirements {
                resources: cascades + 2 + usize::from(transient_camera) + usize::from(msaa),
                passes: cascades + 2 + usize::from(upload_camera),
                accesses: checked(
                    accesses
                        .checked_add(cascades + 12)
                        .and_then(|n| n.checked_add(limits.max_lightmapped_draws)),
                )?,
                draws: checked(limits.max_draws.checked_add(shadow_draws))?,
                raster_constant_words: if transforms {
                    checked(
                        shadow_draws
                            .checked_mul(2)
                            .and_then(|n| n.checked_add(limits.max_draws))
                            .and_then(|n| n.checked_add(limits.max_lightmapped_draws)),
                    )?
                } else {
                    checked(shadow_draws.checked_add(limits.max_lightmapped_draws))?
                },
                bindings: checked(
                    limits
                        .max_materials
                        .checked_mul(material_bindings)
                        .and_then(|n| n.checked_add(extra_bindings))
                        .and_then(|n| {
                            n.checked_add(limits.max_lightmapped_draws.checked_mul(scene_accesses)?)
                        }),
                )?,
                attachments: cascades + 4 + usize::from(msaa),
                name_bytes: 256,
                upload_bytes: if upload_camera { VIEW_BYTES } else { 0 },
                ..Default::default()
            },
            WorkingSet {
                raster: &raster,
                samplers: &[ENVIRONMENT_SAMPLER, SHADOW_SAMPLER],
                ..Default::default()
            },
        )?;
        if rect_count > 0 {
            let draws = checked(rect_faces.checked_mul(casters))?;
            preparation.add_requirements(
                GraphRequirements {
                    resources: rect_faces + 1,
                    passes: rect_faces * 3,
                    initial_ranges: 1,
                    accesses: rect_faces * 3,
                    attachments: rect_faces * 2,
                    bindings: checked(draws.checked_mul(shadow_accesses))?,
                    name_bytes: checked(rect_faces.checked_mul(108))?,
                    upload_bytes: checked(rect_faces.checked_mul(VIEW_BYTES))?,
                    ..Default::default()
                },
                WorkingSet::default(),
            )?;
        }
        let forward_materials =
            if !opaque_uses_lighting && !config.shader_assets.material_templates().is_empty() {
                preparation.add_graph_requirements(GraphRequirements {
                    passes: 1,
                    attachments: 5,
                    accesses: 5,
                    name_bytes: "scene_materials".len(),
                    ..Default::default()
                })?;
                Some(Batch::prepare(
                    &compiled,
                    limits.max_materials,
                    limits.max_draws,
                    pages,
                    limits.max_draws,
                    limits.max_lightmapped_draws,
                )?)
            } else {
                None
            };
        let output = config
            .output
            .take()
            .map(|output| {
                PreparedOutput::prepare_with_programs(&mut preparation, config.extent, output)
            })
            .transpose()?;
        Ok(Self {
            config,
            limits,
            preparation,
            output,
            programs,
            opaque_uses_lighting,
            visibility: None,
            shadow_workspace,
            local_lights,
            mode,
            instances,
            characters: Vec::with_capacity(limits.max_character_draws),
            forward_materials,
            opaque: Batch::prepare(
                &compiled,
                limits.max_materials,
                limits.max_draws,
                pages,
                limits.max_draws,
                limits.max_lightmapped_draws,
            )?,
            transparent: Batch::prepare(
                &compiled,
                limits.max_materials,
                limits.max_draws,
                pages,
                limits.max_draws,
                0,
            )?,
            // Shadow commands have been consumed by the Graph before camera
            // depth is recorded, so the two stages can share their scratch.
            shadow: Batch::prepare(
                &compiled,
                if render_shadows || rect_count > 0 || prepass.is_some() {
                    limits.max_materials
                } else {
                    0
                },
                casters.max(depth_draws),
                pages,
                shadow_draws.max(depth_draws),
                0,
            )?,
            prepass,
        })
    }
}

fn pipeline(program: ManagedRasterProgram, sample_count: SampleCount) -> RasterPipelineRequest {
    RasterPipelineRequest {
        program,
        sample_count,
    }
}
