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

/// Scene adapter for host-defined instance extensions. Use [PlanarScene]
/// for a camera with an optional reflection.
pub struct WatercolorScene<E = (), C = WatercolorCamera>(
    PhantomData<fn() -> E>,
    PhantomData<fn() -> C>,
);

pub type PlanarScene<E = ()> = WatercolorScene<E, crate::PlanarCamera>;

impl<E: 'static, C: Copy + 'static> ViewScene for WatercolorScene<E, C> {
    type Camera = C;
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
            passes::reserve(self, p, extent, None)?;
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
/// Opt-in pipeline. The plain pipeline does not hold a second draw list
/// or register any reflection resources.
pub struct PlanarPipeline<E = ()> {
    base: WatercolorPipeline<E>,
    plane: passes::Mirror<E>,
}

impl<E> PlanarPipeline<E> {
    /// `extents` is the finite list of reflection image sizes available
    /// for per-frame selection. `classify` may inspect each current
    /// instance, including its host-defined surface.
    pub fn new(
        base: WatercolorPipeline<E>,
        programs: crate::PlanarPrograms,
        extents: &[[u32; 2]],
        max_sources: usize,
        max_surfaces: usize,
        classify: fn(&Instance<E>) -> crate::ReflectionRole,
    ) -> PipelineResult<Self> {
        if max_sources > base.limit || max_surfaces > base.limit {
            return Err("reflection limits exceed the scene capacity".into());
        }
        Ok(Self {
            base,
            plane: passes::Mirror::new(programs, extents, max_sources, max_surfaces, classify)?,
        })
    }
}

impl<E: 'static> ViewPipeline for PlanarPipeline<E> {
    type Scene = PlanarScene<E>;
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
            passes::reserve(&self.base, p, extent, Some(&self.plane))?;
        }
        Ok(())
    }
    fn initialize(&mut self, rt: &mut Runtime) -> PipelineResult<Option<FrameId>> {
        self.base.initialize(rt)
    }
    fn create_view(&self, camera: &CameraFor<Self::Scene>) -> PipelineResult<()> {
        camera.camera.base.check()?;
        self.plane.check(camera.camera.reflection.as_ref())?;
        Ok(())
    }
    fn check_object(
        &self,
        scene: Input<'_, Self::Scene>,
        obj: &Instance<E>,
    ) -> Result<(), GraphError> {
        self.base.check_object(scene, obj)
    }
    fn record(
        &mut self,
        g: &mut Graph,
        _: &mut (),
        camera: &CameraFor<Self::Scene>,
        scene: PreparedScene<'_, Self>,
    ) -> Result<(ViewImages, ()), GraphError> {
        let image = passes::planar(&mut self.base, g, camera, scene.input(), &mut self.plane)?;
        Ok((image, ()))
    }
    fn release(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        self.base.release(rt)
    }
}
