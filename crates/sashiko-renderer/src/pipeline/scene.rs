//! Inputs borrowed from the application.
use super::{Bounds, Environment, LocalLight, Sun, Transform};
use crate::{
    material::{MaterialHandle, Materials},
    mesh::{MeshHandle, Meshes},
};
use sashiko_renderer_core::graph::{Graph, GraphError};

/// A nonempty triangle-list range starting at an index in the registered mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MeshIndexRange {
    first: u32,
    count: u32,
}

impl MeshIndexRange {
    pub fn new(range: std::ops::Range<u32>) -> Result<Self, GraphError> {
        let count = range
            .end
            .checked_sub(range.start)
            .filter(|count| *count > 0 && count.is_multiple_of(3))
            .ok_or_else(|| {
                GraphError::invalid_input("submesh must select one or more complete triangles")
            })?;
        Ok(Self {
            first: range.start,
            count,
        })
    }

    pub fn indices(self) -> std::ops::Range<u32> {
        self.first..self.first + self.count
    }
}

/// Surface lighting is valid for the mesh and world pose used by the baker.
#[derive(Clone, Copy, Debug)]
pub struct StaticPlacement {
    id: u32,
    mesh: MeshHandle,
    transform: Transform,
}
/// Select the mesh-space proxy asset once per instance, independently of the visible LOD.
#[derive(Clone, Copy, Debug, Default)]
pub enum IndirectShadowSource {
    #[default]
    Mesh,
    Disabled,
    Model {
        mesh: MeshHandle,
        pose: Option<crate::mesh::SkinPoseId>,
    },
}
/// Geometry and material selection, independent of any frame Graph or camera.
#[derive(Clone, Copy, Debug)]
pub struct RenderObject {
    /// Instance-local optical controls for skin and eyes. Other surfaces ignore these.
    pub character: crate::material::CharacterControls,
    pub mesh: MeshHandle,
    /// Stable, per-view identity for moving opaque or masked triangles.
    pub motion: Option<crate::passes::temporal::MotionId>,
    pub lightmap: Option<StaticPlacement>,
    pub material: MaterialHandle,
    /// Optional independent joint pose of this mesh.
    pub pose: Option<crate::mesh::SkinPoseId>,
    /// Optional submesh in the shared index buffer.
    pub index_range: Option<MeshIndexRange>,
    pub transform: Transform,
    pub sort_center: Option<[f32; 3]>,
    pub tint: [f32; 4],
    /// Set false for a shadow-only mesh LOD in standard camera passes.
    pub camera_visible: bool,
    pub casts_shadow: bool,
    /// Defaults to this mesh's proxies, independently of direct-light shadow casting.
    pub indirect_shadow_source: IndirectShadowSource,
}
impl RenderObject {
    pub fn new(mesh: MeshHandle, material: MaterialHandle) -> Self {
        Self {
            character: Default::default(),
            mesh,
            motion: None,
            lightmap: None,
            material,
            pose: None,
            index_range: None,
            transform: Transform::IDENTITY,
            sort_center: None,
            camera_visible: true,
            casts_shadow: true,
            indirect_shadow_source: IndirectShadowSource::Mesh,
            tint: [1.; 4],
        }
    }
    #[must_use]
    pub fn with_motion(mut self, id: crate::passes::temporal::MotionId) -> Self {
        self.motion = Some(id);
        self
    }
    pub(crate) fn shadow_source(&self) -> Option<(MeshHandle, Option<crate::mesh::SkinPoseId>)> {
        match self.indirect_shadow_source {
            IndirectShadowSource::Mesh => Some((self.mesh, self.pose)),
            IndirectShadowSource::Disabled => None,
            IndirectShadowSource::Model { mesh, pose } => Some((mesh, pose)),
        }
    }
    /// Associate this mesh at its current transform with a stable baked placement.
    #[must_use]
    pub fn with_lightmap(mut self, placement: u32) -> Self {
        self.lightmap = Some(StaticPlacement {
            id: placement,
            mesh: self.mesh,
            transform: self.transform,
        });
        self
    }
    pub(crate) fn placement(&self) -> Option<u32> {
        self.lightmap
            .filter(|p| p.mesh == self.mesh && p.transform == self.transform && self.pose.is_none())
            .map(|p| p.id)
    }
    /// Share a vertex/index allocation across several objects or material slots.
    /// Whole-mesh bounds conservatively bound the selected submesh.
    pub fn with_index_range(mut self, range: std::ops::Range<u32>) -> Result<Self, GraphError> {
        self.index_range = Some(MeshIndexRange::new(range)?);
        Ok(self)
    }

    /// Import the drawable mesh revision and select this object's index range.
    pub fn import_mesh(
        &self,
        graph: &mut Graph,
        meshes: &Meshes,
    ) -> Result<super::Mesh, GraphError> {
        if self.pose.is_some() {
            return Err(GraphError::invalid_input(
                "import a posed object through its recorded scene input",
            ));
        }
        self.select_range(meshes.import(graph, self.mesh)?)
    }

    pub(super) fn select_range(&self, mut mesh: super::Mesh) -> Result<super::Mesh, GraphError> {
        if let Some(range) = self.index_range {
            if range.indices().end > mesh.index_count {
                return Err(GraphError::invalid_input(
                    "submesh exceeds the drawable index buffer",
                ));
            }
            mesh.first_index = range.first;
            mesh.index_count = range.count;
        }
        Ok(mesh)
    }

    #[must_use]
    pub fn with_transform(mut self, transform: Transform) -> Self {
        self.transform = transform;
        self
    }
}
/// Registered lighting textures shared across cameras and frame Graphs.
pub struct EnvironmentMaps {
    pub irradiance: sashiko_renderer_core::graph::ImportImage,
    pub reflection: sashiko_renderer_core::graph::ImportImage,
    pub brdf_lut: sashiko_renderer_core::graph::ImportImage,
    /// Luminance in cd/m² of a unit white environment texel, before convolution.
    pub nits_per_unit: f32,
    pub yaw_radians: f32,
    pub max_prefilter_lod: u32,
}
impl EnvironmentMaps {
    pub fn import(
        &self,
        graph: &mut Graph,
        metadata: sashiko_renderer_core::graph::BufferHandle,
    ) -> Result<Environment, GraphError> {
        self.import_diffuse(graph, &self.irradiance, metadata)
    }
    pub(super) fn import_diffuse(
        &self,
        graph: &mut Graph,
        irradiance: &sashiko_renderer_core::graph::ImportImage,
        metadata: sashiko_renderer_core::graph::BufferHandle,
    ) -> Result<Environment, GraphError> {
        let mut import = |texture: &sashiko_renderer_core::graph::ImportImage| {
            crate::material::texture_view(graph, texture)
        };
        Ok(Environment {
            irradiance: import(irradiance)?,
            reflection_metadata: metadata,
            local_reflections: None,
            diffuse_lighting: crate::pbr::DiffuseLighting::EnvironmentMap,
            reflection: import(&self.reflection)?,
            brdf_lut: import(&self.brdf_lut)?,
            nits_per_unit: self.nits_per_unit,
            yaw_radians: self.yaw_radians,
            max_prefilter_lod: self.max_prefilter_lod,
        })
    }
}

/// Baked scene assets to upload together at a load or level-change boundary.
#[derive(Default, Clone, Copy)]
pub struct ProbeLighting<'a> {
    pub diffuse: Option<&'a crate::pbr::BakedLighting>,
    pub reflections: Option<&'a crate::pbr::ReflectionProbes>,
}

/// Owns the GPU registrations until dropped. Share across cameras on the same renderer.
pub struct ResidentBakedLighting {
    pub(super) shadow_probes: Option<crate::pbr::BakedLighting>,
    pub(super) complete: bool,
    pub(super) pages: Vec<ResidentSurfacePage>,
    pub(super) placements: std::collections::BTreeMap<u32, crate::pbr::LightmapAddress>,
    pub(super) diffuse: Option<sashiko_renderer_core::runtime::ManagedImage>,
    pub(super) reflections: Option<(
        sashiko_renderer_core::runtime::ManagedImage,
        sashiko_renderer_core::runtime::ManagedBuffer,
    )>,
}

pub(super) struct ResidentSurfacePage {
    pub irradiance: SurfaceImage,
    pub auxiliary: Option<sashiko_renderer_core::runtime::ManagedImage>,
}

pub(super) enum SurfaceImage {
    Fixed(sashiko_renderer_core::runtime::ManagedImage),
    Mip(sashiko_renderer_core::runtime::ManagedImage),
    Virtual(crate::material::StreamingImage),
}

impl SurfaceImage {
    pub fn snapshot(&self) -> sashiko_renderer_core::graph::ImportImage {
        match self {
            Self::Fixed(image) | Self::Mip(image) => image.snapshot().clone(),
            Self::Virtual(image) => image.snapshot(),
        }
    }
}

impl ResidentBakedLighting {
    /// Begin a partial selection. Placements not supplied here keep their
    /// ordinary environment lighting. The stream retains the registrations.
    pub fn virtual_surfaces() -> Self {
        Self {
            shadow_probes: None,
            complete: false,
            pages: Vec::new(),
            placements: Default::default(),
            diffuse: None,
            reflections: None,
        }
    }

    /// Share one UV2 irradiance atlas across placements using the same chart.
    /// A streamed chart is one lighting key with identical front and back UVs.
    pub fn add_virtual_surface(
        &mut self,
        image: crate::material::StreamingImage,
        placements: &[u32],
        directory: u32,
        rough_reflections: bool,
        directional_sky: bool,
    ) -> Result<(), sashiko_renderer_core::graph::GraphError> {
        let d = image.snapshot().desc();
        let ids: std::collections::BTreeSet<_> = placements.iter().copied().collect();
        if d.format != sashiko_renderer_core::ImageFormat::Rgba32Float
            || !d.width.is_multiple_of(128)
            || d.height <= 128
            || directory >= 1 << 28
            || u64::from(directory) + 3 > u64::from(d.width) * u64::from(d.height - 128)
            || ids.is_empty()
            || ids.len() != placements.len()
            || ids.iter().any(|id| self.placements.contains_key(id))
        {
            return Err(sashiko_renderer_core::graph::GraphError::invalid_input(
                "invalid streamed lightmap or duplicate placement",
            ));
        }
        let slot = (1 << 31)
            | (u32::from(rough_reflections) << 28)
            | (u32::from(directional_sky) << 29)
            | directory;
        let page=self.pages.iter().position(|p| {
            matches!(&p.irradiance,SurfaceImage::Virtual(existing) if existing.shares_registration(&image))
        }).unwrap_or_else(||{
            self.pages.push(ResidentSurfacePage {
                irradiance: SurfaceImage::Virtual(image),
                auxiliary: None,
            });
            self.pages.len()-1
        });
        for id in ids {
            self.placements
                .insert(id, crate::pbr::LightmapAddress { page, slot });
        }
        Ok(())
    }

    /// Descriptions of the actual resident surface textures in upload order, including
    /// auxiliary images and row padding. Their logical byte lengths exclude driver overhead.
    pub fn surface_images(
        &self,
    ) -> impl Iterator<Item = sashiko_renderer_core::graph::ImageDesc> + '_ {
        self.pages.iter().flat_map(|page| {
            std::iter::once(page.irradiance.snapshot().desc())
                .chain(page.auxiliary.iter().map(|image| image.snapshot().desc()))
        })
    }
}

/// A resident diffuse atlas and normalized position across its lighting scenarios for this view.
#[derive(Clone, Copy)]
pub struct BakedLightingInput<'a> {
    pub atlas: &'a sashiko_renderer_core::graph::ImportImage,
    pub blend: f32,
    pub view: crate::pbr::BakedLightingView,
}
impl<'a> BakedLightingInput<'a> {
    pub fn new(atlas: &'a sashiko_renderer_core::graph::ImportImage, blend: f32) -> Self {
        Self {
            atlas,
            blend,
            view: crate::pbr::BakedLightingView::Shaded,
        }
    }
}

/// Resident specular atlas. The standard PBR LUT is used without a global environment.
#[derive(Clone, Copy)]
pub struct ReflectionProbeInput<'a> {
    pub atlas: &'a sashiko_renderer_core::graph::ImportImage,
    pub metadata: Option<&'a sashiko_renderer_core::graph::ImportBuffer>,
    pub blend: f32,
    pub view: crate::pbr::ReflectionProbeView,
}
impl<'a> ReflectionProbeInput<'a> {
    pub fn new(
        atlas: &'a sashiko_renderer_core::graph::ImportImage,
        metadata: &'a sashiko_renderer_core::graph::ImportBuffer,
        blend: f32,
    ) -> Self {
        Self {
            atlas,
            metadata: Some(metadata),
            blend,
            view: Default::default(),
        }
    }
}

/// Borrow the same object list for any number of cameras.
#[derive(Clone, Copy)]
pub struct SceneInput<'a> {
    pub(crate) fog: Option<crate::passes::froxel::FogFrame<'a>>,
    pub(crate) world: Option<crate::world::Draw<'a>>,
    pub(crate) post: Option<crate::passes::post::PostProcessFrame<'a>>,
    #[cfg(feature = "vfx")]
    pub(crate) decals: Option<crate::vfx::DrawList<'a>>,
    pub(super) ddgi: Option<(
        sashiko_renderer_core::graph::ImageView,
        crate::pbr::DdgiView,
    )>,
    pub(super) surfaces: Option<(&'a ResidentBakedLighting, f32)>,
    pub(crate) poses: Option<&'a std::cell::RefCell<crate::mesh::FramePoses>>,
    pub meshes: &'a Meshes,
    pub materials: &'a Materials,
    pub objects: &'a [RenderObject],
    pub lights: &'a [LocalLight],
    /// Directional light for standard shading. Defaults to zero radiance.
    pub sun: Sun,
    /// World bounds for conservative culling and fitting directional shadows.
    /// Optional for unshadowed scenes. Without bounds, all objects remain candidates.
    pub bounds: Option<Bounds>,
    /// Lighting textures imported into the current Graph.
    pub environment: Option<&'a EnvironmentMaps>,
    /// Baked diffuse can be used on its own or with the environment's specular maps.
    pub baked_lighting: Option<BakedLightingInput<'a>>,
    pub reflection_probes: Option<ReflectionProbeInput<'a>>,
}
impl<'a> SceneInput<'a> {
    pub fn new(meshes: &'a Meshes, materials: &'a Materials, objects: &'a [RenderObject]) -> Self {
        Self {
            ddgi: None,
            fog: None,
            world: None,
            post: None,
            #[cfg(feature = "vfx")]
            decals: None,
            surfaces: None,
            poses: None,
            meshes,
            materials,
            objects,
            lights: &[],
            sun: Sun::OFF,
            bounds: None,
            environment: None,
            baked_lighting: None,
            reflection_probes: None,
        }
    }
    /// Use the graph-local image returned by PreparedDdgi::publish in this view.
    #[must_use]
    pub fn with_ddgi(
        mut self,
        image: sashiko_renderer_core::graph::ImageView,
        view: crate::pbr::DdgiView,
    ) -> Self {
        self.ddgi = Some((image, view));
        self
    }
    /// Apply the same scenario interpolation to diffuse and specular lighting.
    pub fn with_baked_lighting(mut self, lighting: &'a ResidentBakedLighting, blend: f32) -> Self {
        self.surfaces = Some((lighting, blend));
        self.baked_lighting = lighting
            .diffuse
            .as_ref()
            .map(|asset| BakedLightingInput::new(asset.snapshot(), blend));
        self.reflection_probes = lighting.reflections.as_ref().map(|(atlas, metadata)| {
            ReflectionProbeInput::new(atlas.snapshot(), metadata.snapshot(), blend)
        });
        self
    }
    /// Resolve this frame's posed vertices and the object's selected index range.
    /// All camera and shadow passes reference the same uploaded pose revision.
    pub fn import_mesh(
        &self,
        graph: &mut Graph,
        object: &RenderObject,
    ) -> Result<super::Mesh, GraphError> {
        let Some(id) = object.pose else {
            return object.import_mesh(graph, self.meshes);
        };
        let posed = self.pose_stream(graph, id, object.mesh)?;
        object.select_range(
            self.meshes
                .import_geometry(graph, object.mesh, Some(posed))?,
        )
    }
    pub(crate) fn pose_stream(
        &self,
        graph: &mut Graph,
        id: crate::mesh::SkinPoseId,
        mesh: MeshHandle,
    ) -> Result<crate::mesh::PosedStream, GraphError> {
        self.poses
            .ok_or_else(|| GraphError::invalid_input("record the scene's poses before drawing"))?
            .borrow_mut()
            .record(graph, self.meshes, id, mesh)
    }
    #[must_use]
    pub fn with_sun(mut self, sun: Sun) -> Self {
        self.sun = sun;
        self
    }

    #[must_use]
    pub fn with_bounds(mut self, bounds: Bounds) -> Self {
        self.bounds = Some(bounds);
        self
    }

    #[must_use]
    pub fn with_lights(mut self, lights: &'a [LocalLight]) -> Self {
        self.lights = lights;
        self
    }
}
