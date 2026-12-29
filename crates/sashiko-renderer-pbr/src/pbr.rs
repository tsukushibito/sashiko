//! Geometry, lighting and view data shared by PBR passes and techniques.

mod bc6h;

pub(crate) mod indirect_shadow;
pub use crate::geometry::{ShadowCapsule, ShadowProxy};
pub use indirect_shadow::IndirectShadowMode;
#[cfg(feature = "memory-profiling")]
pub use indirect_shadow::ShadowTileStats;
mod lights;
pub use crate::color::photometric_rgb;
pub use lights::{LocalLight, LocalLights, PointLight, RectLight, SpotLight};
mod defaults;
mod draw;
mod history;
mod probes;
mod surface_lightmaps;
mod surface_upload;
pub use surface_lightmaps::{
    CompactSurfacePage, LightmapAddress, LightmapPage, SurfaceLightmapIndex, SurfaceLightmaps,
    SurfacePageRecord,
};
pub use surface_upload::{LightmapUpload, compact_auxiliary_desc};
mod reflections;
pub use probes::{BakedLighting, BakedLightingView, DdgiView, DiffuseLighting, ProbeShOrder};
pub use reflections::{
    LocalReflections, ReflectionProbeDesc, ReflectionProbeView, ReflectionProbes,
};
pub(crate) mod instances;
pub(crate) mod rect_shadows;
mod unshadowed;

mod view;

pub use crate::geometry::{
    AtlasTile, Bounds, CascadeClip, Frustum, SurfaceVertex as PbrVertex, Transform,
};
pub use defaults::{DefaultResources, DefaultViews, Defaults, PreparedDefaults};
pub use draw::{Draw, DrawLightmap, IndexedDraw};
pub use history::ShadowHistoryError;
pub(crate) use history::{MapFrame, MapHistory, MapUpdates};
pub use history::{ShadowFrame, ShadowHistory, ShadowKey, ShadowUpdates};

pub use rect_shadows::{RectShadowFace, RectShadowFrame, RectShadowHistory, RectShadowUpdates};
pub use unshadowed::UnshadowedView;

pub use view::{DirectionalShadows, Projection, ShadowSettings, Sun, ViewInput, VirtualFallback};

use std::num::NonZeroUsize;

use crate::core::graph::{GraphError, ImageHandle, ImageView};

pub const CASCADE_COUNT: usize = 4;
/// The standard shadow layout uses four cascades.
pub type ViewCulling = crate::geometry::ViewCulling<CASCADE_COUNT>;
pub(crate) const SHADOW_IMAGES: [&str; CASCADE_COUNT] =
    ["cascade_0", "cascade_1", "cascade_2", "cascade_3"];

/// Size in bytes of the standard view and lighting uniform. An external
/// camera buffer must provide this many writable bytes starting at zero.
pub const VIEW_BYTES: usize = 464;

/// Upper bounds for frame construction. The scene draw count combines opaque
/// and blended commands, and the shadow limit bounds the common caster list and each culled list. Budget
/// instanced ranges using [`Draw::command_count`].
#[derive(Clone, Copy, Debug)]
pub struct SceneLimits {
    pub frames_in_flight: NonZeroUsize,
    pub max_draws: usize,
    /// Optional bound on distinct indexed visibility groups, excluding world cover.
    /// Defaults to one group per draw. Each group shares a mesh range, material,
    /// transform page and chart. This bound does not limit coverage commands.
    pub max_visibility_groups: Option<NonZeroUsize>,
    pub max_materials: usize,
    /// Maximum simultaneous indirect shadow capsules, after culling.
    pub max_indirect_shadow_capsules: usize,
    /// Maximum static lightmapped commands in this view.
    pub max_lightmapped_draws: usize,
    /// Opaque skin and eye draws sharing the Forward lighting resources.
    pub max_character_draws: usize,
    /// Maximum local lights per view. Zero reserves no light data or programs.
    pub max_local_lights: usize,
    /// Maximum shadow-casting rectangles in one view.
    pub max_shadowed_rect_lights: usize,
    pub max_shadow_casters: usize,
    /// Maximum model transforms across all draws in one view (u32 addressing).
    /// Zero reserves no table. Larger tables use bounded descriptor pages.
    pub max_transforms: usize,
}

impl SceneLimits {
    pub(crate) fn visibility_groups(self) -> usize {
        self.max_draws.min(
            self.max_visibility_groups
                .map_or(usize::MAX, NonZeroUsize::get),
        )
    }

    /// The active local lights exceed the prepared count. At a change boundary, call
    /// [Renderer::prepare_scene](crate::Renderer::prepare_scene) before retrying.
    pub const LOCAL_LIGHTS: crate::core::graph::GraphCapacityKind =
        crate::core::graph::GraphCapacityKind::InputRecords("local lights");
    /// The shadowed rectangles exceed the prepared atlas slots.
    pub const SHADOWED_RECT_LIGHTS: crate::core::graph::GraphCapacityKind =
        crate::core::graph::GraphCapacityKind::InputRecords("shadowed rectangle lights");
    pub(crate) fn check_lights(&self, lights: LocalLights<'_>) -> Result<(), GraphError> {
        for (kind, limit, required) in [
            (
                Self::LOCAL_LIGHTS,
                self.max_local_lights,
                lights.as_slice().len(),
            ),
            (
                Self::SHADOWED_RECT_LIGHTS,
                self.max_shadowed_rect_lights,
                lights.shadowed_rect_count(),
            ),
        ] {
            if required > limit {
                return Err(GraphError::capacity_error(kind, limit, Some(required)));
            }
        }
        Ok(())
    }
}

/// Graph-local linear HDR environment inputs. Irradiance and reflection are
/// 2D images. Irradiance uses the selected diffuse layout. Reflection is
/// equirectangular with mips ordered by roughness.
/// BRDF RG stores the two preintegrated split-sum terms.
#[derive(Clone, Copy, Debug)]
pub struct Environment {
    pub irradiance: ImageView,
    pub diffuse_lighting: DiffuseLighting,
    pub reflection: ImageView,
    /// Immutable probe records, or an initialized empty table when local reflections are disabled.
    pub reflection_metadata: crate::core::graph::BufferHandle,
    pub local_reflections: Option<LocalReflections>,
    pub brdf_lut: ImageView,
    /// Luminance in cd/m² of a unit white environment texel, before convolution.
    pub nits_per_unit: f32,
    pub yaw_radians: f32,
    pub max_prefilter_lod: u32,
}

/// A view calculated before selecting scene draws, cascade draws or history.
pub struct PreparedView {
    pub(crate) virtual_input: Option<(ViewInput, Sun, Bounds, ShadowSettings)>,
    pub(crate) shadow_limit: usize,
    pub(crate) shadow_light_tail: Option<crate::core::graph::ImageDesc>,
    pub(crate) shadow_view: Option<ImageView>,
    pub(crate) shadow_mode: IndirectShadowMode,
    data: view::ViewData,
    pub(crate) sort_direction: [f64; 3],
    pub(crate) sun_direction: [f64; 3],
    pub(crate) sort_origin: [f32; 3],
    culling: Option<ViewCulling>,
    uniform: [u8; VIEW_BYTES],
    pub(crate) pre_exposure: f32,
    pub(crate) clear_override: Option<[f32; 4]>,
    environment: Environment,
    extent: [u32; 2],
    shadows: DirectionalShadows,
}

impl PreparedView {
    pub(crate) fn prepare(
        view: ViewInput,
        sun: Sun,
        bounds: Option<Bounds>,
        environment: Environment,
        extent: [u32; 2],
        shadows: DirectionalShadows,
    ) -> Result<Self, GraphError> {
        if environment.max_prefilter_lod >= environment.reflection.mip_level_count() {
            return Err(GraphError::invalid_input(
                "PBR reflection LOD exceeds the reflection view",
            ));
        }
        let virtual_input = match shadows {
            DirectionalShadows::Virtual { settings, .. } => {
                let bounds = bounds.ok_or_else(|| {
                    GraphError::invalid_input("virtual shadows require scene bounds")
                })?;
                Some((view.with_inverse()?, sun, bounds, settings))
            }
            _ => None,
        };
        let data = view::prepare(
            view,
            sun,
            bounds,
            shadows,
            [
                environment.nits_per_unit,
                environment.yaw_radians,
                environment.max_prefilter_lod as f32,
            ],
        )?;
        let mut uniform = data.uniform_bytes();
        if let Some(local) = environment.local_reflections {
            uniform[124..128].copy_from_slice(
                &local
                    .view
                    .camera_parameter(local.blend, shadows.enabled())?
                    .to_le_bytes(),
            );
        }
        uniform[460..464].copy_from_slice(&environment.diffuse_lighting.uniform()?.to_le_bytes());
        Ok(Self {
            sort_direction: view.forward(),
            sun_direction: sun.direction().map(f64::from),
            sort_origin: view.eye(),
            virtual_input,
            uniform,
            pre_exposure: view.pre_exposure,
            clear_override: None,
            shadow_limit: 0,
            shadow_light_tail: None,
            shadow_view: None,
            shadow_mode: view.indirect_shadows,
            culling: bounds
                .map(|bounds| ViewCulling::new(*data.matrix(), data.shadow_matrices(), bounds)),
            data,
            environment,
            extent,
            shadows,
        })
    }

    pub(crate) fn exposed_clear(&self, fallback: [f32; 4]) -> [f32; 4] {
        let [r, g, b, a] = self.clear_override.unwrap_or(fallback);
        [
            r * self.pre_exposure,
            g * self.pre_exposure,
            b * self.pre_exposure,
            a,
        ]
    }

    /// Override this view's HDR clear at frame construction (for example a
    /// time-varying sky). The prepared target and pipeline are reusable.
    pub fn with_clear_color(mut self, color: [f32; 4]) -> Result<Self, GraphError> {
        if !color.into_iter().all(f32::is_finite) {
            return Err(GraphError::invalid_input("invalid PBR clear color"));
        }
        self.clear_override = Some(color);
        Ok(self)
    }
    pub(crate) fn matches(&self, extent: [u32; 2], shadows: DirectionalShadows) -> bool {
        self.extent == extent && self.shadows.view_key() == shadows.view_key()
    }

    pub(crate) fn environment(&self) -> Environment {
        self.environment
    }

    pub fn matrix(&self) -> &[[f32; 4]; 4] {
        self.data.matrix()
    }

    /// Cascade projections, absent for disabled and virtual sun shadows.
    pub fn shadow_matrices(&self) -> Option<&[[[f32; 4]; 4]; CASCADE_COUNT]> {
        self.data.shadow_matrices()
    }

    /// Whether this world-space box may intersect the camera frustum.
    pub fn visible(&self, bounds: Bounds) -> bool {
        self.culling.as_ref().is_none_or(|c| c.visible(bounds))
    }

    /// Whether this world-space box may contribute to a cascade.
    /// Returns `None` for indices outside the prepared maps.
    pub fn cascade_overlaps(&self, cascade: usize, bounds: Bounds) -> Option<bool> {
        self.culling.as_ref()?.cascade_overlaps(cascade, bounds)
    }

    /// Key each enabled cascade by its projection and the caller's revision
    /// for caster inputs, including transforms.
    pub fn shadow_keys(
        &self,
        caster_revisions: [u64; CASCADE_COUNT],
    ) -> Option<[ShadowKey; CASCADE_COUNT]> {
        let matrices = self.shadow_matrices()?;
        Some(std::array::from_fn(|cascade| {
            ShadowKey::new(matrices[cascade], caster_revisions[cascade])
        }))
    }

    pub fn uniform_bytes(&self) -> &[u8; VIEW_BYTES] {
        &self.uniform
    }
}

/// Choose which image a cascade supplies to the scene. All handles belong to
/// the current Graph. [`ShadowHistory`] can manage images across submissions.
#[derive(Clone, Copy, Debug)]
pub enum ShadowSource<'a> {
    Render {
        /// Omit to use a prepared transient D32 image.
        target: Option<ImageHandle>,
        casters: &'a [Draw],
    },
    /// The caller establishes that the image still matches this view's
    /// projection, caster geometry and material coverage.
    Reuse(ImageHandle),
}
