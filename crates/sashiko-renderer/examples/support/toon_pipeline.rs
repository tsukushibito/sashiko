//! Application implementation using the public asset and Graph APIs.
use sashiko_renderer::{
    PipelineResult,
    core::{
        capacity::Preparation,
        graph::{
            Attachment, Graph, GraphError, ImageDesc, LoadOp, RasterAttachments, RasterDraw,
            RasterParameters, SampleCount, StoreOp,
        },
        program::ManagedRasterProgram,
    },
    instance::{Instance, MaterialSlot, MaterialTable},
    mesh::Meshes,
    pipeline::{CameraFor, GeometryScene, Input, PreparedScene, ViewPipeline, ViewScene},
    view::{Matrix4, ViewImages, multiply},
};
use std::{marker::PhantomData, num::NonZeroUsize};

/// An independent palette. Each channel is quantized to four levels by the fragment.
pub struct ToonMaterial {
    pub color: [f32; 4],
}

/// The same pass can also consume a host's existing scene through a small adapter.
pub trait ToonScene: ViewScene {
    fn color(materials: &Self::Materials, slot: MaterialSlot) -> Result<[f32; 4], GraphError>;
    fn projection(camera: &Self::Camera) -> Matrix4;
}

impl<E: 'static> ToonScene for GeometryScene<MaterialTable<ToonMaterial>, E> {
    fn color(materials: &Self::Materials, slot: MaterialSlot) -> Result<[f32; 4], GraphError> {
        Ok(materials.get(slot)?.color)
    }
    fn projection(camera: &Self::Camera) -> Matrix4 {
        camera.clip_from_world()
    }
}

const COLOR_TARGET: &str = "toon color";
const DEPTH_TARGET: &str = "toon depth";
const GEOMETRY_PASS: &str = "toon";

pub struct ToonPipeline<S> {
    scene: PhantomData<fn() -> S>,
    program: ManagedRasterProgram,
    draws: Vec<RasterDraw>,
    limit: usize,
}
impl<S: ToonScene> ToonPipeline<S> {
    pub fn new(program: ManagedRasterProgram, limit: usize) -> Self {
        Self {
            program,
            draws: Vec::with_capacity(limit),
            limit,
            scene: PhantomData,
        }
    }
}

impl<S: ToonScene> ViewPipeline for ToonPipeline<S> {
    type Scene = S;
    type State = ();
    type Update = ();
    fn reserve(
        &self,
        p: &mut Preparation,
        [w, h]: [u32; 2],
        views: NonZeroUsize,
    ) -> Result<(), GraphError> {
        for _ in 0..views.get() {
            Meshes::reserve_imports(p, self.limit)?;
            p.reserve_raster_pass(GEOMETRY_PASS, SampleCount::X1, |pass| {
                pass.transient_attachment(COLOR_TARGET, ImageDesc::rgba16_float(w, h))?;
                pass.transient_attachment(DEPTH_TARGET, ImageDesc::depth32(w, h))?;
                pass.draws(&self.program, self.limit)
            })?;
        }
        Ok(())
    }
    fn create_view(&self, _: &CameraFor<S>) -> PipelineResult<()> {
        Ok(())
    }
    fn check_object(
        &self,
        scene: Input<'_, S>,
        object: &Instance<S::Surface>,
    ) -> Result<(), GraphError> {
        let geometry = S::geometry(scene);
        S::color(geometry.materials, object.material)?;
        geometry
            .streams
            .meshes()
            .check_layout(object.mesh, &self.program)
    }
    fn record(
        &mut self,
        g: &mut Graph,
        _: &mut (),
        camera: &CameraFor<S>,
        scene: PreparedScene<'_, Self>,
    ) -> Result<(ViewImages, ()), GraphError> {
        let scene = S::geometry(scene.input());
        if scene.objects.len() > self.limit {
            return Err(GraphError::invalid_input("toon draw capacity exceeded"));
        }
        self.draws.clear();
        let vp = S::projection(&camera.camera);
        for obj in scene.objects.iter().filter(|obj| obj.camera_visible) {
            let mesh = obj.import_mesh(g, scene.streams)?;
            let color = S::color(scene.materials, obj.material)?;
            let clip = multiply(vp, obj.transform.columns());
            let tint = std::array::from_fn(|i| obj.tint[i] * color[i]);
            self.draws.push(RasterDraw {
                bindings: None,
                secondary_vertices: None,
                vertices: mesh.vertices,
                indices: mesh.indices,
                first_index: mesh.first_index,
                index_count: mesh.index_count,
                instance_count: 1,
                parameters: RasterParameters::new(clip, tint)?.into(),
            });
        }
        let [w, h] = camera.extent;
        let color = g.image(COLOR_TARGET, ImageDesc::rgba16_float(w, h))?;
        let depth = g.image(DEPTH_TARGET, ImageDesc::depth32(w, h))?;
        g.raster(
            GEOMETRY_PASS,
            RasterAttachments {
                colors: &[Attachment {
                    view: g.image_view(color, 0, 0)?,
                    load: LoadOp::Clear([0.; 4]),
                    store: StoreOp::Store,
                }],
                color_resolves: &[],
                depth: Some(Attachment {
                    view: g.image_view(depth, 0, 0)?,
                    load: LoadOp::Clear(1.),
                    store: StoreOp::Store,
                }),
            },
            |pass| {
                for &draw in &self.draws {
                    pass.draw(&self.program, [draw])?;
                }
                Ok(())
            },
        )?;
        Ok((
            ViewImages {
                color,
                depth: Some(depth),
            },
            (),
        ))
    }
}
