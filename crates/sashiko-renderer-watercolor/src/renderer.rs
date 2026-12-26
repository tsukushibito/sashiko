use crate::{ControlMap, WatercolorCamera, WatercolorMaterials, WatercolorPrograms, passes};
use sashiko_renderer::{
    PipelineResult,
    core::{
        capacity::Preparation,
        graph::{Graph, GraphError, GraphPool, RasterDraw},
        runtime::{FrameId, Runtime},
    },
    instance::{Geometry, Instance},
    mesh::FramePoses,
    pipeline::{CameraFor, GeometryScene, Input, PreparedScene, ViewPipeline, ViewScene},
    view::ViewImages,
};
use std::{cell::RefCell, marker::PhantomData, num::NonZeroUsize};

/// Scene adapter for host-defined instance extensions. The watercolor passes
/// use only shared instance fields and do not interpret `E`.
pub struct WatercolorScene<E = ()>(PhantomData<fn() -> E>);

impl<E: 'static> ViewScene for WatercolorScene<E> {
    type Camera = WatercolorCamera;
    type Surface = E;
    type Materials = WatercolorMaterials;
    type Input<'a> = Geometry<'a, E, WatercolorMaterials>;
    type Settings = ();
    fn geometry(input: Self::Input<'_>) -> Self::Input<'_> {
        input
    }
    fn with_poses<'a, 's: 'a>(
        input: Self::Input<'s>,
        poses: &'a RefCell<FramePoses>,
    ) -> Self::Input<'a> {
        GeometryScene::<WatercolorMaterials, E>::with_poses(input, poses)
    }
}

/// Independent, stateless camera pipeline with a bounded per-view draw list.
/// Reserve meshes, poses and any user control uploads separately.
pub struct WatercolorPipeline<E = ()> {
    pub(crate) programs: WatercolorPrograms,
    pub(crate) limit: usize,
    pub(crate) shadow_side: u32,
    pub(crate) neutral: Option<ControlMap>,
    pub(crate) casts: Vec<RasterDraw>,
    pub(crate) washes: Vec<RasterDraw>,
    marker: PhantomData<fn() -> E>,
}

impl<E> WatercolorPipeline<E> {
    /// `max_objects` counts all input instances, including shadow-only ones.
    pub fn new(
        programs: WatercolorPrograms,
        max_objects: usize,
        shadow_side: u32,
    ) -> PipelineResult<Self> {
        if max_objects == 0 || shadow_side == 0 {
            return Err("watercolor needs nonzero object and shadow capacity".into());
        }
        let mut casts = Vec::new();
        let mut washes = Vec::new();
        casts.try_reserve_exact(max_objects)?;
        washes.try_reserve_exact(max_objects)?;
        Ok(Self {
            programs,
            limit: max_objects,
            shadow_side,
            neutral: None,
            casts,
            washes,
            marker: PhantomData,
        })
    }
}

impl<E: 'static> ViewPipeline for WatercolorPipeline<E> {
    type Scene = WatercolorScene<E>;
    type State = ();
    type Update = ();

    fn reserve(
        &self,
        p: &mut Preparation,
        extent: [u32; 2],
        views: NonZeroUsize,
    ) -> Result<(), GraphError> {
        ControlMap::reserve_upload(p, [1, 1])?;
        for _ in 0..views.get() {
            passes::reserve(self, p, extent)?;
        }
        Ok(())
    }
    fn initialize(&mut self, rt: &mut Runtime) -> PipelineResult<Option<FrameId>> {
        if self.neutral.is_some() {
            return Ok(None);
        }
        let mut pool = GraphPool::new(rt.limits().graph, 1)?;
        let (id, map) = ControlMap::upload(rt, &mut pool, [1, 1], &[128; 4])?;
        self.neutral = Some(map);
        Ok(Some(id))
    }
    fn create_view(&self, camera: &CameraFor<Self::Scene>) -> PipelineResult<()> {
        camera.camera.check()?;
        Ok(())
    }

    fn check_object(
        &self,
        scene: Input<'_, Self::Scene>,
        obj: &Instance<E>,
    ) -> Result<(), GraphError> {
        scene.materials.get(obj.material)?.check()?;
        scene
            .streams
            .meshes()
            .check_layout(obj.mesh, &self.programs.wash)
    }

    fn record(
        &mut self,
        g: &mut Graph,
        _: &mut (),
        camera: &CameraFor<Self::Scene>,
        scene: PreparedScene<'_, Self>,
    ) -> Result<(ViewImages, ()), GraphError> {
        Ok((passes::record(self, g, camera, scene.input())?, ()))
    }

    fn release(&mut self, _: &mut Runtime) -> PipelineResult<()> {
        self.neutral = None;
        Ok(())
    }
}
