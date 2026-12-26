//! Public contract for independently implemented camera pipelines.
use crate::{
    PipelineResult,
    view::{CameraView, ViewImages},
};
use crate::{
    instance::{Geometry, Instance, MaterialSlot},
    mesh::FramePoses,
};
use sashiko_renderer_core::runtime::{FrameId, FrameSubmission, Runtime};
use sashiko_renderer_core::{
    capacity::Preparation,
    graph::{Graph, GraphError},
};
use std::cell::RefCell;
use std::num::NonZeroUsize;

/// The slot must resolve to an immutable binding during a frame borrow. Replacing
/// its layout or contents must change its revision. Unknown slots are errors.
pub trait MaterialBindings {
    fn revision(&self, slot: MaterialSlot) -> Result<u64, GraphError>;
}

/// A family of camera pipelines sharing a scene representation. The driver
/// borrows the original scene, never allocating a second per-frame object list.
pub trait ViewScene: 'static {
    type Camera: Copy;
    type Surface;
    type Materials: MaterialBindings;
    type Input<'a>: Copy;
    type Settings;
    fn geometry(input: Self::Input<'_>) -> Geometry<'_, Self::Surface, Self::Materials>;
    /// Reborrow this scene using the driver's cache when the host supplied none.
    fn with_poses<'a, 's: 'a>(
        input: Self::Input<'s>,
        poses: &'a RefCell<FramePoses>,
    ) -> Self::Input<'a>;
}

pub type CameraFor<S> = CameraView<<S as ViewScene>::Camera>;
pub type Input<'a, S> = <S as ViewScene>::Input<'a>;
pub type SceneGeometry<'a, S> =
    Geometry<'a, <S as ViewScene>::Surface, <S as ViewScene>::Materials>;

/// Ready-to-use scene for pipelines that only need geometry and a material table.
pub struct GeometryScene<M, E = ()>(std::marker::PhantomData<(M, E)>);

impl<M: MaterialBindings + 'static, E: 'static> ViewScene for GeometryScene<M, E> {
    type Camera = crate::camera::Camera;
    type Surface = E;
    type Materials = M;
    type Input<'a> = Geometry<'a, E, M>;
    type Settings = ();
    fn geometry(input: Self::Input<'_>) -> Geometry<'_, E, M> {
        input
    }
    fn with_poses<'a, 's: 'a>(
        input: Self::Input<'s>,
        poses: &'a RefCell<FramePoses>,
    ) -> Self::Input<'a> {
        if input.streams.poses.is_some() {
            input
        } else {
            input.with_poses(poses)
        }
    }
}

/// Pairings and revisions checked for this pipeline type by the frame driver.
pub struct PreparedScene<'a, P: ViewPipeline + ?Sized> {
    pub(super) input: Input<'a, P::Scene>,
    pub(super) pipeline: std::marker::PhantomData<fn(&P)>,
}
impl<'a, P: ViewPipeline + ?Sized> PreparedScene<'a, P> {
    pub fn input(&self) -> Input<'a, P::Scene> {
        self.input
    }
}

/// Implement in the application crate. State is allocated at view registration.
/// Updates own any provisional leases and cancel on drop before acceptance.
pub trait ViewPipeline {
    type Scene: ViewScene;
    type State;
    type Update;

    fn reserve(
        &self,
        preparation: &mut Preparation,
        extent: [u32; 2],
        views: NonZeroUsize,
    ) -> Result<(), GraphError>;
    fn initialize(&mut self, _runtime: &mut Runtime) -> PipelineResult<Option<FrameId>> {
        Ok(None)
    }
    /// Update execution policy without changing the prepared layout or resource bounds.
    fn configure(&mut self, _settings: &<Self::Scene as ViewScene>::Settings) {}

    /// Switch among extents reserved by this pipeline at preparation.
    fn select_extent(&mut self, _extent: [u32; 2]) -> Result<(), GraphError> {
        Err(GraphError::invalid_input(
            "pipeline has a fixed view extent",
        ))
    }
    /// Validate changing per-frame inputs once per binding.
    fn check_scene(&self, _input: Input<'_, Self::Scene>) -> Result<(), GraphError> {
        Ok(())
    }

    /// Validate the mesh/material pairing only. Object transforms and tint may vary per frame.
    fn check_object(
        &self,
        scene: Input<'_, Self::Scene>,
        object: &Instance<<Self::Scene as ViewScene>::Surface>,
    ) -> Result<(), GraphError>;
    fn create_view(&self, camera: &CameraFor<Self::Scene>) -> PipelineResult<Self::State>;
    /// Reset temporal reuse after a discontinuity in this camera. Keep prepared storage.
    fn camera_cut(&mut self, _state: &mut Self::State) -> PipelineResult<()> {
        Ok(())
    }
    fn record(
        &mut self,
        graph: &mut Graph,
        state: &mut Self::State,
        camera: &CameraFor<Self::Scene>,
        scene: PreparedScene<'_, Self>,
    ) -> Result<(ViewImages, Self::Update), GraphError>;
    /// Verify any graph-bound transaction prior to handing work to the Runtime.
    fn check_submission(
        &self,
        _state: &Self::State,
        _update: &Self::Update,
        _graph_id: u64,
    ) -> PipelineResult<()> {
        Ok(())
    }
    /// Publish provisional state after GPU acceptance. Stateless pipelines use the default.
    /// On error retain everything needed to retry with the same receipt.
    fn accept(
        &mut self,
        _state: &mut Self::State,
        _update: &mut Self::Update,
        _submission: &FrameSubmission,
    ) -> PipelineResult<()> {
        Ok(())
    }
    fn release_view(
        &mut self,
        _state: &mut Self::State,
        _runtime: &mut Runtime,
    ) -> PipelineResult<()> {
        Ok(())
    }
    fn release(&mut self, _runtime: &mut Runtime) -> PipelineResult<()> {
        Ok(())
    }
}
