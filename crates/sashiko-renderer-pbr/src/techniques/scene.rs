//! Shared preparation and Graph declarations for the standard PBR recipes.

mod inputs;
mod meadow;
mod prepare;
pub(crate) use prepare::reserve_receivers;
pub(super) use prepare::{camera_sets, material_sets};
mod shadows;

use crate::core::capacity::Preparation;
use crate::core::graph::{
    Binding, BufferDesc, BufferHandle, Graph, GraphError, ImageDesc, ImageHandle, ImageView,
    LoadOp, RasterDraw, RasterPass, SampleCount,
};
use crate::core::program::{ManagedRasterProgram, SamplerDescriptor};

use crate::{
    passes::{
        output::{Exposure, OutputImages, PreparedOutput},
        pbr::{RasterTemplates, forward_plus::TileCulling},
    },
    pbr::indirect_shadow::{IndirectShadowMode, ShadowStage},
};

use super::{
    CameraStorage, PbrConfig, PbrDrawInput, SceneImages, SunShadows,
    batch::{Batch, Bindings, image_binding, sampler_binding},
};
use crate::pbr::{
    Bounds, CASCADE_COUNT, Draw, Environment, PreparedView, SHADOW_IMAGES, SceneLimits,
    ShadowSettings, ShadowSource, Sun, VIEW_BYTES, ViewInput,
    instances::{InstanceBuffer, PreparedInstances},
};
use crate::pipeline::occlusion::Geometry;

pub(super) struct ScenePrograms {
    character: Option<ManagedRasterProgram>,
    world: RasterTemplates,
    model: Option<RasterTemplates>,
    surfaces: Surfaces,
}

/// The stock and generated paths must enumerate exactly the same lightmap
/// layouts. A receiver has neither compact data nor a multisample resolve.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct LightmapVariant {
    packed: bool,
    pub stage: ShadowStage,
    compact: bool,
}

impl LightmapVariant {
    pub(super) fn new(packed: bool, stage: ShadowStage, compact: bool) -> Self {
        Self {
            packed,
            stage,
            compact: compact && stage != ShadowStage::Receiver,
        }
    }

    pub(super) fn variants(
        model: bool,
        limits: SceneLimits,
        samples: SampleCount,
    ) -> impl Iterator<Item = Self> {
        [
            ShadowStage::Off,
            ShadowStage::Full,
            ShadowStage::Receiver,
            ShadowStage::Resolve,
        ]
        .into_iter()
        .filter(move |&stage| {
            limits.max_lightmapped_draws > 0
                && (stage == ShadowStage::Off || limits.max_indirect_shadow_capsules > 0)
                && (samples == SampleCount::X1
                    || !matches!(stage, ShadowStage::Receiver | ShadowStage::Resolve))
        })
        .flat_map(move |stage| {
            [false, true]
                .into_iter()
                .take(if model { 1 } else { 2 })
                .flat_map(move |packed| {
                    [false, true]
                        .into_iter()
                        .take(if stage == ShadowStage::Receiver { 1 } else { 2 })
                        .map(move |compact| Self::new(packed, stage, compact))
                })
        })
    }

    pub(super) fn program(
        self,
        base: &ManagedRasterProgram,
        prepass: bool,
    ) -> Option<ManagedRasterProgram> {
        crate::passes::pbr::lightmapped_program(
            base,
            self.packed,
            self.stage,
            self.compact,
            prepass,
        )
    }
}

// Transform, packed vertices, shadow stage, compact surface page.
type Surfaces = [[[[Option<ManagedRasterProgram>; 2]; 4]; 2]; 2];

impl ScenePrograms {
    pub(super) fn surface(
        &self,
        model: bool,
        packed: bool,
        stage: ShadowStage,
        compact: bool,
    ) -> Option<&ManagedRasterProgram> {
        let variant = LightmapVariant::new(packed, stage, compact);
        self.surfaces[usize::from(model)][usize::from(variant.packed)][variant.stage as usize]
            [usize::from(variant.compact)]
        .as_ref()
    }
}

struct PreparedLights {
    layout: crate::passes::pbr::forward_plus::LocalLightLayout,
    bytes: Vec<u8>,
    mask: (ImageDesc, TileCulling),
    programs: ScenePrograms,
}

/// Immutable recipe settings and scratch reused when declaring frames. The
/// Graph owns all recorded work, so prepare another frame after construction.
pub(super) struct PreparedScene {
    config: PbrConfig,
    pub(super) limits: SceneLimits,
    preparation: Preparation,
    output: Option<PreparedOutput>,
    programs: ScenePrograms,
    local_lights: Option<PreparedLights>,
    pub(super) shadow_workspace: Option<crate::pbr::indirect_shadow::Workspace>,
    instances: Option<PreparedInstances>,
    characters: Vec<RasterDraw>,
    opaque: Batch,
    transparent: Batch,
    shadow: Batch,
    prepass: Option<DepthPrograms>,
    grass: Option<meadow::Deferred>,
    cover: meadow::Coverage,
    visibility: Option<super::visibility::Prepared>,
}

struct DepthPrograms {
    world: ManagedRasterProgram,
    model: Option<ManagedRasterProgram>,
}

pub(crate) struct ReceiverDepth {
    pub(super) image: ImageHandle,
    transforms: Option<InstanceBuffer>,
    foliage: Option<meadow::Plan>,
    early: Option<meadow::Surfaces>,
}

const RECEIVER_CAMERA: &str = "receiver camera";
const RECEIVER_DEPTH: &str = "shared receiver depth";

fn receiver_camera(
    graph: &mut Graph,
    frame: &super::ReceiverInput<'_>,
) -> Result<BufferHandle, GraphError> {
    let camera = graph.buffer(RECEIVER_CAMERA, camera_desc())?;
    // Lighting projection is not available until the page table is built.
    graph.upload_buffer(RECEIVER_CAMERA, camera, 0, frame.view.uniform_bytes())?;
    Ok(camera)
}

impl PreparedScene {
    pub(super) fn enable_visibility(&mut self) -> Result<(), GraphError> {
        self.visibility = Some(super::visibility::Prepared::new(
            &mut self.preparation,
            &self.config,
            self.limits,
        )?);
        Ok(())
    }

    pub(super) fn config(&self) -> &PbrConfig {
        &self.config
    }

    pub(super) fn preparation(&self) -> &Preparation {
        &self.preparation
    }

    /// Calculate view and cascade projections before selecting draws.
    pub(super) fn prepare_view(
        &self,
        view: ViewInput,
        sun: Sun,
        bounds: impl Into<Option<Bounds>>,
        environment: Environment,
    ) -> Result<PreparedView, GraphError> {
        if view.indirect_shadows == IndirectShadowMode::Half
            && self.config.samples != SampleCount::X1
        {
            return Err(GraphError::invalid_input(
                "half-resolution indirect shadows require single-sample rendering",
            ));
        }
        let mut prepared = PreparedView::prepare(
            view,
            sun,
            bounds.into(),
            environment,
            self.config.extent,
            self.config.shadows,
        )?;
        prepared.shadow_limit = self.limits.max_indirect_shadow_capsules;
        Ok(prepared)
    }

    pub(super) fn append_meadow_receivers(
        &mut self,
        graph: &mut Graph,
        frame: &super::ReceiverInput<'_>,
        depth: ImageView,
    ) -> Result<(), GraphError> {
        if let Some(layer) = frame.meadow {
            let camera = receiver_camera(graph, frame)?;
            self.cover
                .receivers(graph, depth, camera, frame.materials, layer)?;
        }
        Ok(())
    }

    fn foliage_plan(
        &self,
        frame: &super::ReceiverInput<'_>,
        transforms: Option<InstanceBuffer>,
        shared_depth: bool,
        occlusion: bool,
    ) -> Option<meadow::Plan> {
        let layer = frame.meadow?;
        // Occlusion/recovery maps every draw to an indirect command at
        // the same index. That list cannot lose individual crown draws.
        let plan = meadow::Routing {
            split: self.grass.is_some() && !occlusion,
            visibility: self.visibility.is_some(),
            local_lights: !frame.lights.as_slice().is_empty(),
            shared_depth,
            unlit: frame.forward_draws.is_some_and(|draws| draws.has_unlit),
            full_instances: transforms.is_some_and(|t| {
                t.page_bytes == crate::pbr::instances::InstanceTier::Full.bytes() as u64
            }),
        }
        .plan(layer.shared_fill);
        #[cfg(feature = "frame-profiling")]
        crate::core::profiling::trace::count(plan.path.counter(), 1);
        Some(plan)
    }

    // Posed and rigid PBR receivers use their camera geometry. Procedural
    // strips contribute either masked depth or the combined material pass.
    // Unlit geometry still follows the separate depth completion path.
    pub(super) fn prime_receivers(
        &mut self,
        graph: &mut Graph,
        frame: &super::ReceiverInput<'_>,
    ) -> Result<ReceiverDepth, GraphError> {
        let programs = self.prepass.as_ref().expect("single-sample camera prepass");
        let camera = receiver_camera(graph, frame)?;
        let transforms = match &mut self.instances {
            Some(instances) if !frame.transforms.is_empty() => {
                Some(instances.append(graph, frame.transforms)?)
            }
            _ => None,
        };
        let [w, h] = self.config.extent;
        let image = graph.image("depth", ImageDesc::depth32(w, h))?;
        let target = graph.image_view(image, 0, 0)?;
        let foliage = self.foliage_plan(frame, transforms, true, false);
        let early = foliage.filter(|p| p.path == meadow::Path::Early);
        let skip = early.map(|p| p.crowns).unwrap_or_default();
        let batch = programs.record(
            graph,
            &mut self.shadow,
            camera,
            frame.materials,
            Geometry {
                draws: frame.opaque,
                actors: frame.character_draws(),
                transforms,
                args: &[],
                recovered: &[],
            },
            DepthExtras {
                skip,
                meadow: frame.meadow.filter(|_| early.is_none()),
                unlit: None,
            },
        )?;
        crate::passes::pbr::add_depth_pass(
            graph,
            RECEIVER_DEPTH,
            target,
            LoadOp::Clear(1.),
            |pass| batch.draw(pass),
        )?;
        let early = if let (Some(deferred), Some(layer)) =
            (&mut self.grass, frame.meadow.filter(|_| early.is_some()))
        {
            Some(deferred.surfaces(
                graph,
                image,
                camera,
                frame.materials,
                layer,
                meadow::Crowns {
                    selection: skip,
                    batch: &mut self.opaque,
                    programs: &self.programs,
                    transforms,
                    draws: frame.opaque,
                },
            )?)
        } else {
            None
        };
        Ok(ReceiverDepth {
            image,
            transforms,
            foliage,
            early,
        })
    }

    pub(super) fn add_scene_using(
        &mut self,
        graph: &mut Graph,
        mut frame: PbrDrawInput<'_>,
        append_scene: impl FnOnce(
            &mut Graph,
            RasterScene<'_>,
        ) -> Result<(ImageHandle, Option<ImageHandle>), GraphError>,
    ) -> Result<SceneImages, GraphError> {
        self.limits.check_lights(frame.lights)?;
        if let Some(target) = frame.rect_target {
            target.check(frame.lights.as_slice())?;
        }
        if !frame.lights.as_slice().is_empty() {
            let state = self
                .local_lights
                .as_mut()
                .ok_or_else(|| GraphError::invalid_input("local lights were not reserved"))?;
            state.layout.encode_slots(
                self.config.extent,
                frame.lights.as_slice(),
                &mut state.bytes,
                |i| frame.rect_target.map_or(i, |t| t.slot(i)),
            )?;
            if frame.fog.is_some() {
                state.layout.set_tiled(&mut state.bytes);
            }
        }
        let transform_end = self.check_frame(graph, &frame)?;
        let camera = match frame.camera_target {
            Some(buffer) => buffer,
            None => graph.buffer("pbr camera", camera_desc())?,
        };
        if self.config.camera_storage != CameraStorage::PreUploaded {
            let virtual_bytes;
            let bytes = if let SunShadows::Virtual(sun) = &frame.sun_shadows {
                virtual_bytes = sun.camera_bytes(frame.view.uniform_bytes());
                &virtual_bytes
            } else {
                frame.view.uniform_bytes()
            };
            graph.upload_buffer("pbr camera upload", camera, 0, bytes)?;
        }
        let transforms = match (&frame.receivers, &mut self.instances) {
            (Some(receivers), _) => receivers.transforms,
            (_, Some(instances)) if transform_end != 0 => {
                Some(instances.append(graph, &frame.transforms[..transform_end])?)
            }
            _ => None,
        };
        let (shadow_views, shadow_images) = match (self.config.shadows, frame.sun_shadows) {
            (crate::pbr::DirectionalShadows::Virtual { .. }, SunShadows::Virtual(sun)) => {
                let distant = sun.distant.map_or(sun.atlas, |(image, _)| image);
                ([sun.atlas, sun.table, distant, sun.atlas], None)
            }
            (crate::pbr::DirectionalShadows::Cascades(settings), SunShadows::Cascades(sources)) => {
                let views =
                    self.add_shadows(graph, camera, &frame, settings, sources, transforms)?;
                (views, Some(views.map(ImageView::image)))
            }
            (crate::pbr::DirectionalShadows::Disabled, SunShadows::Disabled(placeholder)) => {
                ([placeholder.view(); CASCADE_COUNT], None)
            }
            _ => unreachable!("shadow inputs were checked before graph mutation"),
        };
        let atlas = self.add_rect_shadows(graph, &frame, transforms)?;
        // Keep the source table for shadows, transparent draws and receivers.
        // Only the camera prepass and opaque color use compacted tables.
        let foliage = match &frame.receivers {
            Some(primed) => primed.foliage,
            None if frame.meadow.is_some() => self.foliage_plan(
                &super::ReceiverInput::from(&frame),
                transforms,
                false,
                frame.occlusion.is_some(),
            ),
            None => None,
        };
        let crowns = foliage.map(|p| p.crowns).unwrap_or_default();
        let mut occlusion = frame.occlusion.take();
        let direct = Geometry {
            draws: frame.opaque,
            actors: frame.character_draws(),
            transforms,
            args: &[],
            recovered: &[],
        };
        let unlit = frame.forward_draws.filter(|draws| draws.has_unlit);
        let (mut primed_depth, visible, mut prepass) = if let Some(test) = &mut occlusion {
            let programs = self.prepass.as_ref().expect("Forward+ camera depth");
            let [w, h] = self.config.extent;
            let depth = graph.image("depth", ImageDesc::depth32(w, h))?;
            let target = graph.image_view(depth, 0, 0)?;
            let (early, deferred) = test.early(graph, direct, transform_end)?;
            let batch = programs.record(
                graph,
                &mut self.shadow,
                camera,
                frame.materials,
                early,
                DepthExtras {
                    skip: Default::default(),
                    unlit,
                    meadow: frame.meadow,
                },
            )?;
            crate::passes::pbr::add_depth_pass(
                graph,
                "scene_depth",
                target,
                LoadOp::Clear(1.),
                |pass| batch.draw(pass),
            )?;
            let visible = test.resolve(graph, depth, direct, deferred)?;
            if !visible.recovered.is_empty() {
                // Complete depth before shading. Alpha-tested materials retain
                // the normal read-only depth test even on disocclusion frames.
                let repair = Geometry {
                    args: visible.recovered,
                    ..visible
                };
                let batch = programs.record(
                    graph,
                    &mut self.shadow,
                    camera,
                    frame.materials,
                    repair,
                    DepthExtras::default(),
                )?;
                crate::passes::pbr::add_depth_pass(
                    graph,
                    "scene_depth_recovered",
                    target,
                    LoadOp::Load,
                    |pass| batch.draw(pass),
                )?;
            }
            (Some(depth), visible, None)
        } else {
            let primed = frame.receivers.as_ref().map(|r| r.image);
            let cover = frame.meadow.filter(|_| primed.is_none());
            let remaining = if primed.is_some() {
                Geometry {
                    draws: &[],
                    actors: &[],
                    ..direct
                }
            } else {
                direct
            };
            let prepass = self
                .prepass
                .as_ref()
                .filter(|_| {
                    !remaining.draws.is_empty()
                        || !remaining.actors.is_empty()
                        || unlit.is_some()
                        || cover.is_some()
                })
                .map(|programs| {
                    programs.record(
                        graph,
                        &mut self.shadow,
                        camera,
                        frame.materials,
                        remaining,
                        DepthExtras {
                            skip: Default::default(),
                            unlit,
                            meadow: cover,
                        },
                    )
                })
                .transpose()?;
            (primed, direct, prepass)
        };
        let lighting = lighting_bindings(frame.view.environment(), shadow_views);
        // Leave the grass in the forward batch for visibility or recovered
        // draws, local lights, per-material fill and diagnostic colours.
        let grass = if let (Some(deferred), Some(surfaces)) =
            (&self.grass, frame.receivers.as_ref().and_then(|r| r.early))
        {
            Some(deferred.lighting(surfaces, camera, &lighting))
        } else if let (Some(deferred), Some(layer)) = (&mut self.grass, frame.meadow)
            && foliage.is_some_and(|p| p.path == meadow::Path::Late)
        {
            let batch = prepass.take().expect("late foliage follows camera depth");
            let [w, h] = self.config.extent;
            let (depth, load) = match primed_depth {
                Some(depth) => (depth, LoadOp::Load),
                None => (
                    graph.image("depth", ImageDesc::depth32(w, h))?,
                    LoadOp::Clear(1.),
                ),
            };
            let view = graph.image_view(depth, 0, 0)?;
            crate::passes::pbr::add_depth_pass(graph, "scene_depth", view, load, |pass| {
                batch.draw(pass)
            })?;
            primed_depth = Some(depth);
            let trees = meadow::Crowns {
                selection: crowns,
                batch: &mut self.opaque,
                programs: &self.programs,
                transforms: visible.transforms,
                draws: visible.draws,
            };
            let surfaces =
                deferred.surfaces(graph, depth, camera, frame.materials, layer, trees)?;
            Some(deferred.lighting(surfaces, camera, &lighting))
        } else {
            None
        };
        let mut extended = [lighting[0]; crate::core::program::MAX_RASTER_BINDINGS - 7];
        extended[..lighting.len()].copy_from_slice(&lighting);
        let mut count = lighting.len();
        let mut programs = &self.programs;
        let mut fog_mask = None;
        let mut point_lights = None;
        let mut tiled_light_source = None;
        if !frame.lights.as_slice().is_empty() {
            let state = self.local_lights.as_ref().expect("checked at entry");
            let view = state.layout.upload(graph, &state.bytes)?;
            let (desc, program) = &state.mask;
            let target = graph.image("tile light masks", *desc)?;
            let tiles = graph.image_view(target, 0, 0)?;
            crate::passes::pbr::forward_plus::append_culling(program, graph, camera, view, tiles)?;
            fog_mask = Some(tiles);
            tiled_light_source = Some((view, state.layout.image_desc()));
            for binding in crate::passes::pbr::forward_plus::raster_bindings(view, tiles, atlas) {
                extended[count] = binding;
                count += 1;
            }
            programs = &state.programs;
            point_lights = Some((view, atlas.unwrap_or(view)));
        }
        let mut opaque_bindings = Bindings::Scene {
            fog: None,
            programs,
            stage: if frame.view.shadow_view.is_some() {
                ShadowStage::Full
            } else {
                ShadowStage::Off
            },
            half: None,
            packed_light_slot: None,
            shadow_view: frame.view.shadow_view,
            camera,
            local_lights: point_lights.is_some(),
            lighting: &extended[..count],
        };
        let forward_bindings = Bindings::Scene {
            fog: match frame.fog {
                Some(fog) => Some((fog.params, graph.image_view(fog.integrated, 0, 0)?)),
                None => None,
            },
            programs,
            stage: ShadowStage::Off,
            half: None,
            packed_light_slot: None,
            shadow_view: None,
            camera,
            local_lights: point_lights.is_some(),
            lighting: &extended[..count],
        };
        let opaque_model = programs.model.as_ref().map(|model| &model.opaque);
        let blend_model = programs.model.as_ref().map(|model| &model.blend);
        if frame.view.shadow_mode == IndirectShadowMode::Half
            && let Some(shadow_table) = frame.view.shadow_view
            && frame.opaque.iter().any(|d| {
                matches!(
                    d,
                    Draw::Lightmapped { .. } | Draw::LightmappedIndirect { .. }
                )
            })
        {
            let [w, h] = self.config.extent.map(|n| n.div_ceil(2));
            let image = graph.image("half indirect visibility", ImageDesc::rgba16_float(w, h))?;
            let depth = graph.image("half receiver depth", ImageDesc::depth32(w, h))?;
            let image = graph.image_view(image, 0, 0)?;
            let depth = graph.image_view(depth, 0, 0)?;
            if let Bindings::Scene { ref mut stage, .. } = opaque_bindings {
                *stage = ShadowStage::Receiver;
            }
            self.opaque.reset_bindings(frame.materials.len());
            self.opaque.record(
                graph,
                &programs.world.opaque,
                opaque_bindings,
                frame.materials,
                frame.opaque.iter().copied(),
                opaque_model.zip(transforms),
            )?;
            use crate::core::graph::{Attachment, LoadOp, RasterAttachments, StoreOp};
            graph.raster(
                "half indirect shadow receivers",
                RasterAttachments {
                    colors: &[Attachment {
                        view: image,
                        load: LoadOp::Clear([0.; 4]),
                        store: StoreOp::Store,
                    }],
                    color_resolves: &[],
                    depth: Some(Attachment {
                        view: depth,
                        load: LoadOp::Clear(1.),
                        store: StoreOp::Discard,
                    }),
                },
                |pass| self.opaque.draw(pass, &programs.world.opaque, opaque_model),
            )?;
            if let Bindings::Scene {
                ref mut stage,
                ref mut half,
                ref mut packed_light_slot,
                ..
            } = opaque_bindings
            {
                if let Some((lights, desc)) = tiled_light_source {
                    if frame.view.shadow_light_tail != Some(desc) {
                        return Err(GraphError::invalid_input(
                            "incompatible Forward+ shadow table",
                        ));
                    }
                    let table = shadow_table.image();
                    let height = graph.image_desc(table)?.height;
                    let region = crate::core::graph::ImageRegion::mip(desc, 0)?;
                    graph.copy_image_region(
                        "pack Forward+ light table",
                        lights.image(),
                        region,
                        table,
                        0,
                        [0, height - desc.height],
                    )?;
                    *packed_light_slot = Some(lighting.len());
                }
                *stage = ShadowStage::Resolve;
                *half = Some(image);
            }
        }
        self.opaque.reset_bindings(frame.materials.len());
        self.transparent.reset_bindings(frame.materials.len());
        self.opaque.record(
            graph,
            &programs.world.opaque,
            opaque_bindings,
            frame.materials,
            visible
                .draws
                .iter()
                .filter(|d| self.visibility.is_none() || !super::visibility::reconstructible(d))
                .filter(|d| !crowns.includes(d, frame.materials))
                .copied(),
            opaque_model.zip(visible.transforms),
        )?;
        if !visible.args.is_empty() {
            self.opaque.use_indirect(
                &visible.args[..visible.draws.len()],
                &programs.world.opaque,
                opaque_model,
            );
        }
        self.opaque.append_meadow(
            graph,
            opaque_bindings,
            frame.materials,
            opaque_model,
            frame.meadow.filter(|_| grass.is_none()),
        )?;
        self.transparent.record(
            graph,
            &programs.world.blend,
            forward_bindings,
            frame.materials,
            frame.transparent.iter().copied(),
            blend_model.zip(transforms),
        )?;
        let characters = CharacterBatch::record(
            &mut self.characters,
            graph,
            &frame,
            forward_bindings,
            programs.character.as_ref(),
            visible,
        )?;
        let split_motion = grass.as_ref().map(|g| g.motion);
        let (hdr, depth) = append_scene(
            graph,
            RasterScene {
                visibility: self
                    .visibility
                    .as_mut()
                    .map(|state| super::visibility::Frame {
                        state,
                        bindings: opaque_bindings,
                        transforms,
                        materials: frame.materials,
                        draws: frame.opaque,
                    }),
                prepass,
                primed_depth,
                characters,
                fog: frame.fog.map(|fog| crate::passes::froxel::Lighting {
                    frame: fog,
                    camera,
                    shadows: shadow_views,
                    irradiance: frame.view.environment().irradiance,
                    lights: point_lights.map(|(v, _)| v),
                    mask: fog_mask,
                }),
                has_transparency: !frame.transparent.is_empty()
                    || frame.forward_draws.is_some_and(|draws| draws.has_blend()),
                forward_draws: frame.forward_draws,
                grass,
                opaque: &self.opaque,
                transparent: &self.transparent,
                programs,
            },
        )?;
        let meadow_motion = match (frame.meadow.filter(|l| l.draw.motion), split_motion, depth) {
            (Some(_), Some(motion), _) => Some(motion),
            (Some(layer), None, Some(depth)) => {
                self.cover
                    .motion(graph, depth, camera, frame.materials, layer)?
            }
            _ => None,
        };
        Ok(SceneImages {
            #[cfg(feature = "quality-capture")]
            quality: None,
            hdr,
            depth,
            meadow_motion,
            shadows: shadow_images,
            camera,
        })
    }

    /// Tone map and encode the scene's HDR result or a compatible custom HDR
    /// result with this recipe's prepared output settings.
    pub(super) fn add_output(
        &self,
        graph: &mut Graph,
        hdr: ImageHandle,
        exposure: f32,
    ) -> Result<OutputImages, GraphError> {
        let (output, exposure) = self.checked_output(exposure)?;
        output.append_validated(graph, graph.image_view(hdr, 0, 0)?, exposure)
    }

    pub(super) fn checked_output(
        &self,
        exposure: f32,
    ) -> Result<(&PreparedOutput, Exposure), GraphError> {
        let output = self
            .output
            .as_ref()
            .ok_or_else(|| GraphError::invalid_input("standard SDR output was not prepared"))?;
        Ok((output, PreparedOutput::validate_exposure(exposure)?))
    }
}

impl PbrDrawInput<'_> {
    fn character_draws(&self) -> &[super::CharacterDraw] {
        self.forward_draws
            .map_or(&[], |draws| draws.characters.as_slice())
    }
}

/// Pair the selected sun / local-light program with its recorded operands.
/// A scene without character draws never binds a character program.
struct CharacterBatch<'a> {
    program: &'a ManagedRasterProgram,
    draws: &'a [RasterDraw],
    args: &'a [crate::core::graph::IndexedIndirectArgs],
}

impl<'a> CharacterBatch<'a> {
    fn record(
        scratch: &'a mut Vec<RasterDraw>,
        graph: &mut Graph,
        frame: &PbrDrawInput<'_>,
        bindings: Bindings<'_>,
        program: Option<&'a ManagedRasterProgram>,
        visible: Geometry<'a>,
    ) -> Result<Option<Self>, GraphError> {
        let draws = visible.actors;
        if draws.is_empty() {
            return Ok(None);
        }
        // StandardPipeline bounds this private queue by max_character_draws
        // and assigns a transform even for identity instances.
        let program = program.expect("character capacity was prepared");
        let table = visible
            .transforms
            .expect("character draws have model transforms");
        scratch.clear();
        for draw in draws {
            scratch.push(bindings.character(
                graph,
                program,
                frame.materials[draw.geometry.material],
                table,
                draw,
            )?);
        }
        Ok(Some(Self {
            program,
            draws: scratch,
            args: visible.args.get(visible.draws.len()..).unwrap_or_default(),
        }))
    }

    fn draw(&self, pass: &mut RasterPass<'_, '_>) -> Result<(), GraphError> {
        if !self.args.is_empty() {
            for (draw, &args) in self.draws.iter().zip(self.args) {
                pass.draw_indirect(self.program, args, draw.bindings, draw.parameters)?;
            }
            return Ok(());
        }
        pass.draw_generated(self.program, self.draws.len(), |i| &self.draws[i])
    }
}

// Only the initial pass includes these draws. The repair pass covers
// previously occluded direct geometry alone.
#[derive(Default)]
struct DepthExtras<'a> {
    skip: meadow::CrownSelection,
    unlit: Option<&'a super::ForwardDraws>,
    meadow: Option<crate::meadow::Resolved<'a>>,
}

impl DepthPrograms {
    fn record<'a>(
        &'a self,
        graph: &mut Graph,
        commands: &'a mut Batch,
        camera: BufferHandle,
        materials: &[crate::material::GraphMaterial],
        geometry: Geometry<'_>,
        extras: DepthExtras<'a>,
    ) -> Result<DepthBatch<'a>, GraphError> {
        let DepthExtras {
            unlit,
            meadow,
            skip,
        } = extras;
        commands.reset_bindings(materials.len());
        commands.record(
            graph,
            &self.world,
            Bindings::CameraDepth { camera },
            materials,
            // Skin and eyes use the ordinary model projection, face parity
            // and LOD coverage. Their optical controls only affect color.
            geometry
                .draws
                .iter()
                .filter(|d| !skip.includes(d, materials))
                .copied()
                .chain(
                    geometry
                        .actors
                        .iter()
                        .map(|d| Draw::model(d.geometry, d.transform)),
                ),
            self.model.as_ref().zip(geometry.transforms),
        )?;
        if !geometry.args.is_empty() {
            commands.use_indirect(geometry.args, &self.world, self.model.as_ref());
        }
        commands.append_meadow(
            graph,
            Bindings::CameraDepth { camera },
            materials,
            self.model.as_ref(),
            meadow,
        )?;
        Ok(DepthBatch {
            commands,
            programs: self,
            unlit,
        })
    }
}

pub(super) struct DepthBatch<'a> {
    commands: &'a Batch,
    programs: &'a DepthPrograms,
    unlit: Option<&'a super::ForwardDraws>,
}

impl DepthBatch<'_> {
    pub(super) fn draw(&self, pass: &mut RasterPass<'_, '_>) -> Result<(), GraphError> {
        if !self.commands.is_empty() {
            self.commands
                .draw(pass, &self.programs.world, self.programs.model.as_ref())?;
        }
        if let Some(draws) = self.unlit {
            draws.draw_unlit_depth(pass)?;
        }
        Ok(())
    }
}

pub(super) struct RasterScene<'a> {
    pub(super) visibility: Option<super::visibility::Frame<'a>>,
    pub(super) fog: Option<crate::passes::froxel::Lighting<'a>>,
    pub(super) prepass: Option<DepthBatch<'a>>,
    pub(super) primed_depth: Option<ImageHandle>,
    characters: Option<CharacterBatch<'a>>,
    pub(super) has_transparency: bool,
    forward_draws: Option<&'a super::ForwardDraws>,
    grass: Option<meadow::Lighting<'a>>,
    opaque: &'a Batch,
    transparent: &'a Batch,
    programs: &'a ScenePrograms,
}

impl RasterScene<'_> {
    pub(super) fn has_overlays(&self, surfaces: usize) -> bool {
        !self.opaque.is_empty()
            || self.grass.is_some()
            || (surfaces == 0 && (self.characters.is_some() || self.has_forward_opaque()))
    }
    pub(super) fn has_forward_opaque(&self) -> bool {
        self.forward_draws.is_some_and(|draws| draws.has_opaque())
    }
    pub(super) fn draw_forward_opaque(
        &self,
        pass: &mut RasterPass<'_, '_>,
    ) -> Result<(), GraphError> {
        if let Some(batch) = &self.characters {
            batch.draw(pass)?;
        }
        if let Some(draws) = self.forward_draws {
            draws.draw_opaque(pass)?
        }
        Ok(())
    }
    pub(super) fn draw_opaque(&self, pass: &mut RasterPass<'_, '_>) -> Result<(), GraphError> {
        self.draw_pbr_opaque(pass)?;
        self.draw_forward_opaque(pass)
    }
    pub(super) fn draw_pbr_opaque(&self, pass: &mut RasterPass<'_, '_>) -> Result<(), GraphError> {
        if !self.opaque.is_empty() {
            self.opaque.draw(
                pass,
                &self.programs.world.opaque,
                self.programs.model.as_ref().map(|model| &model.opaque),
            )?;
        }
        if let Some(grass) = &self.grass {
            grass.draw(pass)?;
        }
        Ok(())
    }

    pub(super) fn draw_transparent(&self, pass: &mut RasterPass<'_, '_>) -> Result<(), GraphError> {
        if let Some(draws) = self.forward_draws {
            // StandardPipeline records one PBR command per sorted object, so
            // these ranges also index the recorded commands.
            return draws.draw_color(pass, |pass, range| {
                self.transparent.draw_range(
                    pass,
                    &self.programs.world.blend,
                    self.programs.model.as_ref().map(|model| &model.blend),
                    range,
                )
            });
        }
        self.transparent.draw(
            pass,
            &self.programs.world.blend,
            self.programs.model.as_ref().map(|model| &model.blend),
        )
    }
}

const ENVIRONMENT_SAMPLER: SamplerDescriptor = SamplerDescriptor::LinearRepeatUClampV;
const SHADOW_SAMPLER: SamplerDescriptor = SamplerDescriptor::ShadowCompare;

fn lighting_bindings(
    environment: Environment,
    shadows: [ImageView; CASCADE_COUNT],
) -> [Binding; 11] {
    [
        image_binding(2, 0, environment.irradiance),
        image_binding(2, 1, environment.reflection),
        image_binding(2, 2, environment.brdf_lut),
        sampler_binding(2, 3, ENVIRONMENT_SAMPLER),
        image_binding(
            2,
            4,
            environment
                .local_reflections
                .map_or(environment.reflection, |local| local.atlas),
        ),
        image_binding(3, 0, shadows[0]),
        image_binding(3, 1, shadows[1]),
        image_binding(3, 2, shadows[2]),
        image_binding(3, 3, shadows[3]),
        sampler_binding(3, 4, SHADOW_SAMPLER),
        crate::pbr::ReflectionProbes::bind_metadata(environment.reflection_metadata),
    ]
}

fn shadow_desc(settings: ShadowSettings) -> ImageDesc {
    ImageDesc::depth32(settings.resolution, settings.resolution)
}

const fn camera_desc() -> BufferDesc {
    BufferDesc {
        size: VIEW_BYTES as u64,
    }
}

fn checked(value: Option<usize>) -> Result<usize, GraphError> {
    value.ok_or_else(|| GraphError::invalid_input("PBR frame capacity overflow"))
}
