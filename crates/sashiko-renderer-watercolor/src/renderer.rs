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
    pub(crate) coverage: Option<fn(&Instance<E>) -> f32>,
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
            coverage: None,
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
            passes::reserve(self, p, extent, None, None)?;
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
            passes::reserve(&self.base, p, extent, Some(&self.plane), None)?;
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
        let image = passes::planar(
            &mut self.base,
            g,
            camera,
            scene.input(),
            &mut self.plane,
            None,
        )?;
        Ok((image, ()))
    }
    fn release(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        self.base.release(rt)
    }
}

/// Opt in to stable, adjacent instancing. No pages are allocated by the
/// standard pipelines. The surface receiver still uses its own program.
pub struct BatchPipeline<E> {
    inner: PlanarPipeline<E>,
    pages: passes::Pages,
}
impl<E> BatchPipeline<E> {
    /// Select the fraction of camera pixels kept per instance (0 to 1,
    /// clamped, NaN is opaque). Call after any `with_detail` setup.
    /// All surfaces share a screen-fixed 16×16 Bayer pattern. Shadow maps,
    /// reflected sources and the reflecting surface remain intact.
    pub fn with_dither(
        mut self,
        format: sashiko_renderer::core::program::ShaderFormat,
        read: impl FnMut(&str) -> PipelineResult<Vec<u8>>,
        coverage: fn(&Instance<E>) -> f32,
    ) -> PipelineResult<Self> {
        // Batching always uses points. Reuse the other prepared wash slot
        // for the matching variant, keeping the original for opaque views.
        self.inner.base.programs.wash =
            crate::programs::dither(format, read, self.pages.detail.as_deref())?;
        self.inner.base.coverage = Some(coverage);
        Ok(self)
    }

    /// Apply contact shading after paper. Positive instance tint alpha
    /// opts into receiving. The planar surface and clear color never receive.
    /// Radius is in world units and attenuation is a fraction per channel.
    pub fn with_contact(
        mut self,
        program: crate::ContactProgram,
        radius: f32,
        attenuation: [f32; 3],
    ) -> PipelineResult<Self> {
        if self.pages.detail.is_none()
            || !radius.is_finite()
            || radius <= 0.
            || !attenuation.iter().all(|c| (0.0..=1.0).contains(c))
        {
            return Err(
                "contact requires detail shading, positive radius and unit attenuation".into(),
            );
        }
        let [r, g, b] = attenuation;
        self.pages.contact = Some(Box::new(passes::Contact {
            program,
            parameters: [r, g, b, radius],
            lighting: Default::default(),
            tiles: sashiko_renderer::shadow_tiles::Workspace::new(0, None)?,
            screen: 1.,
        }));
        Ok(self)
    }

    /// Scale the short-range depth comparison independently of the proxies.
    pub fn with_valleys(mut self, strength: f32) -> PipelineResult<Self> {
        if !(0.0..=1.0).contains(&strength) {
            return Err("invalid depth contact gain".into());
        }
        self.pages
            .contact
            .as_mut()
            .ok_or("depth gain requires contact")?
            .screen = strength;
        Ok(self)
    }
    /// Attach a shared, mutable set of world-space proxies. Capacity bounds
    /// visible candidates, including proxies that cross the eye plane.
    pub fn with_capsules(
        mut self,
        capacity: usize,
        lighting: std::rc::Rc<std::cell::RefCell<crate::CapsuleLighting>>,
    ) -> PipelineResult<Self> {
        let c = self
            .pages
            .contact
            .as_mut()
            .ok_or("capsules require contact")?;
        c.tiles = sashiko_renderer::shadow_tiles::Workspace::new(capacity, None)?;
        c.lighting = lighting;
        Ok(self)
    }
    /// Use a hemisphere snapshot refreshed for each view.
    pub fn with_indirect(
        mut self,
        light: std::rc::Rc<std::cell::Cell<crate::Indirect>>,
    ) -> PipelineResult<Self> {
        if self.pages.detail.is_none() {
            return Err("indirect lighting requires detail pipeline".into());
        }
        self.pages.indirect = Some(light);
        Ok(self)
    }

    /// Add a second shadow map at the base map's resolution.
    pub fn with_detail(
        mut self,
        programs: crate::DetailPrograms,
        config: std::rc::Rc<std::cell::Cell<crate::NearShadow>>,
    ) -> PipelineResult<Self> {
        if self.inner.base.coverage.is_some() {
            return Err("configure detail before dither".into());
        }
        let mut draws = Vec::new();
        draws.try_reserve_exact(self.inner.base.limit)?;
        self.pages.detail = Some(Box::new(crate::detail::Detail {
            config,
            draws,
            program: programs.cast,
            inspection: programs.inspection,
        }));
        self.inner.base.programs.points = programs.wash;
        self.inner.plane.set_batch_program(programs.mirror);
        Ok(self)
    }

    /// Group opaque surfaces by mesh and paint. Use only when coplanar
    /// ties may be resolved in that order. Stable within each key.
    pub fn group_opaque(mut self) -> Self {
        self.pages.group = true;
        self
    }
}
impl<E> PlanarPipeline<E> {
    pub fn batched(mut self, programs: crate::BatchPrograms) -> PipelineResult<BatchPipeline<E>> {
        let pages = passes::Pages::new(self.base.limit)?;
        self.base.programs.shadow = programs.cast;
        self.base.programs.points = programs.wash;
        self.plane.set_batch_program(programs.mirror);
        Ok(BatchPipeline { inner: self, pages })
    }
}
impl<E: 'static> ViewPipeline for BatchPipeline<E> {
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
            passes::reserve(
                &self.inner.base,
                p,
                extent,
                Some(&self.inner.plane),
                Some(&self.pages),
            )?;
        }
        Ok(())
    }
    fn initialize(&mut self, rt: &mut Runtime) -> PipelineResult<Option<FrameId>> {
        self.inner.base.initialize(rt)
    }
    fn create_view(&self, camera: &CameraFor<Self::Scene>) -> PipelineResult<()> {
        camera.camera.base.check()?;
        self.inner.plane.check(camera.camera.reflection.as_ref())?;
        Ok(())
    }
    fn check_object(
        &self,
        scene: Input<'_, Self::Scene>,
        obj: &Instance<E>,
    ) -> Result<(), GraphError> {
        self.inner.base.check_object(scene, obj)
    }
    fn record(
        &mut self,
        g: &mut Graph,
        _: &mut (),
        camera: &CameraFor<Self::Scene>,
        scene: PreparedScene<'_, Self>,
    ) -> Result<(ViewImages, ()), GraphError> {
        let image = passes::planar(
            &mut self.inner.base,
            g,
            camera,
            scene.input(),
            &mut self.inner.plane,
            Some(&mut self.pages),
        )?;
        Ok((image, ()))
    }
    fn release(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        self.inner.base.release(rt)
    }
}
