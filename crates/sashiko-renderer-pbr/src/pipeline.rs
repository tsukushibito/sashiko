//! Draw mixed materials into one scene-linear HDR view.
use crate::core::{
    capacity::{GraphRequirements, Preparation, WorkingSet},
    graph::{Graph, GraphError, SampleCount},
    program::ManagedRasterProgram,
};
use crate::{
    PipelineResult,
    material::{
        AlphaMode, GraphMaterial, MaterialDefinition, MaterialHandle, MaterialInstance, Materials,
    },
    mesh::Mesh,
    pbr::{
        self, Bounds, DefaultViews, Environment, LocalLight, LocalLights, PreparedView,
        SceneLimits, ShadowSettings, Sun, Transform, ViewInput,
    },
    scene::RenderObject,
    techniques::{
        CameraReceivers, CameraStorage, ForwardDraws, GeometryPipeline, GeometryPrograms,
        PbrConfig, SceneImages, Technique,
    },
    view::{CameraView, ViewId, ViewImages},
};
use std::collections::{HashMap, HashSet};

mod batching;
mod classification;
mod history;
mod input;
pub(crate) mod occlusion;
mod record;
mod scene;
mod scene_renderer;
mod setup;
mod surface_upload;
mod transfer;
mod view;
mod virtual_history;

pub(crate) use classification::material_casts_shadow;
use sashiko_renderer::pipeline as shared;
pub use shared::ViewSubmitError;
pub use shared::{GeometryScene, MaterialBindings, PreparedScene, ViewPipeline, ViewScene};
pub type ViewRenderer = shared::ViewRenderer<PbrScene>;
pub type ViewFrame<'a> = shared::ViewFrame<'a, PbrScene>;
pub type RecordedViews<'a> = shared::RecordedViews<'a, PbrScene>;
pub type CompiledViewFrame<'a> = shared::CompiledViewFrame<'a, PbrScene>;
pub type FrameScene<'a> = shared::FrameScene<'a, PbrScene>;
pub use input::{Draw, GeometryDrawInput};
pub use scene::{
    BakedLightingInput, EnvironmentMaps, PbrScene, ProbeLighting, ReflectionProbeInput,
    ResidentBakedLighting, SceneInput, SceneJobs,
};
pub use scene_renderer::{CompiledSceneFrame, RetiredViewError, SceneFrame, SceneRenderer};
pub use setup::*;
pub use shared::PipelineId;
pub use surface_upload::SurfaceUpload;
pub use transfer::TransferQueue;
pub use view::{StandardViewOutput, StandardViewState, StandardViewTimings};

use record::Resolved;

type InstanceKey = ([[u32; 4]; 3], [u32; 2]);

#[derive(Clone, Copy)]
struct StandardJobPolicy {
    updating_shadows: bool,
}

impl StandardJobPolicy {
    // Below this candidate count the complete-frame comparisons change sign
    // across adjacent scene sizes, even for homogeneous opaque draws.
    const MIN_OBJECTS: usize = 50_000;
}

/// Settings for the standard scene-linear HDR view.
#[derive(Clone, Debug)]
pub struct StandardConfig {
    /// Technique to prepare with GeometryPrograms::Standard, including windowed views.
    /// Supplying explicit geometry programs overrides this choice.
    pub technique: Technique,
    pub shader_assets: crate::passes::pbr::PbrShaderAssets,
    /// Apply FXAA during the frame API's final SDR transfer.
    pub fxaa: bool,
    /// Display processing. Windows default to automatic exposure, headless views to reference output.
    pub display: Option<crate::passes::output::CameraDisplay>,
    pub extent: [u32; 2],
    pub clear_color: [f32; 4],
    /// Virtual sun requires PBR casters. Use cascades for Unlit or custom shadow programs.
    pub shadows: pbr::DirectionalShadows<Box<crate::passes::virtual_shadow::VirtualShadowPrograms>>,
    /// Prime camera depth for standard opaque and alpha-tested surfaces,
    /// including unlit, lightmapped, skin and eye materials in Forward/Forward+.
    pub depth_prepass: bool,
    /// Cull individual opaque and masked PBR instances against previous
    /// and current camera depth. Requires the native 1x Forward+ prepass.
    pub two_pass_occlusion: bool,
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

impl pbr::DirectionalShadows<Box<crate::passes::virtual_shadow::VirtualShadowPrograms>> {
    /// Bundle the virtual sun programs with their projection and page policy.
    pub fn virtual_map(
        settings: ShadowSettings,
        programs: crate::passes::virtual_shadow::VirtualShadowPrograms,
    ) -> Self {
        Self::Virtual {
            settings,
            programs: Box::new(programs),
        }
    }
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
            technique: Technique::default(),
            shader_assets: Default::default(),
            display: None,
            fxaa: false,
            extent,
            clear_color: [0., 0., 0., 1.],
            shadows: pbr::DirectionalShadows::Disabled,
            depth_prepass: true,
            two_pass_occlusion: false,
            batch_instances: true,
            front_to_back: true,
            shadow_front_to_back: false,
            samples: SampleCount::X1,
        }
    }
}

struct VirtualLighting {
    receivers: CameraReceivers,
    pages: crate::passes::virtual_shadow::SceneShadows,
}

/// Prepared drawing techniques and bounded per-view scratch.
pub struct StandardPipeline {
    occlusion: Option<Box<occlusion::Workspace>>,
    batch_instances: bool,
    virtual_shadows: Option<VirtualLighting>,
    resources: Option<pbr::DefaultResources>,
    recipe: GeometryPipeline,
    alternatives: Vec<([u32; 2], GeometryPipeline)>,
    per_view: Preparation,
    preparation: Preparation,
    defaults: pbr::PreparedDefaults,
    config: PbrConfig,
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
    explicit_scene_jobs: bool,
    timings: Option<StandardViewTimings>,
    front_to_back: bool,
    sort_shadows: bool,
    meshlet_shadows: bool,
    shadow_order: Vec<batching::ShadowKey>,
    shadow_draws: Vec<(pbr::Draw, [bool; pbr::CASCADE_COUNT])>,
    order: record::DrawOrder,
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
                "custom materials support single-sample indexed draws only",
            ));
        }
        let programs = match programs {
            GeometryPrograms::Standard => config
                .shader_assets
                .geometry_programs(config.technique, limits.max_local_lights > 0)?,
            explicit => explicit,
        };
        let (shadows, shadow_programs) = config.shadows.split();
        if limits.max_character_draws != 0 && shadow_programs.is_some() {
            return Err(GraphError::invalid_input(
                "character surfaces require cascaded or disabled sun shadows",
            ));
        }
        let batch_instances = config.batch_instances;
        let front_to_back = config.front_to_back;
        let sort_shadows = config.shadow_front_to_back && shadows.enabled();
        let sort_cascades = sort_shadows && shadow_programs.is_none();
        let meshlet_shadows = shadow_programs.as_ref().is_some_and(|v| v.has_meshlets());
        let mut shader_assets = config.shader_assets;
        if config.two_pass_occlusion
            && (!matches!(programs, GeometryPrograms::ForwardPlus(_))
                || !config.depth_prepass
                || config.samples != SampleCount::X1)
        {
            return Err(GraphError::invalid_input(
                "two-pass occlusion requires Forward+ with a single-sample depth prepass",
            ));
        }
        shader_assets.two_pass_occlusion = config.two_pass_occlusion;
        let mut config = PbrConfig {
            shader_assets,
            extent: config.extent,
            clear_color: config.clear_color,
            shadows,
            depth_prepass: config.depth_prepass
                && !matches!(programs, GeometryPrograms::VisibilityBuffer(_)),
            samples: config.samples,
            camera_storage: CameraStorage::Transient,
            output: None,
        };
        config.shader_assets.dedicated_meadow_receivers = shadow_programs.is_some()
            && config.shader_assets.meadow
            && !CameraReceivers::can_share(&config);
        // This mixed pipeline always supplies SunShadows::Virtual when it
        // owns a VSM atlas. Its receivers and casters have separate budgets.
        // Leave the direct recipe's sun lighting enabled, but don't reserve
        // four additional caster lists for cascades it can never record.
        let cascades = shadows.cascades().is_some();
        let mut geometry_limits = limits;
        if !cascades && limits.max_shadowed_rect_lights == 0 {
            geometry_limits.max_shadow_casters = 0;
        }
        let alternatives = extra
            .iter()
            .map(|&extent| {
                let variant = PbrConfig {
                    extent,
                    ..config.clone()
                };
                Ok((
                    extent,
                    GeometryPipeline::new(programs.clone(), variant, geometry_limits)?,
                ))
            })
            .collect::<Result<Vec<_>, GraphError>>()?;
        let recipe = GeometryPipeline::new(programs, config.clone(), geometry_limits)?;
        let mut preparation = Preparation::new(limits.frames_in_flight);
        let choices = std::iter::once(recipe.preparation())
            .chain(alternatives.iter().map(|(_, r)| r.preparation()))
            .collect::<Vec<_>>();
        preparation.add_alternatives(&choices)?;
        let occlusion = if config.shader_assets.two_pass_occlusion {
            let extent = extra
                .iter()
                .fold(config.extent, |[w, h], &[x, y]| [w.max(x), h.max(y)]);
            let work = occlusion::Workspace::new(&config.shader_assets, limits, extent)?;
            preparation.add_requirements(
                work.preparation.graph_requirements(),
                work.preparation.working_set(),
            )?;
            Some(Box::new(work))
        } else {
            None
        };
        let virtual_shadows = shadow_programs
            .map(|programs| {
                let programs = programs.with_materials(&config.shader_assets)?;
                let receivers = CameraReceivers::prepare(
                    &mut preparation,
                    &config,
                    extra,
                    limits.max_draws,
                    batch_instances,
                    &programs,
                )?;
                let pages = crate::passes::virtual_shadow::SceneShadows::prepare(
                    &mut preparation,
                    limits,
                    programs,
                )?;
                Ok::<_, GraphError>(VirtualLighting { receivers, pages })
            })
            .transpose()?;
        let unlit = if config.depth_prepass {
            ManagedRasterProgram::mesh_hdr_prepassed()
        } else {
            ManagedRasterProgram::mesh_hdr()
        };
        let mut raster = vec![crate::core::program::RasterPipelineRequest {
            binding_sets: None,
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
            raster.push(crate::core::program::RasterPipelineRequest {
                binding_sets: None,
                program: depth,
                sample_count: config.samples,
            });
        }
        if (cascades || limits.max_shadowed_rect_lights > 0)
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
        let shadow_max = if cascades {
            limits.max_shadow_casters
        } else {
            0
        };
        let overflow = || GraphError::invalid_input("mixed scene capacity overflow");
        let draws = shadow_max
            .checked_mul(pbr::CASCADE_COUNT)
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
        // A resident argument buffer plus imported resources. CompiledPrograms
        // reserves the variable graph maps. Typed surfaces need up to four views.
        let resources = count(mats, 1 + (2 * bindings).max(4))?;
        // Distinct static meshes and pages can require two more imports per
        // placement. Shared imports are deduplicated by the graph.
        let surface_imports = count(limits.max_lightmapped_draws, 2)?;
        preparation.add_requirements(
            GraphRequirements {
                resources: resources
                    .checked_add(count(max, 2)?)
                    .and_then(|n| n.checked_add(surface_imports))
                    .ok_or_else(overflow)?,
                initial_ranges: resources,
                passes: mats,
                accesses: count(draws, bindings)?
                    .checked_add(mats)
                    .ok_or_else(overflow)?,
                bindings: count(mats, 2 * bindings)?,
                raster_constant_words: count(draws, 32)?,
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
        // Include all render sizes, occlusion, the virtual atlas and its
        // owners for each concurrent camera. Only default assets are shared.
        let per_view = preparation;
        let mut preparation = Preparation::new(limits.frames_in_flight);
        preparation.add_alternatives(&[&per_view])?;
        let defaults = config.defaults().prepare(&mut preparation)?;
        Ok(Self {
            per_view,
            occlusion,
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
            explicit_scene_jobs: false,
            timings: None,
            front_to_back,
            sort_shadows,
            meshlet_shadows,
            shadow_order: Vec::with_capacity(if sort_shadows { max } else { 0 }),
            shadow_draws: Vec::with_capacity(if sort_cascades { max } else { 0 }),
            order: record::DrawOrder::new(max, front_to_back),
            forward: ForwardDraws::new(limits, shadow_max, rect_faces),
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
        self.recipe.prepare_view(input, sun, bounds, environment)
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

    fn classify_connected(
        &mut self,
        materials: &Materials,
        frame: &GeometryDrawInput<'_>,
    ) -> Result<(), GraphError> {
        self.classification.run(
            frame.draws,
            materials,
            frame.view,
            self.config.shadows.cascades().is_some(),
            frame.lights,
            true,
        )
    }
}
