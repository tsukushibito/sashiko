//! Transient targets for a single view. Both draw lists refer to the
//! original imported streams, pose and control maps.
use super::*;
use crate::{
    PlanarPrograms, PlanarReflection, ReflectionRole, WatercolorCamera, reflection::PLANE_BYTES,
};
use sashiko_renderer::{PipelineResult, instance::Instance};

const COLOR: &str = "watercolor reflection";
const DEPTH_MAP: &str = "watercolor reflection depth";
const CAMERA: &str = "watercolor reflected view";
const PLANE: &str = "watercolor plane";
const SURFACE: BufferDesc = BufferDesc {
    size: PLANE_BYTES as u64,
};

pub(crate) struct Mirror<E> {
    programs: PlanarPrograms,
    extents: Vec<[u32; 2]>,
    source_limit: usize,
    surface_limit: usize,
    sources: Vec<RasterDraw>,
    surfaces: Vec<RasterDraw>,
    classify: fn(&Instance<E>) -> ReflectionRole,
}

impl<E> Mirror<E> {
    pub(crate) fn set_batch_program(&mut self, program: ManagedRasterProgram) {
        self.programs.mirror = program;
    }
    pub(crate) fn new(
        programs: PlanarPrograms,
        sizes: &[[u32; 2]],
        source_limit: usize,
        surface_limit: usize,
        classify: fn(&Instance<E>) -> ReflectionRole,
    ) -> PipelineResult<Self> {
        if sizes.is_empty()
            || sizes.iter().any(|s| s.contains(&0))
            || source_limit == 0
            || surface_limit == 0
        {
            return Err("reflection requires nonempty extents and draw capacities".into());
        }
        let mut sources = Vec::new();
        let mut surfaces = Vec::new();
        sources.try_reserve_exact(source_limit)?;
        surfaces.try_reserve_exact(surface_limit)?;
        let mut extents = Vec::new();
        extents.try_reserve_exact(sizes.len())?;
        extents.extend_from_slice(sizes);
        Ok(Self {
            programs,
            extents,
            source_limit,
            surface_limit,
            sources,
            surfaces,
            classify,
        })
    }
    pub(crate) fn check(&self, plane: Option<&PlanarReflection>) -> Result<(), GraphError> {
        if plane.is_some_and(|p| !self.extents.contains(&p.extent)) {
            return Err(GraphError::invalid_input("unprepared reflection extent"));
        }
        Ok(())
    }
    pub(super) fn reserve(&self, p: &mut Preparation) -> Result<(), GraphError> {
        p.add_graph_requirements(GraphRequirements {
            resources: 2,
            passes: 2,
            accesses: 2,
            upload_bytes: LIT_BYTES + PLANE_BYTES,
            name_bytes: (PLANE.len() + CAMERA.len()) * 2,
            ..Default::default()
        })?;
        p.reserve_buffer(EXTENDED, 1)?;
        p.reserve_buffer(SURFACE, 1)?;
        let mut choices = Vec::with_capacity(self.extents.len());
        for &[w, h] in &self.extents {
            let mut choice = Preparation::new(p.frames_in_flight());
            choice.reserve_raster_pass(COLOR, SampleCount::X1, |pass| {
                pass.transient_attachment(COLOR, ImageDesc::rgba16_float(w, h))?;
                pass.transient_attachment(DEPTH_MAP, ImageDesc::depth32(w, h))?;
                pass.draws(&self.programs.mirror, self.source_limit)
            })?;
            choices.push(choice)
        }
        p.add_alternatives(&choices.iter().collect::<Vec<_>>())
    }
    pub(super) fn surfaces(&self) -> (&ManagedRasterProgram, usize) {
        (&self.programs.water, self.surface_limit)
    }

    pub(super) fn begin<'a>(
        &'a mut self,
        g: &mut Graph,
        view: &ViewData,
        camera: &WatercolorCamera,
        plane: &PlanarReflection,
    ) -> Result<Pass<'a, E>, GraphError> {
        self.check(Some(plane))?;
        let data = view.reflected(camera, plane)?;
        let mirror = g.buffer(CAMERA, EXTENDED)?;
        g.upload_non_index_buffer(CAMERA, mirror, 0, &data)?;
        let params = g.buffer(PLANE, SURFACE)?;
        g.upload_non_index_buffer(PLANE, params, 0, &plane.pack())?;
        let [w, h] = plane.extent;
        let color = target(g, COLOR, ImageDesc::rgba16_float(w, h))?;
        let depth = target(g, DEPTH_MAP, ImageDesc::depth32(w, h))?;
        self.sources.clear();
        self.surfaces.clear();
        Ok(Pass {
            source_count: 0,
            renderer: self,
            color,
            depth,
            mirror: BindingResource::Buffer {
                buffer: mirror,
                offset: 0,
                size: EXTENDED.size,
            },
            plane: BindingResource::Buffer {
                buffer: params,
                offset: 0,
                size: SURFACE.size,
            },
        })
    }
}

pub(super) struct Pass<'a, E> {
    source_count: usize,
    renderer: &'a mut Mirror<E>,
    color: ImageView,
    depth: ImageView,
    mirror: BindingResource,
    plane: BindingResource,
}
impl<E> Pass<'_, E> {
    pub(super) fn role(&self, obj: &Instance<E>) -> ReflectionRole {
        (self.renderer.classify)(obj)
    }
    pub(super) fn source(
        &mut self,
        page: Option<Binding>,
        extra: Option<Binding>,
        g: &mut Graph,
        inputs: [Binding; 5],
        mut draw: RasterDraw,
    ) -> Result<(), GraphError> {
        let p = &mut self.renderer;
        self.source_count += draw.instance_count as usize;
        capacity(self.source_count - 1, p.source_limit)?;
        let [_, map, sampler, shadow, compare] = inputs;
        let b = bindings([
            self.mirror,
            map.resource,
            sampler.resource,
            shadow.resource,
            compare.resource,
            self.plane,
        ]);
        draw.bindings = Some(if let Some(page) = page {
            let [a, b, c, d, e, f] = b;
            if let Some(t) = extra {
                g.raster_bindings(&p.programs.mirror, &[a, b, c, d, e, f, page, t])?
            } else {
                g.raster_bindings(&p.programs.mirror, &[a, b, c, d, e, f, page])?
            }
        } else {
            g.raster_bindings(&p.programs.mirror, &b)?
        });
        p.sources.push(draw);
        Ok(())
    }
    pub(super) fn surface(
        &mut self,
        g: &mut Graph,
        inputs: [Binding; 5],
        mut draw: RasterDraw,
    ) -> Result<(), GraphError> {
        let p = &mut self.renderer;
        capacity(p.surfaces.len(), p.surface_limit)?;
        let [a, b, c, d, e] = inputs;
        // b7 is reserved for the per-draw inline constants on D3D12.
        let resources = [
            a,
            b,
            c,
            d,
            e,
            Binding {
                group: 0,
                binding: 5,
                resource: self.plane,
            },
            Binding {
                group: 0,
                binding: 6,
                resource: Texture(self.color),
            },
            Binding {
                group: 0,
                binding: 8,
                resource: Sampler(SamplerDescriptor::LinearClamp),
            },
        ];
        draw.bindings = Some(g.raster_bindings(&p.programs.water, &resources)?);
        p.surfaces.push(draw);
        Ok(())
    }
    pub(super) fn reflect(&self, g: &mut Graph) -> Result<(), GraphError> {
        g.raster(
            COLOR,
            RasterAttachments {
                colors: &[attach(self.color, [0.; 4])],
                color_resolves: &[],
                depth: Some(attach(self.depth, 1.)),
            },
            |pass| pass.draw(&self.renderer.programs.mirror, self.renderer.sources.iter()),
        )?;
        Ok(())
    }
    pub(super) fn receivers(&self) -> (&ManagedRasterProgram, &[RasterDraw]) {
        (&self.renderer.programs.water, &self.renderer.surfaces)
    }
}

fn capacity(len: usize, limit: usize) -> Result<(), GraphError> {
    if len >= limit {
        return Err(GraphError::capacity_error(
            GraphCapacityKind::Draws,
            limit,
            len.checked_add(1),
        ));
    }
    Ok(())
}
