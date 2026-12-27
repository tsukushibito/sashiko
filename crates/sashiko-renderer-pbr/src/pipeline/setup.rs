//! Scene-derived preparation at an explicit engine startup or change boundary.
use super::*;
use crate::core::{
    capacity::{GraphRequirements, Preparation, ResourceClass, WorkingSet},
    graph::{GraphError, GraphPool, ImageDesc},
    runtime::{FrameId, Runtime, RuntimeConfig, RuntimeLimits},
};
use crate::scene::ObjectLighting;
use crate::{
    RenderScale,
    material::{
        MaterialCheckpoint, MaterialHandle, MaterialInstance, MaterialReservations, Materials,
    },
    mesh::{MeshCheckpoint, MeshHandle, Meshes},
    passes::{
        output::{DisplayPrograms, FilmProgram, OutputPrograms},
        picking::{PickPass, PickPrograms},
    },
    scene::IndirectShadowSource,
};
use std::{
    borrow::{BorrowMut, Cow},
    collections::BTreeSet,
    num::NonZeroUsize,
    time::Duration,
};

mod build;
pub use build::RendererBuild;
mod candidate;
#[cfg(test)]
mod tests;
pub(crate) use candidate::AssetTarget;
pub(super) use candidate::Transfers;
pub use candidate::{AssetCandidate, AssetPreparation, RetireAssets, UploadBudget};

/// Programs and scale choices collected during setup for standard frame composition.
#[derive(Clone, Default)]
pub(crate) struct FramePrograms {
    pub(crate) render_scale: RenderScale,
    pub(crate) scale_options: Vec<RenderScale>,
    #[cfg(feature = "vfx")]
    pub(crate) vfx: Option<crate::vfx::VfxPrograms>,
    pub(crate) post: Option<crate::passes::post::PostProcessPrograms>,
    pub(crate) world: Option<crate::world::WorldPrograms>,
    pub(crate) meadow: Option<crate::meadow::Programs>,
    pub(crate) temporal: Option<crate::passes::temporal::TemporalPrograms>,
    pub(crate) water: Option<crate::passes::water::WaterPrograms>,
    pub(crate) froxel: Option<crate::passes::froxel::FroxelPrograms>,
    pub(crate) pbr: Option<crate::passes::pbr::PbrShaderAssets>,
    pub(crate) canvas: crate::canvas::FrameCanvas,
    pub(crate) film: Option<FilmProgram>,
    pub(crate) display: Option<DisplayPrograms>,
    pub(crate) output: Option<OutputPrograms>,
}

/// Registries remain engine-owned and are borrowed exclusively only during setup.
pub struct SceneAssets<'a> {
    pub(crate) meshes: &'a mut Meshes,
    pub(crate) materials: &'a mut Materials,
    pub(crate) objects: Cow<'a, [RenderObject]>,
    pub(crate) draws: usize,
    pub(crate) preloaded_pairs: usize,
    pub(crate) streaming_slots: usize,
    instances: usize,
    camera_only: usize,
    shadow_only: usize,
    repeated: bool,
    pub(crate) extra_meshes: Cow<'a, [MeshHandle]>,
    pub(crate) extra_materials: Cow<'a, [MaterialHandle]>,
    pub(crate) lights: LocalLights<'a>,
    /// Packed Blender 4.5 AgX Base sRGB, supplied when that display curve is selected.
    pub agx_lut: Option<&'a [u8]>,
    pub(crate) frame_programs: FramePrograms,
}
impl<'a> SceneAssets<'a> {
    fn material_handles(&self) -> impl Iterator<Item = MaterialHandle> + '_ {
        self.objects
            .iter()
            .map(|o| o.material)
            .chain(self.extra_materials.iter().copied())
    }

    pub(crate) fn templates(&self) -> Result<Vec<sashiko_material::MaterialTemplate>, GraphError> {
        let mut seen = HashSet::new();
        let mut templates = Vec::new();
        for handle in self.material_handles() {
            if let MaterialInstance::Pbr(p) = self.materials.get(handle)?
                && let Some(t) = p.template()
                && seen.insert(crate::material::RasterMaterialKey::from(t))
            {
                templates.push(t.clone());
            }
        }
        Ok(templates)
    }

    pub fn new(
        meshes: &'a mut Meshes,
        materials: &'a mut Materials,
        objects: &'a [RenderObject],
    ) -> Self {
        Self {
            meshes,
            materials,
            objects: objects.into(),
            draws: objects.len(),
            preloaded_pairs: 0,
            streaming_slots: 0,
            instances: 0,
            camera_only: 0,
            shadow_only: 0,
            repeated: false,
            extra_meshes: Cow::Borrowed(&[]),
            extra_materials: Cow::Borrowed(&[]),
            lights: LocalLights::default(),
            agx_lut: None,
            frame_programs: Default::default(),
        }
    }
    /// Additional direct PBR instances of registered pairs. Include a transform
    /// and shadow caster for each without reserving more material registrations.
    /// Lightmaps and indirect shadow capsules require their own model entries.
    pub fn reserve_pbr_instances(&mut self, count: usize) {
        self.reserve_pbr_instances_by_pass(count, count, count);
    }

    /// Like [Self::reserve_pbr_instances], for copies of registered rigid
    /// mesh/material pairs using the whole mesh. A visibility-buffer view can
    /// share one shading dispatch per pair and transform page across copies.
    /// Use the unrestricted reservation for independent ranges or poses.
    pub fn reserve_repeated_pbr_instances(&mut self, count: usize) {
        self.reserve_pbr_instances(count);
        self.repeated = true;
    }

    /// Reserve the overall number of extra direct PBR draws, including
    /// independent ranges, and the maximum number participating in each
    /// pass. A draw used by both passes counts in both limits, but only
    /// once towards the total. Registered materials are separate.
    pub fn reserve_pbr_instances_by_pass(&mut self, count: usize, camera: usize, casters: usize) {
        self.instances = count;
        self.camera_only = count.saturating_sub(casters);
        self.shadow_only = count.saturating_sub(camera);
        self.repeated = false;
    }

    /// Reserve additional draw and material registrations for streamed replacements.
    pub fn reserve_streaming_slots(&mut self, count: usize) {
        self.streaming_slots = count;
    }

    pub(crate) fn instance_count(&self, count: usize) -> PipelineResult<usize> {
        count
            .checked_add(self.instances)
            // Even a single standalone plot needs full transform pages.
            .and_then(|n| {
                n.checked_add(if self.frame_programs.meadow.is_some() {
                    crate::meadow::PAGES
                } else {
                    0
                })
            })
            .ok_or_else(|| "instance count overflow".into())
    }

    // Only VSM owns a separate pose per caster. Keep the shared transform
    // table intact if another sun path or rectangle faces also consume it.
    pub(crate) fn transform_count(&self, base: usize, vsm_only: bool) -> PipelineResult<usize> {
        let n = self.instance_count(base)?;
        Ok(if vsm_only { n - self.shadow_only } else { n })
    }

    pub(crate) fn caster_count(&self, base: usize) -> PipelineResult<usize> {
        Ok(self.instance_count(base)? - self.camera_only)
    }

    pub(crate) fn reserve_poses(&self, preparation: &mut Preparation) -> Result<(), GraphError> {
        self.meshes.reserve_poses(
            preparation,
            self.objects
                .iter()
                .filter_map(|o| o.pose.map(|pose| (o.mesh, pose))),
        )
    }

    pub(crate) fn shadow_count(&self) -> Result<usize, GraphError> {
        self.objects
            .iter()
            .filter_map(RenderObject::shadow_source)
            .try_fold(0usize, |count, (mesh, _)| {
                count
                    .checked_add(self.meshes.shadow_count(mesh)?)
                    .ok_or_else(|| GraphError::invalid_input("indirect shadow count overflow"))
            })
    }
    /// Include every possible LOD, reserving draws for the largest single LOD.
    pub fn add_model(&mut self, model: &crate::model::ModelInstance) {
        self.objects.to_mut().extend(model.asset_draws());
        self.draws += model.max_parts();
    }
    pub fn add_object(&mut self, object: RenderObject) {
        self.objects.to_mut().push(object);
        self.draws += 1;
    }
    /// Pre-register an alternate pairing for an existing draw slot.
    pub fn preload_pair(&mut self, mesh: MeshHandle, material: MaterialHandle) {
        let mut pair = RenderObject::new(mesh, material);
        pair.casts_shadow = false;
        pair.surface.indirect_shadow_source = IndirectShadowSource::Disabled;
        self.objects.to_mut().push(pair);
        self.preloaded_pairs += 1;
    }
    pub fn preload_mesh(&mut self, mesh: MeshHandle) {
        self.extra_meshes.to_mut().push(mesh);
    }
    pub fn preload_material(&mut self, material: MaterialHandle) {
        self.extra_materials.to_mut().push(material);
    }
    pub fn with_lights(mut self, lights: &'a [LocalLight]) -> Self {
        self.lights = LocalLights::new(lights);
        self
    }

    /// Reserve the streaming grass kernels and indirect instance pages.
    pub fn with_meadow_programs(mut self, programs: crate::meadow::Programs) -> Self {
        self.frame_programs.meadow = Some(programs);
        self
    }

    /// Reserve a resident vegetation page and material/LOD indirect bins.
    pub fn with_world_programs(mut self, programs: crate::world::WorldPrograms) -> Self {
        self.frame_programs.world = Some(programs);
        self
    }

    /// Prepare compute, indirect draws and reserved world / overlay capacity.
    #[cfg(feature = "vfx")]
    pub fn with_vfx_programs(mut self, programs: crate::vfx::VfxPrograms) -> Self {
        self.frame_programs.vfx = Some(programs);
        self
    }

    /// Prepare camera effects selected by the application.
    pub fn with_post_programs(
        mut self,
        programs: crate::passes::post::PostProcessPrograms,
    ) -> Self {
        self.frame_programs.post = Some(programs);
        self
    }
    /// Set the 3D raster scale for Frame rendering and future output resizes.
    /// Temporal resolve reconstructs at display size when present. Spatial
    /// scaling uses the Canvas image program.
    pub fn with_render_scale(mut self, scale: RenderScale) -> Self {
        self.frame_programs.render_scale = scale;
        self
    }
    /// Also prepare these internal resolutions. Select any of them, or
    /// the initial scale, between frames with [crate::Renderer::set_render_scale].
    /// Each distinct raster size requires its own transient image classes.
    pub fn with_render_scale_options(mut self, options: &[RenderScale]) -> Self {
        self.frame_programs.scale_options = options.to_vec();
        self
    }

    /// Prepare a late, depth-writing water layer. Its bed is ordinary opaque
    /// geometry and its lighting comes from this view's froxel sky and VSM.
    pub fn with_water_programs(mut self, programs: crate::passes::water::WaterPrograms) -> Self {
        self.frame_programs.water = Some(programs);
        self
    }

    /// Enable volumetric fog on a perspective view with single-sample depth.
    /// Its history is independent of temporal antialiasing. Standard BLEND
    /// materials load fog variants from the PBR shader library. Enable
    /// `VfxPrograms::with_froxel` when using world effects.
    #[must_use]
    pub fn with_froxel_programs(mut self, programs: crate::passes::froxel::FroxelPrograms) -> Self {
        self.frame_programs.froxel = Some(programs);
        self
    }

    /// Enable atmospheric composition with optional temporal reconstruction
    /// for perspective views with single-sample depth.
    pub fn with_temporal_programs(
        mut self,
        programs: crate::passes::temporal::TemporalPrograms,
    ) -> Self {
        self.frame_programs.temporal = Some(programs);
        self
    }

    /// Supply Canvas fragments for the overlays and scaling used by the frame renderer.
    pub fn with_frame_canvas(mut self, canvas: crate::canvas::FrameCanvas) -> Self {
        self.frame_programs.canvas = canvas;
        self
    }
    /// Supply metering, adaptation and the selected camera display curve.
    pub fn with_display_programs(mut self, programs: DisplayPrograms) -> Self {
        self.frame_programs.display = Some(programs);
        self
    }

    /// Supply the frame API with the PBR stages for this backend.
    pub fn with_pbr_shaders(mut self, shaders: crate::passes::pbr::PbrShaderAssets) -> Self {
        self.frame_programs.pbr = Some(shaders);
        self
    }
    /// Supply the SDR transfer for this frame destination.
    pub fn with_output_programs(mut self, programs: OutputPrograms) -> Self {
        self.frame_programs.output = Some(programs);
        self
    }

    /// Supply the composite used when drawing a sky or a physical film.
    pub fn with_film_program(mut self, program: FilmProgram) -> Self {
        self.frame_programs.film = Some(program);
        self
    }
    /// Borrow the same working set for a retryable preparation attempt.
    pub fn reborrow(&mut self) -> SceneAssets<'_> {
        SceneAssets {
            meshes: self.meshes,
            materials: self.materials,
            objects: self.objects.as_ref().into(),
            draws: self.draws,
            preloaded_pairs: self.preloaded_pairs,
            streaming_slots: self.streaming_slots,
            instances: self.instances,
            camera_only: self.camera_only,
            shadow_only: self.shadow_only,
            repeated: self.repeated,
            extra_meshes: Cow::Borrowed(&self.extra_meshes),
            extra_materials: Cow::Borrowed(&self.extra_materials),
            lights: self.lights,
            agx_lut: self.agx_lut,
            frame_programs: self.frame_programs.clone(),
        }
    }
}

type Register = Box<
    dyn FnOnce(
        &mut ViewRenderer,
        [u32; 2],
        NonZeroUsize,
        Option<OutputPrograms>,
        &mut Preparation,
        SceneLimits,
        &[MaterialDefinition],
        &[sashiko_material::MaterialTemplate],
    ) -> PipelineResult<PipelineId>,
>;

/// Cameras sharing one pipeline instance, extent and output configuration.
pub struct CameraGroup {
    virtual_sun: bool,
    argument_sizes: Vec<usize>,
    cameras: Vec<CameraView>,
    register: Register,
    pub output: Option<OutputPrograms>,
}
impl CameraGroup {
    pub fn standard(
        camera: CameraView,
        programs: GeometryPrograms,
        config: StandardConfig,
    ) -> Self {
        Self::standard_with_extents(camera, programs, config, Vec::new())
    }
    pub(crate) fn standard_with_extents(
        camera: CameraView,
        programs: GeometryPrograms,
        config: StandardConfig,
        extra: Vec<[u32; 2]>,
    ) -> Self {
        let virtual_sun = config.virtual_shadows.is_some() && config.shadows.is_some();
        let argument_sizes = config.shader_assets.material_argument_sizes().to_vec();
        let mut group = Self::custom(camera, move |_, limits, definitions, templates| {
            let mut config = config;
            config.shader_assets.register_templates(templates)?;
            Ok(StandardPipeline::with_extents(
                programs,
                config,
                limits,
                definitions,
                &extra,
            )?)
        });
        group.virtual_sun = virtual_sun;
        group.argument_sizes = argument_sizes;
        group
    }

    /// Factory receives the dimensions, scene limits, custom definitions
    /// and unique PBR templates, including preloaded material LODs.
    pub fn custom<P: ViewPipeline<Scene = crate::pipeline::PbrScene> + 'static>(
        camera: CameraView,
        make: impl FnOnce(
            [u32; 2],
            SceneLimits,
            &[MaterialDefinition],
            &[sashiko_material::MaterialTemplate],
        ) -> PipelineResult<P>
        + 'static,
    ) -> Self {
        Self {
            virtual_sun: false,
            argument_sizes: Vec::new(),
            cameras: vec![camera],
            output: None,
            register: Box::new(
                move |renderer,
                      extent,
                      count,
                      output,
                      preparation,
                      limits,
                      definitions,
                      templates| {
                    Ok(renderer.prepare_pipeline(
                        make(extent, limits, definitions, templates)?,
                        extent,
                        count,
                        output,
                        preparation,
                    )?)
                },
            ),
        }
    }
    pub fn add_view(&mut self, camera: CameraView) -> Result<(), GraphError> {
        if camera.extent != self.cameras[0].extent {
            return Err(GraphError::invalid_input(
                "camera extent differs from its group",
            ));
        }
        self.cameras.push(camera);
        Ok(())
    }
}

/// Cold configuration shared by blocking and incremental startup.
pub struct RendererSetup {
    groups: Vec<CameraGroup>,
    pub frames_in_flight: NonZeroUsize,
    /// Capacity for additional independent draws, materials, casters and model transforms.
    pub additional_objects: usize,
    /// Extra local lights with no dedicated shadow atlas reservation.
    pub additional_lights: usize,
    /// Extra lights with dedicated shadow atlas space. Also reserves their light records.
    pub additional_shadowed_rect_lights: usize,
    /// Maximum shared geometry bytes per startup submission, rounded down to four bytes.
    pub mesh_upload_bytes: u64,
}
impl RendererSetup {
    /// One standard Forward+ camera with scene-linear HDR and optional display output.
    pub fn standard(camera: CameraView, shaders: crate::passes::pbr::PbrShaderAssets) -> Self {
        Self::new(CameraGroup::standard(
            camera,
            GeometryPrograms::Standard,
            StandardConfig::new(camera.extent).with_shader_assets(shaders),
        ))
    }
    pub fn new(group: CameraGroup) -> Self {
        Self {
            groups: vec![group],
            frames_in_flight: NonZeroUsize::MIN,
            additional_objects: 0,
            additional_lights: 0,
            additional_shadowed_rect_lights: 0,
            mesh_upload_bytes: 1024 * 1024,
        }
    }
    pub fn add_group(&mut self, group: CameraGroup) {
        self.groups.push(group);
    }

    pub fn prepare(self, assets: SceneAssets<'_>) -> PipelineResult<PreparedSetup<'_>> {
        if self.mesh_upload_bytes < 4 {
            return Err("mesh upload budget must fit a four-byte element".into());
        }
        let mut meshes = Vec::new();
        let mut seen = HashSet::new();
        let mut materials = BTreeSet::new();
        let mut seen_definitions = HashSet::new();
        let mut seen_templates = HashSet::new();
        let mut templates = Vec::new();
        let mut definitions = Vec::new();
        let mut pbr_objects = 0;
        let mut characters = 0usize;
        let mut mapped = 0usize;
        let mut has_surface_mesh = false;
        let mut casters = assets.preloaded_pairs;
        let mut uniforms = MaterialReservations::default();
        let mut mesh_bytes = 0u64;
        let virtual_sun = self.groups.iter().any(|g| g.virtual_sun);
        for object in assets.objects.iter() {
            let geometry = assets.meshes.geometry(object.mesh)?;
            if let Some(range) = object.index_range
                && range.indices().end > assets.meshes.source_index_count(object.mesh)?
            {
                return Err("submesh exceeds the staged index buffer".into());
            }
            let instance = assets.materials.get(object.material)?;
            if let MaterialInstance::Pbr(material) = instance {
                pbr_objects += 1;
                if material.is_character() {
                    if virtual_sun || object.placement().is_some() {
                        return Err("character materials require dynamic lighting and cascaded or disabled sun shadows".into());
                    }
                    characters += 1;
                }
                if object.placement().is_some() {
                    if geometry.secondary_byte_len() == 0 {
                        return Err("static placement requires a mesh with lightmap UVs".into());
                    }
                    mapped += 1;
                }
            }
            if object.casts_shadow {
                if virtual_sun {
                    super::classification::material_casts_shadow(instance, true)?;
                }
                casters += 1;
            }
        }
        for mesh in assets
            .objects
            .iter()
            .map(|o| o.mesh)
            .chain(assets.extra_meshes.iter().copied())
        {
            let geometry = assets.meshes.geometry(mesh)?;
            if seen.insert(mesh) {
                has_surface_mesh |= geometry.secondary_byte_len() > 0;
                meshes.push(mesh);
                mesh_bytes = mesh_bytes
                    .checked_add(geometry.byte_len())
                    .ok_or("geometry size overflow")?;
            }
        }
        for material in assets.material_handles() {
            let instance = assets.materials.get(material)?;
            if materials.insert(material) {
                match instance {
                    MaterialInstance::Pbr(p) => {
                        uniforms.include(p)?;
                        if let Some(t) = p.template()
                            && seen_templates.insert(crate::material::RasterMaterialKey::from(t))
                        {
                            templates.push(t.clone());
                        }
                    }
                    MaterialInstance::Custom(m)
                        if seen_definitions.insert(m.definition().clone()) =>
                    {
                        definitions.push(m.definition().clone());
                    }
                    _ => {}
                }
            }
        }
        let room = |count: usize| {
            count
                .checked_add(self.additional_objects)
                .ok_or("scene capacity overflow")
        };
        let instances =
            |count: usize| -> PipelineResult<usize> { Ok(room(assets.instance_count(count)?)?) };
        let separate = self.groups.iter().all(|g| g.virtual_sun)
            && assets.lights.shadowed_rect_count() == 0
            && self.additional_shadowed_rect_lights == 0;
        let max_transforms =
            room(assets.transform_count(pbr_objects.min(assets.draws), separate)?)?;
        let max_visibility_groups = if assets.repeated {
            // Count the original draws (including independent charts and
            // streamed replacements) separately. Copies may also use a
            // world-space draw without binding a transform page.
            let pairs = assets
                .objects
                .iter()
                .map(|o| (o.mesh, o.material))
                .collect::<HashSet<_>>()
                .len();
            let pages = max_transforms.div_ceil(crate::pbr::instances::PAGE_RECORDS as usize);
            let copies = pairs.saturating_mul(1 + pages).min(assets.instances);
            NonZeroUsize::new(room(assets.draws)?.saturating_add(copies))
        } else {
            None
        };
        let limits = SceneLimits {
            max_visibility_groups,
            max_character_draws: if characters == 0 {
                0
            } else {
                instances(characters.min(assets.draws))?
            },
            max_indirect_shadow_capsules: assets.shadow_count()?,
            max_lightmapped_draws: if has_surface_mesh {
                room(mapped.min(assets.draws))?
            } else {
                0
            },
            frames_in_flight: self.frames_in_flight,
            max_draws: instances(assets.draws)?,
            max_materials: room(materials.len())?,
            max_transforms,
            max_shadow_casters: room(assets.caster_count(casters.min(assets.draws))?)?,
            max_shadowed_rect_lights: assets
                .lights
                .shadowed_rect_count()
                .checked_add(self.additional_shadowed_rect_lights)
                .ok_or("shadow light capacity overflow")?,
            max_local_lights: assets
                .lights
                .as_slice()
                .len()
                .checked_add(self.additional_lights)
                .and_then(|n| n.checked_add(self.additional_shadowed_rect_lights))
                .ok_or("light capacity overflow")?,
        };
        let mut preparation = Preparation::new(self.frames_in_flight);
        // A lightmapped draw can introduce both a page and its compact lookup image.
        preparation.add_graph_requirements(GraphRequirements::imports(
            "material texture",
            limits
                .max_lightmapped_draws
                .checked_mul(2)
                .ok_or("lightmap import capacity overflow")?,
            1,
        )?)?;
        for &material in &materials {
            assets
                .materials
                .get(material)?
                .visit_samplers(|sampler| preparation.reserve_sampler(sampler));
        }
        let mut driver = ViewRenderer::new();
        let mut groups = Vec::new();
        let mut extra_sizes = BTreeSet::new();
        if self.additional_objects != 0 {
            // Extra objects can also carry typed leaf, terrain or character resources.
            extra_sizes.insert(crate::material::SPECIAL_ARGUMENT_BYTES);
            for t in &templates {
                extra_sizes.insert(
                    crate::material::ArgumentLayout::for_template(
                        t,
                        crate::material::MaterialProjection::Surface,
                    )?
                    .bytes,
                );
            }
        }
        for group in self.groups {
            if self.additional_objects != 0 {
                extra_sizes.extend(group.argument_sizes);
            }
            let id = (group.register)(
                &mut driver,
                group.cameras[0].extent,
                NonZeroUsize::new(group.cameras.len()).expect("group has a camera"),
                group.output,
                &mut preparation,
                limits,
                &definitions,
                &templates,
            )?;
            for camera in &group.cameras {
                uniforms.reserve_frame_maps(&mut preparation)?;
                driver.register_view(id, camera)?;
            }
            groups.push(id);
        }
        assets
            .meshes
            .reserve_selection(&mut preparation, meshes.iter().copied())?;
        assets.reserve_poses(&mut preparation)?;
        uniforms.additional(extra_sizes, self.additional_objects)?;
        let frame_maps = uniforms.take_frame_layout();
        uniforms.reserve(&mut preparation, 0)?;
        Ok(PreparedSetup {
            assets,
            frame_maps,
            meshes,
            materials,
            driver,
            groups,
            preparation,
            limits,
            definitions,
            mesh_budget: self.mesh_upload_bytes,
            transfer: mesh_bytes.min(self.mesh_upload_bytes),
            readback: 0,
        })
    }

    pub fn begin_build(
        self,
        backend: RuntimeConfig,
        assets: SceneAssets<'_>,
    ) -> PipelineResult<RendererBuild<'_, Runtime>> {
        self.prepare(assets)?.begin_build(backend)
    }
    pub fn build(
        self,
        backend: RuntimeConfig,
        assets: SceneAssets<'_>,
    ) -> PipelineResult<SceneRenderer> {
        self.begin_build(backend, assets)?.wait()
    }
}

/// CPU preparation. Compose engine passes and assets here before creating or updating a runtime.
pub struct PreparedSetup<'a> {
    assets: SceneAssets<'a>,
    frame_maps: Vec<ImageDesc>,
    meshes: Vec<MeshHandle>,
    materials: BTreeSet<MaterialHandle>,
    driver: ViewRenderer,
    groups: Vec<PipelineId>,
    preparation: Preparation,
    limits: SceneLimits,
    definitions: Vec<MaterialDefinition>,
    mesh_budget: u64,
    transfer: u64,
    readback: u64,
}

impl<'a> PreparedSetup<'a> {
    pub fn scene_limits(&self) -> SceneLimits {
        self.limits
    }
    pub fn preparation(&self) -> &Preparation {
        &self.preparation
    }
    pub fn preparation_mut(&mut self) -> &mut Preparation {
        &mut self.preparation
    }
    /// Reserve a second vertex/index pair of this mesh's sizes for an asset
    /// update while a previous version is still drawable.
    pub fn reserve_mesh_replacement(&mut self, mesh: MeshHandle) -> Result<(), GraphError> {
        self.assets
            .meshes
            .reserve_replacement(mesh, &mut self.preparation)
    }

    /// One persistent image and a standalone full-texture upload.
    pub fn reserve_texture(&mut self, name: &str, desc: ImageDesc) -> PipelineResult<()> {
        let footprint = reserve_texture_upload(&mut self.preparation, name, desc, 1)?;
        self.transfer = self.transfer.max(footprint);
        Ok(())
    }
    /// Prepare a depth-tested selection pass, including enough readback slots
    /// for the maximum number of single-pixel queries in one frame.
    pub fn prepare_picking(
        &mut self,
        extent: [u32; 2],
        max_parts: usize,
        pixel_queries: usize,
        programs: PickPrograms,
    ) -> PipelineResult<PickPass> {
        let pass = PickPass::prepare(
            &mut self.preparation,
            extent,
            max_parts,
            pixel_queries,
            programs,
        )?;
        let (name, desc) = PickPass::PIXEL_READBACK;
        for _ in 0..pixel_queries {
            self.reserve_readback(name, desc)?;
        }
        Ok(pass)
    }

    /// One full-image readback per frame. Call once per simultaneously read image.
    pub fn reserve_readback(&mut self, name: &str, desc: ImageDesc) -> PipelineResult<()> {
        if desc.mip_levels != 1 || desc.array_layers != 1 {
            return Err("image readback requires one mip and one layer".into());
        }
        self.reserve_readback_bytes(name, transfer_footprint(desc)?)
    }
    pub(crate) fn reserve_readback_bytes(&mut self, name: &str, bytes: u64) -> PipelineResult<()> {
        let total = self
            .readback
            .checked_add(bytes)
            .ok_or("readback size overflow")?;
        self.preparation.add_graph_requirements(GraphRequirements {
            accesses: 1,
            passes: 1,
            name_bytes: name.len(),
            ..Default::default()
        })?;
        self.readback = total;
        Ok(())
    }
    pub fn runtime_limits(&self, base: RuntimeLimits) -> Result<RuntimeLimits, GraphError> {
        self.preparation.replacement_limits(base)
    }
    pub(crate) fn owned_runtime_limits(&self) -> Result<RuntimeLimits, GraphError> {
        self.runtime_limits(RuntimeLimits {
            frames: self.preparation.frames_in_flight().get(),
            ..RuntimeLimits::default()
        })
    }
    /// Fit engine-supplied backend settings before constructing a headless, windowed or adopted runtime.
    pub fn fit_backend(&self, backend: &mut RuntimeConfig) -> PipelineResult<()> {
        backend.fit_preparation(&self.preparation, self.upload_capacity()?, self.readback)?;
        Ok(())
    }
    /// Install this complete working set and grow recording storage on an existing
    /// device. Include the host's live passes in the plan before calling this.
    pub fn prepare_runtime(&self, runtime: &mut Runtime) -> PipelineResult<()> {
        self.prepare_fitted(runtime, &self.preparation, 0)
    }
    pub(super) fn prepare_fitted(
        &self,
        runtime: &mut Runtime,
        working_set: &Preparation,
        additional_transfer: u64,
    ) -> PipelineResult<()> {
        Ok(runtime.prepare_fitted_working_set(
            working_set,
            self.upload_capacity()?.max(additional_transfer),
            self.readback,
        )?)
    }
    fn upload_capacity(&self) -> PipelineResult<u64> {
        let req = self.preparation.graph_requirements();
        // Allow placement padding between native image transfers in the same submission.
        let padding = (req.passes as u64)
            .checked_mul(512)
            .ok_or("native transfer size overflow")?;
        let bytes = (req.upload_bytes as u64)
            .checked_add(padding)
            .ok_or("native transfer size overflow")?;
        Ok(self.transfer.max(bytes))
    }
    pub fn begin_build(
        self,
        mut backend: RuntimeConfig,
    ) -> PipelineResult<RendererBuild<'a, Runtime>> {
        self.fit_backend(&mut backend)?;
        let runtime = Runtime::new(
            backend,
            self.owned_runtime_limits()?,
            self.preparation.working_set(),
        )?;
        self.begin_with_runtime(runtime)
    }

    pub fn build(self, backend: RuntimeConfig) -> PipelineResult<SceneRenderer> {
        self.begin_build(backend)?.wait()
    }
    /// Build on a browser-owned device, yielding to the event loop for each
    /// startup transfer. Keep the canvas alive while drawing to it.
    #[cfg(all(feature = "webgpu", target_arch = "wasm32", target_os = "unknown"))]
    pub async fn build_webgpu(
        self,
        target: &crate::core::webgpu::CanvasTarget,
        config: crate::core::runtime::WebGpuConfig,
    ) -> PipelineResult<SceneRenderer> {
        let mut backend = RuntimeConfig::WebGpu(config);
        self.fit_backend(&mut backend)?;
        #[cfg(not(feature = "vulkan"))]
        let RuntimeConfig::WebGpu(config) = backend;
        #[cfg(feature = "vulkan")]
        let RuntimeConfig::WebGpu(config) = backend else {
            unreachable!("fit_backend preserves the backend");
        };
        let runtime = Runtime::from_webgpu_device(
            target.device(),
            target.queue(),
            config,
            self.owned_runtime_limits()?,
            self.preparation.working_set(),
        )
        .await?;
        self.begin_with_runtime(runtime)?.wait_webgpu().await
    }

    /// The host first includes this preparation in its complete working set.
    /// Accepts either owned Runtime or an exclusive borrow. Never replaces the host working set.
    pub fn begin_with_runtime<R: BorrowMut<Runtime>>(
        self,
        runtime: R,
    ) -> PipelineResult<RendererBuild<'a, R>> {
        RendererBuild::new(self, runtime)
    }
    pub(super) fn check_runtime(&self, runtime: &Runtime) -> PipelineResult<()> {
        use crate::core::capacity::{CapacityRecovery, RuntimeCapacityError, RuntimeCapacityKind};
        let limits = runtime.limits();
        let required = self.runtime_limits(limits)?;
        runtime.check_transfer_and_binding_limits(
            &self.preparation,
            self.upload_capacity()?,
            self.readback,
        )?;
        let insufficient = |kind, limit, required| {
            RuntimeCapacityError::new(kind, CapacityRecovery::Reconfigure, limit, required)
        };
        if limits.graph != required.graph {
            return Err(insufficient(RuntimeCapacityKind::GraphMetadata, None, None).into());
        }
        // Extra metadata reserved for a future replacement is optional on a shared runtime.
        for (kind, current, requested) in [
            (
                RuntimeCapacityKind::ExecutionSlots,
                limits.frames,
                self.limits.frames_in_flight.get(),
            ),
            (
                RuntimeCapacityKind::ResultSlots,
                limits.results,
                self.limits.frames_in_flight.get(),
            ),
            (
                RuntimeCapacityKind::Resources,
                limits.resource_capacity,
                self.preparation.resource_count()?,
            ),
        ] {
            if current < requested {
                return Err(
                    insufficient(kind, Some(current as u64), Some(requested as u64)).into(),
                );
            }
        }
        Ok(())
    }
}

pub(crate) fn reserve_texture_upload(
    set: &mut Preparation,
    name: &str,
    desc: ImageDesc,
    simultaneous: usize,
) -> PipelineResult<u64> {
    if desc.array_layers != 1
        || desc.format == crate::core::ImageFormat::Depth32Float
        || simultaneous == 0
    {
        return Err(
            "texture reservation requires a single-layer color image and positive count".into(),
        );
    }
    let footprint = transfer_footprint(desc)?;
    let bytes = usize::try_from(desc.byte_len().ok_or("invalid texture")?)?;
    let levels = usize::try_from(desc.mip_levels)?;
    // A single-level replacement can copy the old image and update two
    // regions instead of transferring the whole texture from the host.
    let passes = if levels == 1 { 3 } else { levels };
    set.add_requirements(
        GraphRequirements {
            // Promotion reads one previous version and writes into a fresh image.
            resources: 2,
            passes,
            accesses: if levels == 1 { 4 } else { levels * 2 },
            initial_ranges: levels.div_ceil(2),
            upload_bytes: bytes,
            name_bytes: name
                .len()
                .checked_mul(passes + 2)
                .ok_or("texture name overflow")?,
            ..Default::default()
        },
        WorkingSet {
            resources: &[ResourceClass::Image {
                desc,
                count: simultaneous,
            }],
            ..Default::default()
        },
    )?;
    Ok(footprint)
}

pub(crate) fn transfer_footprint(desc: ImageDesc) -> PipelineResult<u64> {
    if desc.sample_count != crate::core::graph::SampleCount::X1 || desc.byte_len().is_none() {
        return Err("transfer requires a valid single-sample image".into());
    }
    let mut total = 0u64;
    for mip in 0..desc.mip_levels {
        let [width, height] = desc.mip_extent(mip).ok_or("invalid mip")?;
        let pitch = desc
            .format
            .packed_row_bytes(width)
            .checked_next_multiple_of(256)
            .ok_or("row pitch overflow")?;
        let slice = pitch
            .checked_mul(u64::from(desc.format.packed_rows(height)))
            .and_then(|n| n.checked_next_multiple_of(512))
            .and_then(|n| n.checked_mul(u64::from(desc.array_layers)))
            .ok_or("image footprint overflow")?;
        total = total.checked_add(slice).ok_or("image footprint overflow")?;
    }
    Ok(total)
}
