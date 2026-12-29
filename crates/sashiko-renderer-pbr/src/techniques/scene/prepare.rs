//! Resolve program variants and reserve all draw, upload and resource capacity.
use super::*;
use crate::core::{
    capacity::{GraphRequirements, WorkingSet},
    program::RasterPipelineRequest,
};
use crate::passes::pbr::{TransformTechnique, transformed_programs};
use crate::pbr::instances::InstanceTier;

impl ScenePrograms {
    fn new(
        world: RasterTemplates,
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
    ) -> Result<Vec<RasterPipelineRequest>, GraphError> {
        let samples = config.samples;
        let imports = &config.shader_assets;
        let mut raster = Vec::new();
        if let Some(character) = self.character.as_mut() {
            if config.depth_prepass {
                *character = crate::passes::pbr::after_depth(character);
            }
            *character = imports.resolve(character.clone())?;
            raster.push(pipeline(
                character.clone(),
                SampleCount::X1,
                limits.max_character_draws,
            ));
        }
        for (model, programs) in std::iter::once(&mut self.world)
            .chain(self.model.iter_mut())
            .enumerate()
        {
            let tier = if model == 0 {
                None
            } else {
                InstanceTier::for_limit(limits.max_transforms)?
            };
            let base = programs.opaque.clone();
            if config.depth_prepass {
                programs.opaque = crate::passes::pbr::after_depth(&base);
            }
            for (program, count, shadow) in [
                (&mut programs.opaque, samples, false),
                (&mut programs.blend, samples, false),
            ]
            .into_iter()
            .chain(include_shadows.then_some((
                &mut programs.shadow,
                SampleCount::X1,
                true,
            ))) {
                *program = imports.resolve(program.clone())?;
                raster.push(pipeline(
                    program.clone(),
                    count,
                    material_sets(config, limits, tier, shadow, false),
                ));
            }
            for variant in LightmapVariant::variants(model != 0, limits, samples) {
                if let Some(template) = variant.program(&base, config.depth_prepass) {
                    let program = imports.resolve(template)?;
                    raster.push(pipeline(
                        program.clone(),
                        samples,
                        limits.max_lightmapped_draws,
                    ));
                    self.surfaces[model][usize::from(variant.packed)][variant.stage as usize]
                        [usize::from(variant.compact)] = Some(program);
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
        tier: Option<InstanceTier>,
        culling: Option<TileCulling>,
    ) -> Result<Self, GraphError> {
        use crate::passes::pbr::{
            forward_plus::{CULL_PASS, raster_program},
            shadow_program,
        };
        let layout =
            crate::passes::pbr::forward_plus::LocalLightLayout::new(limits.max_local_lights)?;
        let world = RasterTemplates {
            opaque: raster_program(false),
            blend: raster_program(true),
            shadow: shadow_program(),
        };
        let mut programs = ScenePrograms::new(
            world,
            tier.map(|tier| (tier, TransformTechnique::Tiled)),
            limits.max_character_draws > 0,
        );
        let mask = layout.tile_mask_desc(config.extent[0], config.extent[1])?;
        let culling = culling
            .ok_or_else(|| GraphError::invalid_input("missing Forward+ tile culling shader"))?;
        let raster = programs.raster_requests(config, false, limits)?;
        prep.reserve_image(layout.image_desc(), 1)?;
        prep.reserve_image(mask, 1)?;
        prep.add_requirements(
            GraphRequirements {
                resources: 2,
                passes: 2,
                compute_dispatches: 1,
                accesses: 4,
                bindings: 3,
                name_bytes: "local lightslocal light updatetile light masks".len()
                    + CULL_PASS.len(),
                upload_bytes: layout.byte_len(),
                ..Default::default()
            },
            WorkingSet {
                raster: &raster,
                compute: std::slice::from_ref(culling.program()),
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
            mask: (mask, culling),
            programs,
        })
    }
}

/// Reserve the receiver-camera upload and the additional boundary where
/// a prepass is split. The regular prepass owns the actual D32 and its
/// commands. A separate receiver map only needs our procedural strips.
pub(crate) fn reserve_receivers(
    prep: &mut Preparation,
    config: &PbrConfig,
    shared: bool,
) -> Result<(), GraphError> {
    if !shared && !config.shader_assets.dedicated_meadow_receivers {
        return Ok(());
    }
    prep.reserve_buffer(camera_desc(), 1)?;
    prep.add_graph_requirements(GraphRequirements {
        resources: 1,
        passes: 1,
        accesses: 1,
        upload_bytes: VIEW_BYTES,
        name_bytes: 2 * RECEIVER_CAMERA.len(),
        ..Default::default()
    })?;
    if shared {
        prep.reserve_raster_pass(RECEIVER_DEPTH, SampleCount::X1, |pass| pass.attachment())
    } else {
        meadow::Coverage::reserve_receivers(prep, config)
    }
}

fn prepare_depth(
    preparation: &mut Preparation,
    config: &PbrConfig,
    limits: SceneLimits,
    tier: Option<InstanceTier>,
) -> Result<Option<DepthPrograms>, GraphError> {
    if !config.depth_prepass {
        return Ok(None);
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
    // Indirect ground cover and pine shoots each append their own
    // table ranges after recording the shared material/page pairs.
    let separate = if config.shader_assets.meadow {
        crate::meadow::PAGES
    } else {
        0
    };
    let pairs = limits
        .max_materials
        .saturating_mul(1 + pages)
        .saturating_add(separate)
        .min(draws);
    let raster = std::iter::once(&world)
        .chain(&model)
        .enumerate()
        .map(|(i, p)| {
            pipeline(
                p.clone(),
                config.samples,
                material_sets(
                    config,
                    limits,
                    if i == 0 { None } else { tier },
                    false,
                    true,
                ),
            )
        })
        .collect::<Vec<_>>();
    let requirements = GraphRequirements {
        passes: 1,
        attachments: 1,
        draws,
        accesses: checked(
            draws
                .checked_mul(3)
                .and_then(|n| n.checked_add(pairs.checked_mul(slots)?))
                .and_then(|n| n.checked_add(1)),
        )?,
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

/// Batch caches one immutable range per material, per transform page.
/// Cascades reuse that cache. Each rectangular-light face and the recovered
/// depth pass starts a fresh cache with its own view or visibility inputs.
pub(in crate::techniques) fn material_sets(
    config: &PbrConfig,
    limits: SceneLimits,
    model: Option<InstanceTier>,
    shadow: bool,
    depth: bool,
) -> usize {
    let pages = camera_pages(config, limits, model).max(1);
    let mut pairs = limits.max_materials.saturating_mul(pages);
    if config.shader_assets.meadow && model.is_some() && !shadow {
        pairs = pairs.saturating_add(crate::meadow::PAGES);
    }
    if shadow {
        let views = limits
            .max_shadowed_rect_lights
            .saturating_mul(crate::pbr::rect_shadows::FACES)
            .saturating_add(usize::from(config.shadows.cascades().is_some()));
        pairs.saturating_mul(views)
    } else {
        pairs
            .min(limits.max_draws)
            .saturating_mul(1 + usize::from(depth && config.shader_assets.two_pass_occlusion))
    }
}

/// A material binds once per world batch and per model table page in
/// Batch::record. The graph registers the immutable shader reads once per
/// raster pass. Count both colour queues even when they share a material.
/// Character controls, baked charts and indirect grass tables are independent.
/// This bound is for bindings only. Geometry reads still scale with commands.
pub(in crate::techniques) fn camera_sets(
    config: &PbrConfig,
    limits: SceneLimits,
    tier: Option<InstanceTier>,
) -> usize {
    let pages = camera_pages(config, limits, tier);
    let draws = limits.max_draws;
    let materials = limits.max_materials;
    let forward = materials
        .saturating_mul(pages.saturating_add(1))
        .saturating_mul(2);
    let foliage = if config.shader_assets.meadow {
        // One extra material/page cache for depth-tested crowns. If
        // deferred lighting is unavailable, the indirect grass commands
        // can each have a separate range instead.
        materials
            .saturating_mul(pages)
            .saturating_add(crate::meadow::PAGES)
    } else {
        0
    };
    forward
        .saturating_add(foliage)
        .saturating_add(limits.max_lightmapped_draws)
        .saturating_add(limits.max_character_draws)
        .min(draws)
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
        culling: Option<TileCulling>,
    ) -> Result<Self, GraphError> {
        let tier = InstanceTier::for_limit(limits.max_transforms)?;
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
            RasterTemplates::default(),
            tier.map(|tier| (tier, TransformTechnique::Sun)),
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
            &mut preparation,
        )?;
        let prepass = prepare_depth(&mut preparation, &config, limits, tier)?;
        let depth_draws = if prepass.is_some() {
            limits.max_draws
        } else {
            0
        };
        let local_lights = if limits.max_local_lights > 0 {
            Some(PreparedLights::new(
                &mut preparation,
                &config,
                limits,
                tier,
                culling,
            )?)
        } else {
            None
        };
        let light_tail = local_lights
            .as_ref()
            .filter(|_| config.samples == SampleCount::X1)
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
                let slots = crate::core::program::MAX_RASTER_BINDINGS;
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
        match config.shadows {
            crate::pbr::DirectionalShadows::Cascades(settings) => {
                settings.validate_cascades()?;
                preparation.reserve_image(shadow_desc(settings), CASCADE_COUNT)?;
            }
            crate::pbr::DirectionalShadows::Virtual { settings, .. } => {
                if config.camera_storage == CameraStorage::PreUploaded {
                    return Err(GraphError::invalid_input(
                        "virtual shadow lighting requires a recipe-uploaded camera",
                    ));
                }
                settings.validate_virtual()?
            }
            crate::pbr::DirectionalShadows::Disabled => {}
        }

        let render_shadows = config.shadows.cascades().is_some();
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
        let raster = programs.raster_requests(&config, render_shadows || rect_count > 0, limits)?;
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
        // A single view either exports bend from its visible leaf surface
        // or draws the masked forward supplement. Never reserve both images.
        let mut split = Preparation::new(limits.frames_in_flight);
        let mut forward = Preparation::new(limits.frames_in_flight);
        let grass = meadow::Deferred::prepare(&mut split, &config, limits)?;
        let cover = meadow::Coverage::prepare(&mut forward, &config)?;
        if config.shader_assets.meadow
            && let Some(model) = &largest_programs.model
        {
            // The ordinary material/page cache cannot supply these ranges.
            // Even a plot with one material binds a distinct transform page
            // per command. Draw and access budgets already use camera_sets.
            forward.add_graph_requirements(GraphRequirements {
                bindings: checked(crate::meadow::PAGES.checked_mul(model.opaque.bindings().len()))?,
                ..Default::default()
            })?;
        }
        preparation.add_alternatives(&[&split, &forward])?;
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
            + 1;
        let shadow_accesses = programs
            .model
            .as_ref()
            .unwrap_or(&programs.world)
            .shadow
            .bindings()
            .len()
            + 2;
        // Keep per-command vertex, index, secondary and indirect reads.
        // Only immutable descriptors benefit from the per-pass cache.
        let sets = camera_sets(&config, limits, tier);
        let accesses = checked(
            sets.checked_mul(scene_accesses)
                .and_then(|n| n.checked_add((limits.max_draws - sets).checked_mul(5)?)),
        )?;
        let accesses =
            checked(accesses.checked_add(checked(shadow_draws.checked_mul(shadow_accesses))?))?;
        let material_bindings: usize = std::iter::once(&largest_programs.world)
            .chain(largest_programs.model.iter())
            .map(|programs| {
                programs.opaque.bindings().len()
                    + programs.blend.bindings().len()
                    + if render_shadows || rect_count > 0 {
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
            visibility: None,
            grass,
            cover,
            shadow_workspace,
            local_lights,
            instances,
            characters: Vec::with_capacity(limits.max_character_draws),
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

fn pipeline(
    program: ManagedRasterProgram,
    sample_count: SampleCount,
    sets: usize,
) -> RasterPipelineRequest {
    RasterPipelineRequest {
        binding_sets: Some(sets),
        program,
        sample_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera_config() -> PbrConfig {
        PbrConfig {
            shader_assets: Default::default(),
            extent: [1920, 1080],
            clear_color: [0., 0., 0., 1.],
            shadows: Default::default(),
            output: None,
            samples: SampleCount::X1,
            depth_prepass: true,
            camera_storage: CameraStorage::Transient,
        }
    }

    #[test]
    fn meadow_receivers_and_motion_have_separate_budgets() {
        let mut config = camera_config();
        let empty = || Preparation::new(std::num::NonZeroUsize::MIN);
        let mut shared = empty();
        reserve_receivers(&mut shared, &config, true).unwrap();
        let req = shared.graph_requirements();
        assert_eq!(
            (req.passes, req.attachments, req.draws, req.upload_bytes),
            (2, 1, 0, VIEW_BYTES)
        );
        let mut dedicated = empty();
        reserve_receivers(&mut dedicated, &config, false).unwrap();
        assert_eq!(dedicated.graph_requirements().passes, 0);
        config.shader_assets.meadow = true;
        config.shader_assets.dedicated_meadow_receivers = true;
        config.samples = SampleCount::X4;
        reserve_receivers(&mut dedicated, &config, false).unwrap();
        let req = dedicated.graph_requirements();
        assert_eq!(
            (req.passes, req.draws, req.raster_constant_words),
            (2, crate::meadow::PAGES, crate::meadow::PAGES)
        );
        assert_eq!(
            dedicated.working_set().raster[0].sample_count,
            SampleCount::X1
        );

        let mut forward = empty();
        meadow::Coverage::prepare(&mut forward, &config).unwrap();
        assert_eq!(forward.graph_requirements().passes, 0);
        config.samples = SampleCount::X1;
        config.shader_assets.meadow_motion = true;
        meadow::Coverage::prepare(&mut forward, &config).unwrap();
        let req = forward.graph_requirements();
        assert_eq!(
            (req.passes, req.attachments, req.draws),
            (1, 2, crate::meadow::MOTION_PAGES)
        );
    }

    #[test]
    fn camera_bindings_follow_material_cache_lifetimes() {
        let mut config = camera_config();
        let mut limits = SceneLimits {
            frames_in_flight: std::num::NonZeroUsize::MIN,
            max_draws: 30_000,
            max_visibility_groups: None,
            max_materials: 61,
            max_transforms: 1025,
            max_character_draws: 3,
            max_lightmapped_draws: 7,
            max_indirect_shadow_capsules: 0,
            max_shadowed_rect_lights: 0,
            max_shadow_casters: 12_000,
            max_local_lights: 0,
        };
        let tier = InstanceTier::for_limit(limits.max_transforms).unwrap();
        // World and two table pages in each of the two colour queues.
        assert_eq!(camera_sets(&config, limits, tier), 61 * 3 * 2 + 10);
        config.shader_assets.meadow = true;
        let pages = crate::meadow::PAGES;
        let bound = camera_sets(&config, limits, tier);
        assert_eq!(bound, 61 * 8 + 10 + pages);
        assert!(bound < limits.max_draws / 10);
        config.shader_assets.two_pass_occlusion = true;
        assert_eq!(
            camera_sets(&config, limits, tier),
            61 * (31 * 2 + 30) + 10 + pages
        );
        limits.max_draws = 7;
        assert_eq!(camera_sets(&config, limits, tier), 7);
        limits.max_draws = 0;
        assert_eq!(camera_sets(&config, limits, None), 0);
    }
}
