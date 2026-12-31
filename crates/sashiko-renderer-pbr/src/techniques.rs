//! Compose Graph passes into prepared rendering techniques.
//!
//! Forward+ and visibility shading share a raster stage.
pub mod forward_plus;
pub use sashiko_renderer::techniques::unlit;

mod geometry;
pub use geometry::{GeometryPipeline, GeometryPrograms, Technique};

mod batch;
mod forward_draws;
mod raster;
mod receivers;
pub(crate) use receivers::{CameraReceivers, ReceiverInput};
mod scene;
mod visibility;

pub(crate) use forward_draws::{CharacterDraw, ForwardCommand, ForwardDraws};
pub(crate) use scene::reserve_receivers;

use crate::core::graph::{BufferHandle, GraphError, ImageHandle, SampleCount};
use crate::{
    material::GraphMaterial,
    passes::output::OutputPrograms,
    pbr::{
        CASCADE_COUNT, DefaultViews, Defaults, DirectionalShadows, Draw, LocalLight, LocalLights,
        PreparedView, RectShadowFrame, ShadowSource, Transform, UnshadowedView, rect_shadows,
    },
};

/// Source of the buffer into which a recipe uploads the prepared view.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CameraStorage {
    #[default]
    Transient,
    /// Upload the view into a caller-supplied buffer.
    External,
    /// Consume the view from a caller-supplied buffer populated earlier in
    /// this Graph. Upload the same view before any visibility dispatch.
    PreUploaded,
}

/// Render targets, view storage and optional outputs for a standard PBR recipe.
#[derive(Clone, Debug)]
pub struct PbrConfig {
    pub shader_assets: crate::passes::pbr::PbrShaderAssets,
    pub extent: [u32; 2],
    pub clear_color: [f32; 4],
    /// Virtual lighting consumes a precomputed graph-local atlas and table.
    pub shadows: DirectionalShadows,
    /// Standard SDR output. Omit it for HDR-only or application-defined output.
    pub output: Option<OutputPrograms>,
    pub samples: SampleCount,
    /// Prime camera depth with opaque and alpha-tested standard PBR draws.
    /// Applies to Forward and Forward+, including static lightmapped surfaces.
    pub depth_prepass: bool,
    pub camera_storage: CameraStorage,
}

impl PbrConfig {
    /// Reserve neutral material and environment maps and any needed depth fallback.
    pub const fn defaults(&self) -> Defaults {
        if self.shadows.enabled() {
            Defaults::Materials
        } else {
            Defaults::MaterialsAndUnshadowed
        }
    }

    /// Standard single-sample view for a display target.
    pub fn display(extent: [u32; 2], output: OutputPrograms) -> Self {
        Self {
            shader_assets: Default::default(),
            extent,
            clear_color: [0., 0., 0., 1.],
            shadows: DirectionalShadows::Disabled,
            output: Some(output),
            samples: SampleCount::X1,
            depth_prepass: false,
            camera_storage: CameraStorage::Transient,
        }
    }
}

/// Graph-local shadow inputs matching the prepared recipe's shadow setting.
#[derive(Clone, Copy, Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "one inline sun per view keeps graph recording allocation-free"
)]
pub enum SunShadows<'a> {
    Cascades([ShadowSource<'a>; CASCADE_COUNT]),
    Virtual(crate::passes::virtual_shadow::VirtualSun),
    Disabled(UnshadowedView),
}

pub struct PbrDrawInput<'a> {
    // Only produced by the mixed pipeline for a single-sample camera.
    receivers: Option<scene::ReceiverDepth>,
    pub(crate) occlusion: Option<crate::pipeline::occlusion::Frame<'a>>,
    pub(crate) water: Option<crate::passes::water::WaterFrame<'a>>,
    pub(crate) fog: Option<crate::passes::froxel::FogFrame<'a>>,
    pub(crate) world: Option<crate::world::Draw<'a>>,
    pub(crate) meadow: Option<crate::meadow::Resolved<'a>>,
    pub(crate) post: Option<crate::passes::post::PostProcessFrame<'a>>,
    #[cfg(feature = "vfx")]
    pub(crate) decals: Option<crate::vfx::DrawList<'a>>,
    pub(crate) forward_draws: Option<&'a ForwardDraws>,
    pub view: &'a PreparedView,
    pub lights: LocalLights<'a>,
    /// Geometry eligible to cast local light shadows, including offscreen objects.
    pub(crate) casters: &'a [Draw],
    pub(crate) rect_target: Option<rect_shadows::Targets<'a>>,
    pub materials: &'a [GraphMaterial],
    /// Draws with Opaque or Mask materials in submission order.
    pub opaque: &'a [Draw],
    /// Indexed draws with Blend materials, already ordered back to front.
    pub transparent: &'a [Draw],
    pub sun_shadows: SunShadows<'a>,
    /// Supply a graph-local target for [`CameraStorage::External`] or
    /// [`CameraStorage::PreUploaded`].
    pub camera_target: Option<BufferHandle>,
    /// Transforms referenced by the view's instance ranges.
    pub transforms: &'a [Transform],
}

impl<'a> PbrDrawInput<'a> {
    /// Attach the atlas chosen by the current Graph's history transaction.
    pub fn use_rect_shadow_history(&mut self, frame: &RectShadowFrame<'a>) {
        self.rect_target = Some(frame.targets);
    }
    /// Supply the same local lights to any of the standard PBR techniques.
    #[must_use]
    pub fn with_lights(mut self, lights: &'a [LocalLight]) -> Self {
        self.lights = LocalLights::new(lights);
        self
    }

    /// Select shadow input from the prepared view. Enabled shadows use a
    /// common caster list. Disabled shadows use the shared default depth.
    pub fn new(
        view: &'a PreparedView,
        materials: &'a [GraphMaterial],
        opaque: &'a [Draw],
        transparent: &'a [Draw],
        casters: &'a [Draw],
        defaults: DefaultViews,
    ) -> Result<Self, GraphError> {
        if view.virtual_input.is_some() {
            return Err(GraphError::invalid_input(
                "supply virtual sun via with_sun_shadows",
            ));
        }
        if view.shadow_matrices().is_some() {
            Ok(Self::with_cascades(
                view,
                materials,
                opaque,
                transparent,
                casters,
            ))
        } else {
            Ok(Self::with_sun_shadows(
                view,
                materials,
                opaque,
                transparent,
                casters,
                SunShadows::Disabled(defaults.unshadowed()?),
            ))
        }
    }

    /// Render all cascades to transient targets using the same caster list.
    /// Override `sun_shadows` for per-cascade culling or history reuse.
    pub fn with_cascades(
        view: &'a PreparedView,
        materials: &'a [GraphMaterial],
        opaque: &'a [Draw],
        transparent: &'a [Draw],
        casters: &'a [Draw],
    ) -> Self {
        Self::with_sun_shadows(
            view,
            materials,
            opaque,
            transparent,
            casters,
            SunShadows::Cascades(
                [ShadowSource::Render {
                    target: None,
                    casters,
                }; CASCADE_COUNT],
            ),
        )
    }

    /// Compose an advanced frame from per-cascade targets or reused shadow maps.
    pub fn with_sun_shadows(
        view: &'a PreparedView,
        materials: &'a [GraphMaterial],
        opaque: &'a [Draw],
        transparent: &'a [Draw],
        casters: &'a [Draw],
        sun_shadows: SunShadows<'a>,
    ) -> Self {
        Self {
            view,
            materials,
            opaque,
            transparent,
            sun_shadows,
            camera_target: None,
            lights: LocalLights::default(),
            casters,
            rect_target: None,
            transforms: &[],
            receivers: None,
            occlusion: None,
            forward_draws: None,
            water: None,
            fog: None,
            world: None,
            meadow: None,
            post: None,
            #[cfg(feature = "vfx")]
            decals: None,
        }
    }
}

/// Graph-local HDR and shadow images and the uploaded camera buffer.
#[derive(Clone, Copy, Debug)]
pub struct SceneImages {
    /// Frame-local token and direct sun response for the opaque surface.
    #[cfg(feature = "quality-capture")]
    pub quality: Option<[ImageHandle; 2]>,
    pub hdr: ImageHandle,
    /// Single-sample D32 at 1×. The 4× path resolves only color.
    pub depth: Option<ImageHandle>,
    /// Graph-local bend velocities for the visible blades, encoded in alpha.
    /// The split path reuses its material image. Forward shading supplies
    /// a coverage-tested image only when motion is consumed.
    pub meadow_motion: Option<ImageHandle>,
    pub shadows: Option<[ImageHandle; CASCADE_COUNT]>,
    pub camera: BufferHandle,
}

#[derive(Clone, Copy, Debug)]
pub struct FrameImages {
    pub hdr: ImageHandle,
    /// Single-sample D32 at 1×. The 4× path resolves only color.
    pub depth: Option<ImageHandle>,
    pub sdr: crate::passes::output::SdrImage,
    pub shadows: Option<[ImageHandle; CASCADE_COUNT]>,
    pub camera: BufferHandle,
}

impl SceneImages {
    pub(crate) fn with_sdr(self, sdr: crate::passes::output::SdrImage) -> FrameImages {
        FrameImages {
            hdr: self.hdr,
            depth: self.depth,
            shadows: self.shadows,
            camera: self.camera,
            sdr,
        }
    }
}
