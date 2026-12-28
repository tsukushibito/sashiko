//! Shadow, MRT wash, depth-aware reduction, separable filters and paper.
use crate::{
    WatercolorMaterials, WatercolorPipeline, WatercolorScene,
    frame::{self, LIT_BYTES, VIEW_BYTES, ViewData},
};
use BindingResource::{ImageView as Texture, Sampler};
use sashiko_renderer::{
    core::{
        capacity::{GraphRequirements, Preparation},
        graph::{
            Attachment, Binding, BindingResource, BufferDesc, BufferHandle, Graph,
            GraphCapacityKind, GraphError, ImageDesc, ImageView, LoadOp, RasterAttachments,
            RasterConstants, RasterDraw, SampleCount, StoreOp,
        },
        program::{ManagedRasterProgram, SamplerDescriptor},
    },
    instance::Geometry,
    mesh::Meshes,
    pipeline::CameraFor,
    view::ViewImages,
};

const VIEW: &str = "watercolor view";
const BUFFER: BufferDesc = BufferDesc {
    size: VIEW_BYTES as u64,
};
const EXTENDED: BufferDesc = BufferDesc {
    size: LIT_BYTES as u64,
};
const MAP: &str = "watercolor control";
const SHADOW: &str = "watercolor shadow";
const WASH: &str = "watercolor wash";
const CONTROL: &str = "watercolor masks";
const DEPTH: &str = "watercolor depth";
const PAPER: &str = "watercolor paper";

#[derive(Clone, Copy)]
struct Filter {
    gaussian: &'static str,
    bleed: &'static str,
}
const REDUCE: Filter = Filter {
    gaussian: "watercolor edge source",
    bleed: "watercolor reduce",
};
const X: Filter = Filter {
    gaussian: "watercolor blur x",
    bleed: "watercolor bleed x",
};
const Y: Filter = Filter {
    gaussian: "watercolor blur y",
    bleed: "watercolor bleed y",
};

fn half([w, h]: [u32; 2]) -> ImageDesc {
    ImageDesc::rgba16_float(w.div_ceil(2), h.div_ceil(2))
}

pub fn reserve<E>(
    renderer: &WatercolorPipeline<E>,
    p: &mut Preparation,
    size: [u32; 2],
) -> Result<(), GraphError> {
    let [w, h] = size;
    let programs = &renderer.programs;
    let limit = renderer.limit;
    let side = renderer.shadow_side;
    Meshes::reserve_imports(p, limit)?;
    p.add_graph_requirements(GraphRequirements::imports(MAP, limit, 1)?)?;
    p.add_graph_requirements(GraphRequirements {
        resources: 1,
        passes: 1,
        accesses: 1,
        upload_bytes: LIT_BYTES,
        name_bytes: VIEW.len() * 2,
        ..Default::default()
    })?;
    p.reserve_buffer(BUFFER, 1)?;
    p.reserve_buffer(EXTENDED, 1)?;
    for sampler in [
        SamplerDescriptor::NearestClamp,
        SamplerDescriptor::LinearClamp,
        SamplerDescriptor::LinearRepeat,
    ] {
        p.reserve_sampler(sampler);
    }
    p.reserve_raster_pass(SHADOW, SampleCount::X1, |pass| {
        pass.transient_attachment(SHADOW, ImageDesc::depth32(side, side))?;
        pass.draws(&programs.shadow, limit)
    })?;
    // The two wash programs are mutually exclusive in a view.
    let wash = |program: &ManagedRasterProgram| -> Result<_, GraphError> {
        let mut choice = Preparation::new(p.frames_in_flight());
        choice.reserve_raster_pass(WASH, SampleCount::X1, |pass| {
            pass.transient_attachment(WASH, ImageDesc::rgba16_float(w, h))?;
            pass.transient_attachment(CONTROL, ImageDesc::rgba8(w, h))?;
            pass.transient_attachment(DEPTH, ImageDesc::depth32(w, h))?;
            pass.draws(program, limit)
        })?;
        Ok(choice)
    };
    p.add_alternatives(&[&wash(&programs.wash)?, &wash(&programs.points)?])?;
    for (filter, program) in [
        (REDUCE, &programs.reduce),
        (X, &programs.horizontal),
        (Y, &programs.vertical),
    ] {
        p.reserve_raster_pass(filter.bleed, SampleCount::X1, |pass| {
            pass.transient_attachment(filter.gaussian, half(size))?;
            pass.transient_attachment(filter.bleed, half(size))?;
            pass.draws(program, 1)
        })?;
    }
    p.reserve_raster_pass(PAPER, SampleCount::X1, |pass| {
        pass.transient_attachment(PAPER, ImageDesc::rgba16_float(w, h))?;
        pass.draws(&programs.paper, 1)
    })
}

fn bindings<const N: usize>(resources: [BindingResource; N]) -> [Binding; N] {
    std::array::from_fn(|i| Binding {
        group: 0,
        binding: i as u32,
        resource: resources[i],
    })
}
fn uniform(buffer: BufferHandle) -> BindingResource {
    BindingResource::Buffer {
        buffer,
        offset: 0,
        size: BUFFER.size,
    }
}
fn attach<T>(view: ImageView, value: T) -> Attachment<T> {
    Attachment {
        view,
        load: LoadOp::Clear(value),
        store: StoreOp::Store,
    }
}
fn target(g: &mut Graph, name: &str, desc: ImageDesc) -> Result<ImageView, GraphError> {
    let image = g.image(name, desc)?;
    g.image_view(image, 0, 0)
}

struct Layers {
    first: ImageView,
    second: ImageView,
}

impl Filter {
    fn record(
        self,
        g: &mut Graph,
        program: &ManagedRasterProgram,
        size: [u32; 2],
        buffer: BufferHandle,
        input: &Layers,
        depth: ImageView,
    ) -> Result<Layers, GraphError> {
        let first = target(g, self.gaussian, half(size))?;
        let second = target(g, self.bleed, half(size))?;
        let inputs = bindings([
            uniform(buffer),
            Texture(input.first),
            Texture(input.second),
            Texture(depth),
            Sampler(SamplerDescriptor::NearestClamp),
        ]);
        g.raster(
            self.bleed,
            RasterAttachments {
                colors: &[attach(first, [0.; 4]), attach(second, [0.; 4])],
                color_resolves: &[],
                depth: None,
            },
            |pass| pass.draw_fullscreen(program, &inputs, RasterConstants::default()),
        )?;
        Ok(Layers { first, second })
    }
}

pub fn record<E: 'static>(
    renderer: &mut WatercolorPipeline<E>,
    g: &mut Graph,
    camera: &CameraFor<WatercolorScene<E>>,
    scene: Geometry<'_, E, WatercolorMaterials>,
) -> Result<ViewImages, GraphError> {
    let WatercolorPipeline {
        programs,
        limit,
        shadow_side,
        neutral,
        casts,
        washes,
        ..
    } = renderer;
    if scene.objects.len() > *limit {
        return Err(GraphError::capacity_error(
            GraphCapacityKind::Draws,
            *limit,
            Some(scene.objects.len()),
        ));
    }
    let neutral = neutral
        .as_ref()
        .ok_or_else(|| GraphError::invalid_input("watercolor pipeline is not initialized"))?;
    let size = camera.extent;
    let [w, h] = size;
    let data = ViewData::pack(&camera.camera, size, *shadow_side)?;
    let points = &camera.camera.points;
    let (program, desc) = if points.is_empty() {
        (&programs.wash, BUFFER)
    } else {
        (&programs.points, EXTENDED)
    };
    let view = g.buffer(VIEW, desc)?;
    if points.is_empty() {
        g.upload_non_index_buffer(VIEW, view, 0, &data.bytes)?;
    } else {
        g.upload_non_index_buffer(VIEW, view, 0, &data.with_points(points))?;
    }
    let wash_view = BindingResource::Buffer {
        buffer: view,
        offset: 0,
        size: desc.size,
    };
    let shadow = target(g, SHADOW, ImageDesc::depth32(*shadow_side, *shadow_side))?;

    // Import posed geometry just once, even when both raster passes use it.
    casts.clear();
    washes.clear();
    for obj in scene.objects {
        let cast = obj.casts_shadow && camera.camera.settings.shadows > 0.;
        if !obj.camera_visible && !cast {
            continue;
        }
        let mesh = obj.import_mesh(g, scene.streams)?;
        let draw = RasterDraw {
            vertices: mesh.vertices,
            secondary_vertices: None,
            indices: mesh.indices,
            first_index: mesh.first_index,
            index_count: mesh.index_count,
            instance_count: 1,
            bindings: None,
            parameters: RasterConstants::default(),
        };
        if cast {
            casts.push(RasterDraw {
                parameters: data.shadow(obj)?,
                ..draw
            });
        }
        if obj.camera_visible {
            let paint = scene.materials.get(obj.material)?;
            let map = paint.control.as_ref().unwrap_or(neutral);
            let image = g.import_image(MAP, map.image().snapshot())?;
            let inputs = bindings([
                wash_view,
                Texture(g.image_view(image, 0, 0)?),
                Sampler(SamplerDescriptor::LinearRepeat),
                Texture(shadow),
                Sampler(SamplerDescriptor::NearestClamp),
            ]);
            washes.push(RasterDraw {
                bindings: Some(g.raster_bindings(program, &inputs)?),
                parameters: frame::paint(obj, paint)?,
                ..draw
            });
        }
    }
    g.raster(
        SHADOW,
        RasterAttachments {
            colors: &[],
            color_resolves: &[],
            depth: Some(attach(shadow, 1.)),
        },
        |pass| pass.draw(&programs.shadow, casts.iter()),
    )?;

    let wash = Layers {
        first: target(g, WASH, ImageDesc::rgba16_float(w, h))?,
        second: target(g, CONTROL, ImageDesc::rgba8(w, h))?,
    };
    let depth = target(g, DEPTH, ImageDesc::depth32(w, h))?;
    let [r, green, b] = camera.camera.settings.paper;
    g.raster(
        WASH,
        RasterAttachments {
            colors: &[
                attach(wash.first, [r, green, b, 0.]),
                attach(wash.second, [0.5, 0.5, 0., 128. / 255.]),
            ],
            color_resolves: &[],
            depth: Some(attach(depth, 1.)),
        },
        |pass| pass.draw(program, washes.iter()),
    )?;

    let reduced = REDUCE.record(g, &programs.reduce, size, view, &wash, depth)?;
    let h_pass = X.record(g, &programs.horizontal, size, view, &reduced, depth)?;
    let filtered = Y.record(g, &programs.vertical, size, view, &h_pass, depth)?;
    let inputs = bindings([
        uniform(view),
        Texture(wash.first),
        Texture(wash.second),
        Texture(depth),
        Texture(filtered.first),
        Texture(filtered.second),
        Sampler(SamplerDescriptor::LinearClamp),
        Sampler(SamplerDescriptor::NearestClamp),
        Texture(reduced.second),
    ]);
    let color = target(g, PAPER, ImageDesc::rgba16_float(w, h))?;
    g.raster(
        PAPER,
        RasterAttachments {
            colors: &[attach(color, [0.; 4])],
            color_resolves: &[],
            depth: None,
        },
        |pass| pass.draw_fullscreen(&programs.paper, &inputs, RasterConstants::default()),
    )?;
    Ok(ViewImages {
        color: color.image(),
        depth: Some(depth.image()),
    })
}
