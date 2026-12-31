//! Inputs borrowed from the application.
use super::{Bounds, Environment, LocalLight, LocalLights, Sun};
use crate::core::graph::{Graph, GraphError};
use crate::{
    material::Materials,
    mesh::Meshes,
    scene::{RenderObject, SceneGeometry},
};

/// Registered lighting textures shared across cameras and frame Graphs.
pub struct EnvironmentMaps {
    pub irradiance: crate::core::graph::ImportImage,
    pub reflection: crate::core::graph::ImportImage,
    pub brdf_lut: crate::core::graph::ImportImage,
    /// Luminance in cd/m² of a unit white environment texel, before convolution.
    pub nits_per_unit: f32,
    pub yaw_radians: f32,
    pub max_prefilter_lod: u32,
}
impl EnvironmentMaps {
    pub fn import(
        &self,
        graph: &mut Graph,
        metadata: crate::core::graph::BufferHandle,
    ) -> Result<Environment, GraphError> {
        self.import_diffuse(graph, &self.irradiance, metadata)
    }
    pub(super) fn import_diffuse(
        &self,
        graph: &mut Graph,
        irradiance: &crate::core::graph::ImportImage,
        metadata: crate::core::graph::BufferHandle,
    ) -> Result<Environment, GraphError> {
        let mut import = |texture: &crate::core::graph::ImportImage| {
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
    pub(super) diffuse: Option<crate::core::runtime::ManagedImage>,
    pub(super) reflections: Option<(
        crate::core::runtime::ManagedImage,
        crate::core::runtime::ManagedBuffer,
    )>,
}

pub(super) struct ResidentSurfacePage {
    pub irradiance: SurfaceImage,
    pub auxiliary: Option<crate::core::runtime::ManagedImage>,
}

pub(super) enum SurfaceImage {
    Fixed(crate::core::runtime::ManagedImage),
    Mip(crate::core::runtime::ManagedImage),
    Virtual(crate::material::StreamingImage),
}

impl SurfaceImage {
    pub fn snapshot(&self) -> crate::core::graph::ImportImage {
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
    ) -> Result<(), crate::core::graph::GraphError> {
        let d = image.snapshot().desc();
        let ids: std::collections::BTreeSet<_> = placements.iter().copied().collect();
        if d.format != crate::core::ImageFormat::Rgba32Float
            || !d.width.is_multiple_of(128)
            || d.height <= 128
            || directory >= 1 << 28
            || u64::from(directory) + 3 > u64::from(d.width) * u64::from(d.height - 128)
            || ids.is_empty()
            || ids.len() != placements.len()
            || ids.iter().any(|id| self.placements.contains_key(id))
        {
            return Err(crate::core::graph::GraphError::invalid_input(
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
    pub fn surface_images(&self) -> impl Iterator<Item = crate::core::graph::ImageDesc> + '_ {
        self.pages.iter().flat_map(|page| {
            std::iter::once(page.irradiance.snapshot().desc())
                .chain(page.auxiliary.iter().map(|image| image.snapshot().desc()))
        })
    }
}

/// A resident diffuse atlas and normalized position across its lighting scenarios for this view.
#[derive(Clone, Copy)]
pub struct BakedLightingInput<'a> {
    pub atlas: &'a crate::core::graph::ImportImage,
    pub blend: f32,
    pub view: crate::pbr::BakedLightingView,
}
impl<'a> BakedLightingInput<'a> {
    pub fn new(atlas: &'a crate::core::graph::ImportImage, blend: f32) -> Self {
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
    pub atlas: &'a crate::core::graph::ImportImage,
    pub metadata: Option<&'a crate::core::graph::ImportBuffer>,
    pub blend: f32,
    pub view: crate::pbr::ReflectionProbeView,
}
impl<'a> ReflectionProbeInput<'a> {
    pub fn new(
        atlas: &'a crate::core::graph::ImportImage,
        metadata: &'a crate::core::graph::ImportBuffer,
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
    pub(crate) surface: Option<crate::passes::water::WaterSurface<'a>>,
    pub(crate) water: Option<crate::passes::water::WaterFrame<'a>>,
    pub(crate) fog: Option<crate::passes::froxel::FogFrame<'a>>,
    pub(crate) world: Option<crate::world::Draw<'a>>,
    pub(crate) meadow: Option<crate::meadow::Draw<'a>>,
    pub(crate) post: Option<crate::passes::post::PostProcessFrame<'a>>,
    #[cfg(feature = "vfx")]
    pub(crate) decals: Option<crate::vfx::DrawList<'a>>,
    pub(super) ddgi: Option<(crate::core::graph::ImageView, crate::pbr::DdgiView)>,
    pub(super) distant_sun: Option<(
        crate::core::graph::ImageView,
        crate::passes::virtual_shadow::DistantSun,
    )>,
    pub(super) surfaces: Option<(&'a ResidentBakedLighting, f32)>,
    pub(crate) poses: Option<&'a std::cell::RefCell<crate::mesh::FramePoses>>,
    pub meshes: &'a Meshes,
    pub materials: &'a Materials,
    pub objects: &'a [RenderObject],
    pub lights: LocalLights<'a>,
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
    /// Share posed vertices with another camera driver recording the same graph.
    #[must_use]
    pub fn with_poses(mut self, poses: &'a std::cell::RefCell<crate::mesh::FramePoses>) -> Self {
        self.poses = Some(poses);
        self
    }

    pub fn with_meadow(mut self, draw: crate::meadow::Draw<'a>) -> Self {
        self.meadow = Some(draw);
        self
    }
    pub fn with_water(mut self, surface: crate::passes::water::WaterSurface<'a>) -> Self {
        self.surface = Some(surface);
        self
    }

    pub fn new(meshes: &'a Meshes, materials: &'a Materials, objects: &'a [RenderObject]) -> Self {
        Self {
            ddgi: None,
            distant_sun: None,
            surface: None,
            water: None,
            fog: None,
            world: None,
            meadow: None,
            post: None,
            #[cfg(feature = "vfx")]
            decals: None,
            surfaces: None,
            poses: None,
            meshes,
            materials,
            objects,
            lights: LocalLights::default(),
            sun: Sun::OFF,
            bounds: None,
            environment: None,
            baked_lighting: None,
            reflection_probes: None,
        }
    }
    /// Blend virtual sun shadows into this graph-local static shadow map.
    #[must_use]
    pub fn with_distant_sun(
        mut self,
        image: crate::core::graph::ImageView,
        projection: crate::passes::virtual_shadow::DistantSun,
    ) -> Self {
        self.distant_sun = Some((image, projection));
        self
    }

    /// Use the graph-local image returned by PreparedDdgi::publish in this view.
    #[must_use]
    pub fn with_ddgi(
        mut self,
        image: crate::core::graph::ImageView,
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
    /// Borrow only the geometry inputs, including the active frame's pose cache.
    pub fn geometry(&self) -> SceneGeometry<'a> {
        SceneGeometry {
            streams: match self.poses {
                Some(poses) => self.meshes.streams().with_poses(poses),
                None => self.meshes.streams(),
            },
            materials: self.materials,
            objects: self.objects,
        }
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
        self.lights = LocalLights::new(lights);
        self
    }
}

/// Borrowed standard camera inputs, including the optional lighting and environment data.
pub struct PbrScene;

pub struct SceneJobs {
    pub(super) jobs: crate::core::jobs::SharedJobs,
    pub(super) min_objects: std::num::NonZeroUsize,
    pub(super) policy: Option<super::StandardJobPolicy>,
}

impl super::MaterialBindings for Materials {
    fn revision(&self, slot: crate::instance::MaterialSlot) -> Result<u64, GraphError> {
        Materials::revision(self, slot)
    }
}

impl super::ViewScene for PbrScene {
    type Camera = crate::pbr::ViewInput;
    type Surface = crate::scene::SurfaceInstance;
    type Materials = Materials;
    type Input<'a> = SceneInput<'a>;
    type Settings = SceneJobs;

    fn geometry(input: Self::Input<'_>) -> SceneGeometry<'_> {
        input.geometry()
    }

    fn with_poses<'a, 's: 'a>(
        input: Self::Input<'s>,
        poses: &'a std::cell::RefCell<crate::mesh::FramePoses>,
    ) -> Self::Input<'a> {
        SceneInput {
            poses: input.poses.or(Some(poses)),
            ..input
        }
    }
}
