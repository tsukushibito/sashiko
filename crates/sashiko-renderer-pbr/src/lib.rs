//! # Draw a frame
//!
//! Start with [`Renderer::headless`] for capture or the Windows window renderer
//! for display. Import the SDR transfer into [`pipeline::SceneAssets::with_output_programs`]
//! and the window camera curve into [`pipeline::SceneAssets::with_display_programs`].
//! Supply extracted objects to [`Frame::draw_scene`] and HUD
//! layers to [`Frame::draw_overlay`].
//! [`scene::Scene`] is optional. Use [`scene::Scene::instance_mut`] for one
//! object and [`scene::Scene::update_transforms`] for atomic batch motion.
//!
//! # Integrate with a host graph
//!
//! [`pipeline::RendererSetup`] prepares shared assets and multiple cameras.
//! Use [`pipeline::SceneAssets::add_model`] at load or replacement time, then
//! [`model::ModelInstance::draws`] to extract each camera's selected LOD.
//! [`pipeline::SceneRenderer::begin_host_frame`] records into a host graph.
//! Publish its receipt with [`pipeline::SceneRenderer::finish_host_submission`].
//! See the `two_views` and `mixed_post` examples.
//!
//! # Implement a drawing technique
//!
//! [Shared PBR inputs](pbr) are independent of [Graph passes](passes). A
//! [technique](techniques) combines passes for one view. The [pipeline] owns
//! scene preparation and chooses a technique for the view.
//!
//! Implement [`pipeline::ViewPipeline`] to plug into the shared view driver.
//! [`pipeline::GeometryDrawInput`] describes mixed-material geometry and
//! [`techniques::PbrDrawInput`] supplies classified draws to individual PBR recipes.
//! [`passes`] and [`core`] expose graph operands for custom passes.
//!
//! # Choosing a PBR recipe
//!
//! Select the standard technique through [`techniques::GeometryPipeline::new`] and reuse
//! the same frame API. Indexed draws are supported by each recipe. The table
//! shows the additional draw forms, MSAA and Program options.
//!
//! | Recipe | Samples | Opaque and masked | Shadow casters | Transparent | Programs |
//! | --- | --- | --- | --- | --- | --- |
//! | [`techniques::forward_plus::prepare_with_programs`] | 1× | Indexed | Indexed | Indexed | Custom Forward ABI |
//! | [`techniques::forward_plus::prepare`] | 1×, 4× | Indexed, indirect, instanced | Indexed, instanced | Indexed, instanced | Built in |
//!
//! Set [`pbr::SceneLimits::max_transforms`] to the required transform capacity.
//! Instanced draws may span multiple transform pages, and an opaque indirect group
//! can share one transform. Indexed draws
//! without transform operands keep their world-space vertex contract.
//! Transparent draws are supplied in back-to-front order. A 4× scene resolves
//! its color to a single-sample HDR image and has no scene depth output.
//! Set [`pbr::SceneLimits::max_local_lights`] to enable tile light culling.
//!
//! For HDR composition, add the scene and application passes to the same Graph
//! before adding the standard output stage. Drop or reset the frame Graph after
//! a recipe declaration fails, since a recipe can append more than one pass.

#![deny(unsafe_code)]

/// Shared graph, runtime and native interoperation APIs used by drawing passes.
pub use sashiko_renderer::{
    AssetCapacity, AssetPrepareError, CapacityRecovery, GraphCapacityError, GraphCapacityKind,
    PipelineResult, RuntimeCapacityError, camera, canvas, core, geometry, instance, inverse, mesh,
};

#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
pub mod acceleration;
mod color;
#[cfg(any(
    feature = "vulkan",
    feature = "webgpu",
    all(feature = "d3d12", windows)
))]
pub mod ddgi;
pub mod ddgi_sdf;
mod frame;
pub use frame::*;
pub mod material;
pub mod model;
pub mod passes;
pub mod pbr;
pub mod pipeline;
#[cfg(feature = "quality-capture")]
pub mod quality;
mod render_scale;
pub use render_scale::RenderScale;
pub mod meadow;
pub mod scene;
pub mod shader_assets;
mod shader_binaries;
pub mod techniques;
#[cfg(feature = "vfx")]
pub mod vfx;
pub mod view;
pub mod world;

#[cfg(all(test, any(feature = "vulkan", all(windows, feature = "d3d12"))))]
#[path = "../../sashiko-renderer/examples/support/validation.rs"]
mod validation;
