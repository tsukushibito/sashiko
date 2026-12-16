//! Draw mixed materials into one scene-linear HDR view.
use crate::passes::pbr::deferred::GBuffer;
pub use crate::pbr::{
    Bounds, CameraStorage, Config, Environment, LocalLight, PreparedView, Projection, SceneImages,
    SceneLimits, ShadowSettings, Sun, Transform, ViewInput,
};
use crate::{
    PipelineResult,
    material::{
        AlphaMode, GraphMaterial, MaterialDefinition, MaterialHandle, MaterialInstance,
        MaterialUniform, Materials,
    },
    mesh::Mesh,
    pbr::{self, DefaultViews},
    scene::RenderObject,
    view::{CameraView, ViewId, ViewImages},
};
use sashiko_renderer_core::{
    capacity::{GraphRequirements, Preparation, WorkingSet},
    graph::{
        Graph, GraphError, RasterBindings, RasterDraw, RasterParameters, RasterPass, SampleCount,
    },
    program::ManagedRasterProgram,
};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

type InstanceKey = ([[u32; 4]; 3], [u32; 2]);

mod batching;
mod classification;
pub(crate) use classification::material_casts_shadow;
mod geometry;
mod history;
mod virtual_history;
pub use geometry::{GeometryPipeline, GeometryPrograms, Technique};
mod input;
mod view;
pub use input::{Draw, GeometryDrawInput};
pub use view::{StandardViewOutput, StandardViewState, StandardViewTimings};

#[derive(Clone, Copy)]
struct StandardJobPolicy {
    updating_shadows: bool,
}

impl StandardJobPolicy {
    // Below this candidate count the complete-frame comparisons change sign
    // across adjacent scene sizes, even for homogeneous opaque draws.
    const MIN_OBJECTS: usize = 50_000;
}
mod scene;
pub use scene::{
    BakedLightingInput, EnvironmentMaps, ProbeLighting, ReflectionProbeInput,
    ResidentBakedLighting, SceneInput,
};
mod surface_upload;
pub use surface_upload::SurfaceUpload;
mod scene_pairs;
pub use scene_pairs::{FrameScene, PipelineId};
mod contract;
pub use contract::*;
mod scene_renderer;
pub use scene_renderer::{CompiledSceneFrame, RetiredViewError, SceneFrame, SceneRenderer};
mod setup;
pub use setup::*;

struct ForwardCommand {
    program: ManagedRasterProgram,
    draw: RasterDraw,
}
impl ForwardCommand {
    fn record_runs(commands: &[Self], pass: &mut RasterPass<'_, '_>) -> Result<(), GraphError> {
        for run in commands.chunk_by(|a, b| a.program.same(&b.program)) {
            pass.draw_generated(&run[0].program, run.len(), |i| &run[i].draw)?;
        }
        Ok(())
    }
}

/// Prepared graph operands, borrowed only during recipe declaration.
pub(crate) struct CharacterDraw {
    pub(crate) geometry: pbr::IndexedDraw,
    pub(crate) transform: u32,
    pub(crate) controls: crate::material::CharacterControls,
}

pub(crate) struct ForwardDraws {
    pub(crate) has_unlit: bool,
    pub(crate) characters: Vec<CharacterDraw>,
    opaque: Vec<ForwardCommand>,
    blend: Vec<(usize, ForwardCommand)>,
    pbr_blends: usize,
    shadow: [Vec<ForwardCommand>; 4],
    rect_shadow: Vec<Vec<ForwardCommand>>,
}
impl ForwardDraws {
    pub(crate) fn draw_unlit_depth(&self, pass: &mut RasterPass<'_, '_>) -> Result<(), GraphError> {
        let depth = ManagedRasterProgram::depth_only();
        let shaded = ManagedRasterProgram::mesh_hdr_prepassed();
        // Same index ranges and clip matrices. Custom vertex shaders can
        // displace geometry, so only reuse draws with the built-in program.
        for run in self.opaque.chunk_by(|a, b| a.program.same(&b.program)) {
            if run[0].program.same(&shaded) {
                pass.draw_generated(&depth, run.len(), |i| &run[i].draw)?;
            }
        }
        Ok(())
    }
    pub(crate) fn has_blend(&self) -> bool {
        !self.blend.is_empty()
    }
    pub(crate) fn has_opaque(&self) -> bool {
        !self.opaque.is_empty() || !self.characters.is_empty()
    }
    pub(crate) fn draw_opaque(&self, pass: &mut RasterPass<'_, '_>) -> Result<(), GraphError> {
        ForwardCommand::record_runs(&self.opaque, pass)
    }
    pub(crate) fn draw_rect_shadow(
        &self,
        pass: &mut RasterPass<'_, '_>,
        face: usize,
    ) -> Result<(), GraphError> {
        ForwardCommand::record_runs(&self.rect_shadow[face], pass)
    }
    pub(crate) fn draw_shadow(
        &self,
        pass: &mut RasterPass<'_, '_>,
        cascade: usize,
    ) -> Result<(), GraphError> {
        ForwardCommand::record_runs(&self.shadow[cascade], pass)
    }
    pub(crate) fn draw_color(
        &self,
        pass: &mut RasterPass<'_, '_>,
        mut pbr: impl FnMut(&mut RasterPass<'_, '_>, Range<usize>) -> Result<(), GraphError>,
    ) -> Result<(), GraphError> {
        let mut start = 0;
        for run in self
            .blend
            .chunk_by(|a, b| a.0 == b.0 && a.1.program.same(&b.1.program))
        {
            let (before, cmd) = &run[0];
            if start < *before {
                pbr(pass, start..*before)?;
            }
            pass.draw_generated(&cmd.program, run.len(), |i| &run[i].1.draw)?;
            start = *before;
        }
        if start < self.pbr_blends {
            pbr(pass, start..self.pbr_blends)?
        }
        Ok(())
    }
}
#[derive(Clone, Copy)]
struct Resolved {
    pbr: Option<usize>,
    color: Option<RasterBindings>,
    shadow: Option<RasterBindings>,
}
/// Settings for the standard scene-linear HDR view.
#[derive(Clone, Debug)]
pub struct StandardConfig {
    pub shader_assets: crate::passes::pbr::PbrShaderAssets,
    /// Use paged directional shadows for the PBR sun. Unlit casters and custom
    /// shadow programs require cascades, or disabled casting on those objects.
    pub virtual_shadows: Option<crate::passes::virtual_shadow::VirtualShadowPrograms>,
    /// Apply FXAA during the frame API's final SDR transfer.
    pub fxaa: bool,
    /// Display processing. Windows default to automatic exposure, headless views to reference output.
    pub display: Option<crate::passes::output::CameraDisplay>,
    pub extent: [u32; 2],
    pub clear_color: [f32; 4],
    pub shadows: Option<ShadowSettings>,
    /// Prime camera depth for standard opaque and alpha-tested surfaces,
    /// including unlit, lightmapped, skin and eye materials in Forward/Forward+.
    pub depth_prepass: bool,
    /// Merge adjacent visible meshes with matching indexed geometry and material.
    /// Uses at most the prepared transform table, with separate runs per cascade.
    pub batch_instances: bool,
    /// Order visible opaque and masked meshes in front-to-back distance bands.
    pub front_to_back: bool,
    /// Sort standard PBR sun casters in light-space bands, independently
    /// of the camera prepass, visible geometry and shadow history.
    pub shadow_front_to_back: bool,
    pub samples: SampleCount,
}

impl StandardConfig {
    #[must_use]
    pub fn with_shader_assets(mut self, shaders: crate::passes::pbr::PbrShaderAssets) -> Self {
        self.shader_assets = shaders;
        self
    }

    /// Single-sample view with an opaque black background.
    pub fn new(extent: [u32; 2]) -> Self {
        Self {
            shader_assets: Default::default(),
            virtual_shadows: None,
            display: None,
            fxaa: false,
            extent,
            clear_color: [0., 0., 0., 1.],
            shadows: None,
            depth_prepass: true,
            batch_instances: true,
            front_to_back: true,
            shadow_front_to_back: false,
            samples: SampleCount::X1,
        }
    }
}

/// Prepared drawing techniques and bounded per-view scratch.
pub struct StandardPipeline {
    batch_instances: bool,
    virtual_shadows: Option<crate::passes::virtual_shadow::SceneShadows>,
    resources: Option<pbr::DefaultResources>,
    recipe: GeometryPipeline,
    alternatives: Vec<([u32; 2], GeometryPipeline)>,
    preparation: Preparation,
    defaults: pbr::PreparedDefaults,
    config: pbr::Config,
    limits: pbr::SceneLimits,
    definitions: HashSet<MaterialDefinition>,
    unlit: ManagedRasterProgram,
    cache: HashMap<MaterialHandle, Resolved>,
    materials: Vec<GraphMaterial>,
    opaque: Vec<pbr::Draw>,
    transparent: Vec<pbr::Draw>,
    rect_casters: Vec<pbr::Draw>,
    casters: [Vec<pbr::Draw>; pbr::CASCADE_COUNT],
    shadow_capsules: Vec<pbr::ShadowCapsule>,
    transforms: Vec<Transform>,
    transform_indices: HashMap<InstanceKey, u32>,
    connected: Vec<Draw>,
    classification: classification::Classification,
    auto_jobs: Option<StandardJobPolicy>,
    timings: Option<StandardViewTimings>,
    front_to_back: bool,
    opaque_order: Vec<batching::OpaqueKey>,
    sort_shadows: bool,
    meshlet_shadows: bool,
    shadow_order: Vec<batching::ShadowKey>,
    shadow_draws: Vec<(pbr::Draw, [bool; pbr::CASCADE_COUNT])>,
    order: Vec<(f64, usize, [bool; pbr::CASCADE_COUNT])>,
    forward: ForwardDraws,
}
impl StandardPipeline {
    /// Prepare once, including all custom definitions that may be used by this scene.
    pub fn new(
        programs: GeometryPrograms,
        config: StandardConfig,
        limits: pbr::SceneLimits,
        definitions: &[MaterialDefinition],
    ) -> Result<Self, GraphError> {
        Self::with_extents(programs, config, limits, definitions, &[])
    }

    // A Frame can opt into a finite set of scene resolutions. All variants
    // use the same geometry contracts, persistent view state and material data.
    fn with_extents(
        programs: GeometryPrograms,
        config: StandardConfig,
        limits: pbr::SceneLimits,
        definitions: &[MaterialDefinition],
        extra: &[[u32; 2]],
    ) -> Result<Self, GraphError> {
        if !definitions.is_empty() && config.samples != SampleCount::X1 {
            return Err(GraphError::invalid_input(
                "custom materials support Forward 1x indexed draws only",
            ));
        }
        let shadow_programs = config.virtual_shadows.filter(|_| config.shadows.is_some());
        if limits.max_character_draws != 0 && shadow_programs.is_some() {
            return Err(GraphError::invalid_input(
                "character surfaces require cascaded or disabled sun shadows",
            ));
        }
        let batch_instances = config.batch_instances;
        let front_to_back = config.front_to_back;
        let sort_shadows = config.shadow_front_to_back && config.shadows.is_some();
        let sort_cascades = sort_shadows && shadow_programs.is_none();
        let meshlet_shadows = shadow_programs.as_ref().is_some_and(|v| v.has_meshlets());
        let config = pbr::Config {
            shader_assets: config.shader_assets,
            extent: config.extent,
            clear_color: config.clear_color,
            shadows: config.shadows,
            depth_prepass: config.depth_prepass
                && !matches!(programs, GeometryPrograms::Deferred(_)),
            samples: config.samples,
            camera_storage: CameraStorage::Transient,
            output: None,
        };
        let alternatives = extra
            .iter()
            .map(|&extent| {
                let variant = pbr::Config {
                    extent,
                    ..config.clone()
                };
                Ok((
                    extent,
                    GeometryPipeline::new(programs.clone(), variant, limits)?,
                ))
            })
            .collect::<Result<Vec<_>, GraphError>>()?;
        let recipe = GeometryPipeline::new(programs, config.clone(), limits)?;
        let mut preparation = Preparation::new(limits.frames_in_flight);
        let choices = std::iter::once(recipe.preparation())
            .chain(alternatives.iter().map(|(_, r)| r.preparation()))
            .collect::<Vec<_>>();
        preparation.add_alternatives(&choices)?;
        let virtual_shadows = shadow_programs
            .map(|programs| {
                crate::passes::virtual_shadow::SceneShadows::prepare(
                    &mut preparation,
                    config.extent,
                    extra,
                    limits.max_draws,
                    programs,
                )
            })
            .transpose()?;
        let defaults = pbr::Defaults::for_recipe(&config).prepare(&mut preparation)?;
        let unlit = if config.depth_prepass {
            ManagedRasterProgram::mesh_hdr_prepassed()
        } else {
            ManagedRasterProgram::mesh_hdr()
        };
        let mut raster = vec![sashiko_renderer_core::program::RasterPipelineRequest {
            program: unlit.clone(),
            sample_count: config.samples,
        }];
        if config.depth_prepass {
            let depth = ManagedRasterProgram::depth_only();
            let words = limits
                .max_draws
                .checked_mul(depth.parameter_size() as usize / 4)
                .ok_or_else(|| GraphError::invalid_input("unlit depth capacity overflow"))?;
            preparation.add_graph_requirements(GraphRequirements {
                raster_constant_words: words,
                ..Default::default()
            })?;
            raster.push(sashiko_renderer_core::program::RasterPipelineRequest {
                program: depth,
                sample_count: config.samples,
            });
        }
        if (config.shadows.is_some() || limits.max_shadowed_rect_lights > 0)
            && !(config.depth_prepass && config.samples == SampleCount::X1)
        {
            raster.push(ManagedRasterProgram::depth_only().into());
        }
        for def in definitions {
            raster.push(def.forward().clone().into());
            if let Some(shadow) = def.shadow() {
                raster.push(shadow.clone().into())
            }
        }
        let max = limits.max_draws;
        let mats = limits.max_materials;
        let shadow_max = if config.shadows.is_some() {
            limits.max_shadow_casters
        } else {
            0
        };
        let overflow = || GraphError::invalid_input("mixed scene capacity overflow");
        let draws = shadow_max
            .checked_mul(4)
            .and_then(|s| max.checked_add(s))
            .ok_or_else(overflow)?;
        let rect_faces = limits
            .max_shadowed_rect_lights
            .checked_mul(pbr::rect_shadows::FACES)
            .ok_or_else(overflow)?;
        let draws = draws
            .checked_add(
                rect_faces
                    .checked_mul(limits.max_shadow_casters)
                    .ok_or_else(overflow)?,
            )
            .ok_or_else(overflow)?;
        let count = |n: usize, k| n.checked_mul(k).ok_or_else(overflow);
        let bindings = definitions
            .iter()
            .map(|d| {
                d.forward()
                    .bindings()
                    .len()
                    .max(d.shadow().map_or(0, |p| p.bindings().len()))
            })
            .max()
            .unwrap_or(0);
        let resources = count(mats, 1 + (2 * bindings).max(4))?;
        // Distinct static meshes and pages can require two more imports per
        // placement. Shared imports are deduplicated by the graph.
        let surface_imports = count(limits.max_lightmapped_draws, 2)?;
        preparation.reserve_buffer(MaterialUniform::DESC, mats)?;
        preparation.add_requirements(
            GraphRequirements {
                resources: resources
                    .checked_add(count(max, 2)?)
                    .and_then(|n| n.checked_add(surface_imports))
                    .ok_or_else(overflow)?,
                passes: mats,
                accesses: count(draws, bindings)?
                    .checked_add(mats)
                    .ok_or_else(overflow)?,
                bindings: count(mats, 2 * bindings)?,
                raster_constant_words: count(draws, 32)?,
                upload_bytes: count(mats, crate::material::MATERIAL_BYTES)?,
                name_bytes: count(resources, 40)?
                    .checked_add(count(max, 25)?)
                    .and_then(|n| {
                        n.checked_add(
                            limits
                                .max_lightmapped_draws
                                .checked_mul("mesh UVmaterial texture".len())?,
                        )
                    })
                    .ok_or_else(overflow)?,
                ..Default::default()
            },
            WorkingSet {
                raster: &raster,
                ..Default::default()
            },
        )?;
        Ok(Self {
            batch_instances,
            virtual_shadows,
            resources: None,
            recipe,
            alternatives,
            preparation,
            defaults,
            config,
            limits,
            definitions: definitions.iter().cloned().collect(),
            unlit,
            cache: HashMap::with_capacity(mats),
            materials: Vec::with_capacity(mats),
            opaque: Vec::with_capacity(max),
            transparent: Vec::with_capacity(max),
            rect_casters: Vec::with_capacity(if rect_faces > 0 {
                limits.max_shadow_casters
            } else {
                0
            }),
            casters: std::array::from_fn(|_| Vec::with_capacity(shadow_max)),
            shadow_capsules: Vec::with_capacity(limits.max_indirect_shadow_capsules),
            transforms: Vec::with_capacity(limits.max_transforms),
            transform_indices: HashMap::with_capacity(limits.max_transforms),
            connected: Vec::with_capacity(max),
            classification: classification::Classification::new(max),
            auto_jobs: None,
            timings: None,
            front_to_back,
            opaque_order: Vec::with_capacity(if front_to_back { max } else { 0 }),
            sort_shadows,
            meshlet_shadows,
            shadow_order: Vec::with_capacity(if sort_shadows { max } else { 0 }),
            shadow_draws: Vec::with_capacity(if sort_cascades { max } else { 0 }),
            order: Vec::with_capacity(max),
            forward: ForwardDraws {
                has_unlit: false,
                characters: Vec::with_capacity(limits.max_character_draws),
                opaque: Vec::with_capacity(max),
                blend: Vec::with_capacity(max),
                pbr_blends: 0,
                rect_shadow: (0..rect_faces)
                    .map(|_| Vec::with_capacity(limits.max_shadow_casters))
                    .collect(),
                shadow: std::array::from_fn(|_| Vec::with_capacity(shadow_max)),
            },
        })
    }
    fn select_extent(&mut self, extent: [u32; 2]) -> Result<(), GraphError> {
        if self.config.extent == extent {
            return Ok(());
        }
        let (size, recipe) = self
            .alternatives
            .iter_mut()
            .find(|(e, _)| *e == extent)
            .ok_or_else(|| GraphError::invalid_input("scene size was not prepared"))?;
        std::mem::swap(&mut self.recipe, recipe);
        std::mem::swap(&mut self.config.extent, size);
        if let Some(shadows) = &mut self.virtual_shadows {
            shadows.select_extent(extent);
        }
        Ok(())
    }

    pub fn preparation(&self) -> &Preparation {
        &self.preparation
    }
    pub fn defaults(&self) -> &pbr::PreparedDefaults {
        &self.defaults
    }
    pub fn prepare_view(
        &self,
        input: ViewInput,
        sun: Sun,
        bounds: impl Into<Option<Bounds>>,
        environment: Environment,
    ) -> Result<PreparedView, GraphError> {
        let bounds = bounds.into();
        let input = if self.virtual_shadows.is_some() {
            input.with_inverse()?
        } else {
            input
        };
        let mut prepared = self.recipe.prepare_view(input, sun, bounds, environment)?;
        if self.virtual_shadows.is_some() {
            prepared.virtual_input = bounds
                .zip(self.config.shadows)
                .map(|(bounds, settings)| (input, sun, bounds, settings));
        }
        Ok(prepared)
    }
    pub fn draw_connected_hdr(
        &mut self,
        graph: &mut Graph,
        materials: &Materials,
        frame: GeometryDrawInput<'_>,
    ) -> Result<SceneImages, GraphError> {
        self.classify_connected(materials, &frame)?;
        self.declare_classified(graph, materials, frame, GeometryPipeline::draw_hdr)
    }

    /// Read coherent Deferred material planes and depth before Forward opaque draws.
    pub fn draw_connected_hdr_with_gbuffer(
        &mut self,
        graph: &mut Graph,
        materials: &Materials,
        frame: GeometryDrawInput<'_>,
        consume: impl FnOnce(&mut Graph, GBuffer) -> Result<(), GraphError>,
    ) -> Result<SceneImages, GraphError> {
        if self.recipe.technique() != Technique::Deferred {
            return Err(GraphError::invalid_input(
                "G-buffer access requires Deferred",
            ));
        }
        self.classify_connected(materials, &frame)?;
        self.declare_classified(graph, materials, frame, |recipe, graph, frame| {
            recipe.draw_hdr_with_gbuffer(graph, frame, consume)
        })
    }

    fn classify_connected(
        &mut self,
        materials: &Materials,
        frame: &GeometryDrawInput<'_>,
    ) -> Result<(), GraphError> {
        self.classification.run(
            frame.draws,
            materials,
            frame.view,
            self.config.shadows.is_some() && self.virtual_shadows.is_none(),
            frame.lights,
            true,
        )
    }

    fn declare_classified(
        &mut self,
        graph: &mut Graph,
        materials: &Materials,
        frame: GeometryDrawInput<'_>,
        append: impl FnOnce(
            &mut GeometryPipeline,
            &mut Graph,
            pbr::PbrDrawInput<'_>,
        ) -> Result<SceneImages, GraphError>,
    ) -> Result<SceneImages, GraphError> {
        let GeometryDrawInput {
            virtual_cache,
            view,
            defaults,
            draws,
            lights,
            camera,
            shadow_history,
            scene,
            rect_target,
        } = frame;
        let render_shadow: [bool; pbr::CASCADE_COUNT] = std::array::from_fn(|i| {
            self.config.shadows.is_some()
                && self.virtual_shadows.is_none()
                && shadow_history.is_none_or(|history| !history.is_reused(i))
        });
        let rect_lights = if rect_target.is_some_and(|t| t.reused()) {
            &[]
        } else {
            lights
        };
        self.limits.check_lights(lights)?;
        if let Some(t) = rect_target {
            t.check(lights)?;
        }
        self.rect_casters.clear();
        if let Some(state) = &mut self.virtual_shadows {
            state.clear();
        }
        for list in &mut self.forward.rect_shadow {
            list.clear();
        }
        self.cache.clear();
        self.materials.clear();
        self.opaque.clear();
        self.transparent.clear();
        for casters in &mut self.casters {
            casters.clear();
        }
        self.transforms.clear();
        self.shadow_draws.clear();
        self.shadow_order.clear();
        self.transform_indices.clear();
        self.order.clear();
        self.forward.opaque.clear();
        self.forward.has_unlit = false;
        self.forward.characters.clear();
        self.forward.blend.clear();
        for s in &mut self.forward.shadow {
            s.clear()
        }
        // A pose replaces only the vertex stream. Keep transforms and
        // lightmap bindings in the already connected draw.
        let resolve_mesh = |graph: &mut Graph, index: usize| -> Result<Mesh, GraphError> {
            let mut mesh = draws[index].mesh;
            if let Some(input) = scene
                && let Some(id) = input.objects[index].pose
            {
                mesh.vertices = input
                    .geometry()
                    .streams
                    .pose_stream(graph, id, input.objects[index].mesh)?
                    .vertices;
            }
            Ok(mesh)
        };
        // Visibility remains per object and per cascade. Sorting does not
        // change object indices, motion records, selection or shadow history.
        let record =
            |this: &mut Self, graph: &mut Graph, i: usize, cascades: [bool; pbr::CASCADE_COUNT]| {
                let result = this.classification.results[i];
                let draw = &draws[i];
                let mesh = resolve_mesh(graph, i)?;
                this.record(
                    graph,
                    view,
                    defaults,
                    draw,
                    mesh,
                    materials.get(draw.material)?,
                    (i, scene.map(|s| s.objects[i].mesh)),
                    if this.meshlet_shadows && result.caster {
                        scene.and_then(|s| {
                            let object = &s.objects[i];
                            if object.pose.is_none() && object.index_range.is_none() {
                                s.meshes.shadow_meshlets(object.mesh)
                            } else {
                                None
                            }
                        })
                    } else {
                        None
                    },
                    result.camera,
                    result.bounds,
                    cascades,
                    if result.rectangle { rect_lights } else { &[] },
                    rect_target,
                )
            };
        self.opaque_order.clear();
        for (i, draw) in draws.iter().enumerate() {
            let result = self.classification.results[i];
            let cascades = std::array::from_fn(|i| result.cascades[i] && render_shadow[i]);
            let rect = result.rectangle && !rect_lights.is_empty();
            if !result.camera
                && !cascades.contains(&true)
                && !rect
                && !(self.virtual_shadows.is_some() && result.caster)
            {
                continue;
            }
            if let Some(depth) = result.sort_depth {
                self.order.push((depth, i, cascades));
            } else if self.front_to_back {
                self.opaque_order.push(batching::OpaqueKey::new(
                    view,
                    result.bounds,
                    draw.material,
                    scene.map(|s| s.objects[i].mesh),
                    draw.mesh.first_index,
                    i,
                ));
            } else {
                record(self, graph, i, cascades)?;
            }
        }
        if self.front_to_back {
            let start = self.timings.map(|_| std::time::Instant::now());
            {
                #[cfg(feature = "tracy")]
                let _span = tracy_client::Client::running().map(|client| {
                    client.span(
                        tracy_client::span_location!("renderer.scene.opaque_sort"),
                        0,
                    )
                });
                self.opaque_order.sort_unstable();
            }
            if let (Some(timings), Some(start)) = (&mut self.timings, start) {
                timings.opaque_sort = start.elapsed();
            }
            for pos in 0..self.opaque_order.len() {
                let i = self.opaque_order[pos].index;
                let result = self.classification.results[i];
                let cascades = std::array::from_fn(|i| result.cascades[i] && render_shadow[i]);
                record(self, graph, i, cascades)?;
            }
        }
        {
            #[cfg(feature = "tracy")]
            let _span = tracy_client::Client::running().map(|client| {
                client.span(
                    tracy_client::span_location!("renderer.scene.transparent_sort"),
                    0,
                )
            });
            let start = self.timings.map(|_| std::time::Instant::now());
            self.order
                .sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            if let (Some(timings), Some(start)) = (&mut self.timings, start) {
                timings.transparent_sort = start.elapsed();
            }
        }
        for index in 0..self.order.len() {
            let (_, source, cascades) = self.order[index];
            record(self, graph, source, cascades)?;
        }
        // Classify and observe history in scene order, record camera and
        // receiver draws in camera order, then batch only the sun casters.
        if self.sort_shadows {
            self.shadow_order.sort_unstable();
            if self.virtual_shadows.is_none() {
                for i in 0..self.shadow_order.len() {
                    let slot = self.shadow_order[i].slot;
                    let (command, cascades) = self.shadow_draws[slot];
                    self.push_cascades(command, cascades)?;
                }
            }
        }
        if self.batch_instances {
            let limit = self.limits.max_transforms;
            batching::merge(&mut self.opaque, &mut self.transforms, limit);
            for casters in &mut self.casters {
                batching::merge(casters, &mut self.transforms, limit);
            }
        }
        self.forward.pbr_blends = self.transparent.len();
        let mut frame = pbr::PbrDrawInput::new(
            view,
            &self.materials,
            &self.opaque,
            &self.transparent,
            &self.rect_casters,
            defaults,
        )?;
        frame.world = scene.and_then(|s| s.world);
        frame.post = scene.and_then(|s| s.post);
        frame.fog = scene.and_then(|s| s.fog);
        #[cfg(feature = "vfx")]
        {
            frame.decals = scene.and_then(|s| s.decals);
        }
        if let Some(state) = &mut self.virtual_shadows {
            let (input, sun, bounds, settings) = view
                .virtual_input
                .ok_or_else(|| GraphError::invalid_input("missing virtual shadow view inputs"))?;
            frame.sun_shadows = pbr::SunShadows::Virtual(
                state.append(
                    graph,
                    input,
                    sun,
                    bounds,
                    settings,
                    virtual_cache,
                    self.sort_shadows
                        .then(|| self.shadow_order.iter().map(|k| k.slot)),
                    |graph, depth, requests| {
                        if let Some(fog) = frame.fog {
                            fog.request_pages(graph, depth, requests)?;
                        }
                        Ok(())
                    },
                )?,
            );
        } else if self.config.shadows.is_some() {
            frame.sun_shadows = pbr::SunShadows::Cascades(std::array::from_fn(|i| {
                let casters = self.casters[i].as_slice();
                shadow_history.map_or(
                    pbr::ShadowSource::Render {
                        target: None,
                        casters,
                    },
                    |h| h.source(i, casters),
                )
            }));
        }
        frame.rect_target = rect_target;
        frame.forward_draws = Some(&self.forward);
        frame.transforms = &self.transforms;
        frame.camera_target = camera;
        append(&mut self.recipe, graph, frame.with_lights(lights))
    }
    fn transform_index(&mut self, transform: Transform) -> Result<u32, GraphError> {
        let key = transform.instance_key();
        if let Some(&index) = self.transform_indices.get(&key) {
            return Ok(index);
        }
        if self.transforms.len() >= self.limits.max_transforms {
            return Err(GraphError::capacity_error(
                sashiko_renderer_core::graph::GraphCapacityKind::Draws,
                self.limits.max_transforms,
                Some(self.transforms.len() + 1),
            ));
        }
        let index = self.transforms.len() as u32;
        self.transform_indices.insert(key, index);
        self.transforms.push(transform);
        Ok(index)
    }

    fn push_character(&mut self, draw: CharacterDraw) -> Result<(), GraphError> {
        let queue = &mut self.forward.characters;
        let limit = self.limits.max_character_draws;
        if queue.len() >= limit {
            return Err(GraphError::capacity_error(
                sashiko_renderer_core::graph::GraphCapacityKind::InputRecords("character surfaces"),
                limit,
                Some(queue.len() + 1),
            ));
        }
        queue.push(draw);
        Ok(())
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "record one classified draw and its view visibility"
    )]
    fn record(
        &mut self,
        graph: &mut Graph,
        view: &PreparedView,
        defaults: DefaultViews,
        draw: &Draw,
        mesh: Mesh,
        instance: &MaterialInstance,
        source: (usize, Option<crate::mesh::MeshHandle>),
        meshlets: Option<std::sync::Arc<[crate::mesh::ShadowMeshlet]>>,
        visible: bool,
        bounds: Option<Bounds>,
        cascades: [bool; pbr::CASCADE_COUNT],
        rect_lights: &[LocalLight],
        rect_target: Option<pbr::rect_shadows::Targets<'_>>,
    ) -> Result<(), GraphError> {
        let expected = match instance {
            MaterialInstance::Pbr(_) => pbr::PbrVertex::STRIDE,
            MaterialInstance::Unlit(_) => self.unlit.vertex_stride(),
            MaterialInstance::Custom(m) => m.definition().forward().vertex_stride(),
        };
        if mesh.vertex_stride != expected {
            return Err(GraphError::invalid_input(
                "mesh vertex stride does not match material program",
            ));
        }
        let resolved = self.resolve(graph, defaults, draw.material, instance)?;
        let blend = instance.alpha_mode() == AlphaMode::Blend;
        if let Some(material) = resolved.pbr {
            let geometry = pbr::IndexedDraw {
                vertices: mesh.vertices,
                indices: mesh.indices,
                first_index: mesh.first_index,
                index_count: mesh.index_count,
                material,
            };
            let character = matches!(instance, MaterialInstance::Pbr(surface) if surface.character);
            if character && draw.lightmap.is_some() {
                return Err(GraphError::invalid_input(
                    "character surfaces do not use baked lightmaps",
                ));
            }
            let transform = draw
                .transform
                .or_else(|| character.then_some(Transform::IDENTITY))
                .map(|t| self.transform_index(if character { t.for_character() } else { t }))
                .transpose()?;
            // Skin and eyes retain the ordinary model command for shadow maps.
            // Only the camera-facing command needs per-instance optical inputs.
            let command = if let Some(mut surface) = draw.lightmap {
                if transform.is_some() {
                    surface.transform = transform;
                }
                pbr::Draw::Lightmapped { geometry, surface }
            } else if let Some(index) = transform {
                if visible && character {
                    self.push_character(CharacterDraw {
                        geometry,
                        transform: index,
                        controls: draw.character,
                    })?;
                }
                pbr::Draw::model(geometry, index)
            } else {
                pbr::Draw::WorldSpaceIndexed(geometry)
            };
            if blend {
                if visible {
                    self.transparent.push(command);
                }
            } else {
                if visible && !character {
                    self.opaque.push(command);
                }
                if !rect_lights.is_empty() {
                    if self.rect_casters.len() == self.limits.max_shadow_casters {
                        return Err(GraphError::invalid_input(
                            "rectangle caster capacity exceeded",
                        ));
                    }
                    self.rect_casters.push(command);
                }
                let slot = if let Some(state) = &mut self.virtual_shadows {
                    let slot = state.surface(
                        mesh,
                        draw.transform.unwrap_or(Transform::IDENTITY),
                        self.materials[material],
                        visible,
                        draw.casts_shadow,
                        meshlets,
                    )?;
                    draw.casts_shadow.then_some(slot)
                } else if self.sort_shadows && cascades.contains(&true) {
                    let slot = self.shadow_draws.len();
                    self.shadow_draws.push((command, cascades));
                    Some(slot)
                } else {
                    self.push_cascades(command, cascades)?;
                    None
                };
                if self.sort_shadows
                    && let Some(slot) = slot
                {
                    self.shadow_order.push(batching::ShadowKey::new(
                        view,
                        bounds,
                        draw,
                        instance.alpha_mode() == AlphaMode::Mask,
                        source,
                        slot,
                    ));
                }
            }
            return Ok(());
        }
        let model = draw.transform.unwrap_or(Transform::IDENTITY).columns();
        let clip = product(*view.matrix(), model);
        let command = |program: &ManagedRasterProgram, bindings, parameters| ForwardCommand {
            program: program.clone(),
            draw: RasterDraw {
                secondary_vertices: None,
                vertices: mesh.vertices,
                indices: mesh.indices,
                first_index: mesh.first_index,
                index_count: mesh.index_count,
                instance_count: 1,
                bindings,
                parameters,
            },
        };
        let unlit_shadow = ManagedRasterProgram::depth_only();
        let unlit = self.unlit.clone();
        let (program, shadow) = match instance {
            MaterialInstance::Unlit(_) => (&unlit, Some(&unlit_shadow)),
            MaterialInstance::Custom(p) => (p.definition().forward(), p.definition().shadow()),
            MaterialInstance::Pbr(_) => unreachable!(),
        };
        let constants = |matrix, gain| match instance {
            MaterialInstance::Unlit(p) => RasterParameters::new(
                matrix,
                std::array::from_fn(|k| p.color[k] * draw.tint[k] * if k < 3 { gain } else { 1.0 }),
            )
            .map(Into::into),
            MaterialInstance::Custom(p) => p.constants(matrix),
            MaterialInstance::Pbr(_) => unreachable!(),
        };
        if draw.casts_shadow
            && let (Some(program), Some(matrices)) = (shadow, view.shadow_matrices())
        {
            for (i, matrix) in matrices.iter().enumerate() {
                if !cascades[i] {
                    continue;
                }
                self.check_caster_capacity(i)?;
                self.forward.shadow[i].push(command(
                    program,
                    resolved.shadow,
                    constants(product(*matrix, model), 1.)?,
                ))
            }
        }
        if let Some(program) = shadow {
            for (slot, light) in rect_lights
                .iter()
                .filter_map(LocalLight::shadow_emitter)
                .enumerate()
            {
                if bounds.is_some_and(|b| !pbr::rect_shadows::affects(light, b)) {
                    continue;
                }
                for face in 0..pbr::rect_shadows::FACES {
                    if rect_target.is_some_and(|t| !t.dirty(slot, face)) {
                        continue;
                    }
                    let list =
                        &mut self.forward.rect_shadow[slot * pbr::rect_shadows::FACES + face];
                    if list.len() == self.limits.max_shadow_casters {
                        return Err(GraphError::invalid_input(
                            "rectangle caster capacity exceeded",
                        ));
                    }
                    let matrix = product(pbr::rect_shadows::matrix(light, face), model);
                    list.push(command(program, resolved.shadow, constants(matrix, 1.)?));
                }
            }
        }
        if !visible {
            return Ok(());
        }
        let cmd = command(program, resolved.color, constants(clip, view.pre_exposure)?);
        if blend {
            self.forward.blend.push((self.transparent.len(), cmd))
        } else {
            self.forward.has_unlit |= matches!(instance, MaterialInstance::Unlit(_));
            self.forward.opaque.push(cmd)
        }

        Ok(())
    }
    fn push_cascades(
        &mut self,
        command: pbr::Draw,
        cascades: [bool; pbr::CASCADE_COUNT],
    ) -> Result<(), GraphError> {
        for (i, enabled) in cascades.into_iter().enumerate() {
            if enabled {
                self.check_caster_capacity(i)?;
                self.casters[i].push(command);
            }
        }
        Ok(())
    }

    fn check_caster_capacity(&self, cascade: usize) -> Result<(), GraphError> {
        let required = self.casters[cascade].len() + self.forward.shadow[cascade].len() + 1;
        if required > self.limits.max_shadow_casters {
            return Err(GraphError::capacity_error(
                sashiko_renderer_core::graph::GraphCapacityKind::Draws,
                self.limits.max_shadow_casters,
                Some(required),
            ));
        }
        Ok(())
    }

    fn resolve(
        &mut self,
        graph: &mut Graph,
        defaults: DefaultViews,
        handle: MaterialHandle,
        instance: &MaterialInstance,
    ) -> Result<Resolved, GraphError> {
        if self.cache.len() == self.limits.max_materials && !self.cache.contains_key(&handle) {
            return Err(GraphError::capacity_error(
                sashiko_renderer_core::graph::GraphCapacityKind::Bindings,
                self.limits.max_materials,
                Some(self.cache.len() + 1),
            ));
        }
        let resolved = match self.cache.entry(handle) {
            std::collections::hash_map::Entry::Occupied(slot) => slot.into_mut(),
            std::collections::hash_map::Entry::Vacant(slot) => {
                let mut result = Resolved {
                    pbr: None,
                    color: None,
                    shadow: None,
                };
                match instance {
                    MaterialInstance::Pbr(p) => {
                        result.pbr = Some(self.materials.len());
                        self.materials.push(p.resolve(
                            graph,
                            "material factors",
                            defaults.material_textures(),
                        )?);
                    }
                    MaterialInstance::Custom(p) => {
                        let def = p.definition();
                        if !self.definitions.contains(def) {
                            return Err(GraphError::invalid_input(
                                "material definition was not prepared for this scene",
                            ));
                        }
                        result.color = p.bindings(graph, def.forward())?;
                        if (self.config.shadows.is_some()
                            || self.limits.max_shadowed_rect_lights > 0)
                            && let Some(s) = def.shadow()
                        {
                            result.shadow = p.bindings(graph, s)?
                        }
                    }
                    MaterialInstance::Unlit(_) => {}
                }
                slot.insert(result)
            }
        };
        Ok(*resolved)
    }
}
fn product(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    std::array::from_fn(|col| {
        std::array::from_fn(|row| (0..4).map(|k| a[k][row] * b[col][k]).sum())
    })
}

mod driver;
pub use driver::*;
