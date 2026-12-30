//! Shadow, MRT wash, depth-aware reduction, separable filters and paper.
mod mirror;
use crate::{
    PlanarReflection, PlanarScene, ReflectionRole, WatercolorCamera, WatercolorMaterials,
    WatercolorPipeline, WatercolorScene,
    frame::{self, LIT_BYTES, VIEW_BYTES, ViewData},
};
use BindingResource::{ImageView as Texture, Sampler};
pub(crate) use mirror::Mirror;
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

const PAGE_LEN: usize = 64;
const STRIDE: usize = 192;
pub(crate) const PAGE_BYTES: usize = PAGE_LEN * STRIDE;
const INSTANCES: &str = "watercolor instances";
const NEAR: &str = "watercolor near";
const CONTACT: &str = "watercolor contact";
use sashiko_renderer::{geometry::ShadowCapsule, shadow_tiles::Workspace};
/// World-space proxies and the relative weights of directional and local light.
/// An isotropic sky always contributes a unit of weight.
#[derive(Default)]
pub struct CapsuleLighting {
    pub shapes: Vec<ShadowCapsule>,
    pub footprints: Vec<Footprint>,
    pub sun: f32,
    pub lamps: f32,
}
/// Axis-aligned world-space volume for a stationary receiver contact.
#[derive(Clone, Copy, Debug)]
pub struct Footprint {
    center: [f32; 3],
    radii: [f32; 3],
    strength: f32,
}
impl Footprint {
    pub fn new(center: [f32; 3], radii: [f32; 3], strength: f32) -> Result<Self, GraphError> {
        if !center.iter().all(|v| v.is_finite())
            || !radii
                .iter()
                .all(|v| v.is_finite() && v.recip().is_normal() && *v > 0.)
            || !(0.0..=1.).contains(&strength)
        {
            return Err(GraphError::invalid_input("invalid contact volume"));
        }
        Ok(Self {
            center,
            radii,
            strength,
        })
    }
    fn project(
        &self,
        matrix: &[[f32; 4]; 4],
    ) -> Option<sashiko_renderer::shadow_tiles::TileRecord> {
        if self.strength == 0. {
            return None;
        }
        let corner =
            |k| std::array::from_fn(|i| f64::from(self.center[i]) + k * f64::from(self.radii[i]));
        let bounds = sashiko_renderer::shadow_tiles::box_tiles(corner(-1.), corner(1.), matrix)?;
        let [x, y, z] = self.center;
        let [a, b, c] = self.radii.map(f32::recip);
        Some(sashiko_renderer::shadow_tiles::TileRecord {
            bounds,
            texels: [[x, y, z, -self.strength], [a, b, c, 0.], [0.; 4]],
        })
    }
}
impl CapsuleLighting {
    fn direction(&self, p: [f32; 3], camera: &WatercolorCamera) -> [f32; 4] {
        let mut sum = [0.; 3];
        let mut total = 1.;
        let mut add = |d: [f32; 3], w: f32| {
            let length = d[0].hypot(d[1]).hypot(d[2]);
            if length > 1e-5 {
                for i in 0..3 {
                    sum[i] += w * d[i] / length;
                }
                total += w;
            }
        };
        add(camera.light.direction, self.sun);
        for pair in camera
            .points
            .rows
            .as_chunks::<2>()
            .0
            .iter()
            .take(camera.points.len())
        {
            let d: [f32; 3] = std::array::from_fn(|i| pair[0][i] - p[i]);
            let d2 = d.into_iter().map(|x| x * x).sum::<f32>();
            let reach = (1. - d2 * pair[0][3]).max(0.);
            let [r, g, b, _] = pair[1];
            add(
                d,
                self.lamps * reach * reach * (0.2126 * r + 0.7152 * g + 0.0722 * b) / (1. + d2),
            );
        }
        let [x, y, z] = sum;
        let len = x.hypot(y).hypot(z);
        if len < 1e-5 {
            return [0.; 4];
        }
        [x / len, y / len, z / len, (len / total).min(1.)]
    }
}
pub(crate) struct Contact {
    pub lighting: std::rc::Rc<std::cell::RefCell<CapsuleLighting>>,
    pub tiles: Workspace,
    pub screen: f32,
    pub program: crate::ContactProgram,
    pub parameters: [f32; 4],
}
pub(crate) struct Pages {
    pub contact: Option<Box<Contact>>,
    bytes: Vec<u8>,
    order: crate::cache::Cache,
    pub(crate) group: bool,
    pub(crate) indirect: Option<std::rc::Rc<std::cell::Cell<crate::Indirect>>>,
    pub(crate) detail: Option<Box<crate::detail::Detail>>,
}
impl Pages {
    pub(crate) fn new(limit: usize) -> sashiko_renderer::PipelineResult<Self> {
        let n = limit
            .div_ceil(PAGE_LEN)
            .checked_mul(PAGE_BYTES)
            .ok_or("instance bytes overflow")?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(n)?;
        bytes.resize(n, 0);
        let order = crate::cache::Cache::new(limit)?;
        Ok(Self {
            bytes,
            order,
            group: false,
            contact: None,
            indirect: None,
            detail: None,
        })
    }
    fn desc(&self) -> BufferDesc {
        BufferDesc {
            size: self.bytes.len() as u64,
        }
    }
    fn reserve(&self, p: &mut Preparation) -> Result<(), GraphError> {
        p.add_graph_requirements(GraphRequirements {
            resources: 1,
            passes: 1,
            accesses: 1,
            upload_bytes: self.bytes.len(),
            name_bytes: 2 * INSTANCES.len(),
            ..Default::default()
        })?;
        p.reserve_buffer(self.desc(), 1)
    }
}
fn compatible<E>(
    a: &sashiko_renderer::instance::Instance<E>,
    b: &sashiko_renderer::instance::Instance<E>,
) -> bool {
    a.mesh == b.mesh
        && a.pose == b.pose
        && a.index_range == b.index_range
        && a.material == b.material
        && a.camera_visible == b.camera_visible
        && a.casts_shadow == b.casts_shadow
}
fn first(value: RasterConstants, index: usize) -> Result<RasterConstants, GraphError> {
    let mut words = [0; 32];
    let len = value.words().len();
    words[..len].copy_from_slice(value.words());
    words[0] = ((index % PAGE_LEN) as f32).to_bits();
    RasterConstants::new(&words[..len])
}

pub fn reserve<E>(
    renderer: &WatercolorPipeline<E>,
    p: &mut Preparation,
    size: [u32; 2],
    plane: Option<&Mirror<E>>,
    pages: Option<&Pages>,
) -> Result<(), GraphError> {
    let [w, h] = size;
    if let Some(pages) = pages {
        pages.reserve(p)?;
        if let Some(c) = &pages.contact {
            p.add_graph_requirements(GraphRequirements {
                resources: 1,
                passes: 1,
                accesses: 1,
                upload_bytes: VIEW_BYTES + c.tiles.bytes.len(),
                name_bytes: 4 * CONTACT.len(),
                ..Default::default()
            })?;
            p.reserve_buffer(BUFFER, 1)?;
            p.reserve_image(c.tiles.desc, 1)?;
            p.add_graph_requirements(GraphRequirements {
                resources: 1,
                passes: 1,
                accesses: 1,
                ..Default::default()
            })?;
            p.reserve_raster_pass(CONTACT, SampleCount::X1, |pass| {
                pass.transient_attachment(CONTACT, ImageDesc::rgba16_float(w, h))?;
                pass.draws(&c.program.0, 1)
            })?;
        }
        if let Some(detail) = &pages.detail {
            let side = renderer.shadow_side;
            p.reserve_raster_pass(NEAR, SampleCount::X1, |pass| {
                pass.transient_attachment(NEAR, ImageDesc::depth32(side, side))?;
                pass.draws(&detail.program, renderer.limit)
            })?;
        }
    }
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
    if let Some(mirror) = plane {
        mirror.reserve(p)?
    }
    // The two wash programs are mutually exclusive in a view.
    let wash = |program: &ManagedRasterProgram| -> Result<_, GraphError> {
        let mut choice = Preparation::new(p.frames_in_flight());
        choice.reserve_raster_pass(WASH, SampleCount::X1, |pass| {
            pass.transient_attachment(WASH, ImageDesc::rgba16_float(w, h))?;
            pass.transient_attachment(CONTROL, ImageDesc::rgba8(w, h))?;
            pass.transient_attachment(DEPTH, ImageDesc::depth32(w, h))?;
            if let Some(mirror) = plane {
                let (water, count) = mirror.surfaces();
                pass.draws(water, count)?;
            }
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
        pass.draws(
            pages
                .and_then(|p| p.contact.as_ref())
                .map_or(&programs.paper, |c| &c.program.1),
            1,
        )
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

impl crate::SheetFinish {
    const NAME: &'static str = "watercolor sheet";

    pub fn reserve(&self, p: &mut Preparation, [w, h]: [u32; 2]) -> Result<(), GraphError> {
        p.add_graph_requirements(GraphRequirements {
            resources: 1,
            passes: 1,
            accesses: 1,
            upload_bytes: VIEW_BYTES,
            name_bytes: 4 * Self::NAME.len(),
            ..Default::default()
        })?;
        p.reserve_buffer(BUFFER, 1)?;
        p.reserve_sampler(SamplerDescriptor::NearestClamp);
        p.reserve_raster_pass(Self::NAME, SampleCount::X1, |pass| {
            pass.transient_attachment(Self::NAME, ImageDesc::rgba8(w, h))?;
            pass.draws(&self.0, 1)
        })
    }

    /// Write the complete sheet once. Width is a fraction of the shorter
    /// dimension. Paper reflectance is linear RGB.
    pub fn record(
        &self,
        g: &mut Graph,
        source: ImageView,
        [w, h]: [u32; 2],
        width: f32,
        paper: [f32; 3],
    ) -> Result<sashiko_renderer::core::graph::ImageHandle, GraphError> {
        if w.min(h) == 0
            || !(0.001..=0.25).contains(&width)
            || !paper.into_iter().all(|v| (0.0..=1.).contains(&v))
        {
            return Err(GraphError::invalid_input(
                "invalid sheet dimensions or paper",
            ));
        }
        let short = w.min(h) as f32;
        let mut values = [0_f32; VIEW_BYTES / 4];
        values[40..43].copy_from_slice(&paper);
        values[48..51].copy_from_slice(&[w as f32 / short, h as f32 / short, width]);
        values[51] = self.1[0];
        values[54] = self.1[1];
        values[55] = self.1[2];
        values[56..58].copy_from_slice(&self.1[3..]);
        values[52..54].copy_from_slice(&[1. / w as f32, 1. / h as f32]);
        let buf = g.buffer(Self::NAME, BUFFER)?;
        g.upload_non_index_buffer(
            Self::NAME,
            buf,
            0,
            values.map(f32::to_le_bytes).as_flattened(),
        )?;
        let inputs = bindings([
            uniform(buf),
            Texture(source),
            Sampler(SamplerDescriptor::NearestClamp),
        ]);
        let image = g.image(Self::NAME, ImageDesc::rgba8(w, h))?;
        let out = g.image_view(image, 0, 0)?;
        g.raster(
            Self::NAME,
            RasterAttachments {
                colors: &[attach(out, [0.; 4])],
                color_resolves: &[],
                depth: None,
            },
            |pass| pass.draw_fullscreen(&self.0, &inputs, RasterConstants::default()),
        )?;
        Ok(image)
    }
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
    paint::<E, false>(
        renderer,
        g,
        camera.extent,
        &camera.camera,
        scene,
        None,
        None,
    )
}

pub(crate) fn planar<E: 'static>(
    renderer: &mut WatercolorPipeline<E>,
    g: &mut Graph,
    camera: &CameraFor<PlanarScene<E>>,
    scene: Geometry<'_, E, WatercolorMaterials>,
    mirror: &mut Mirror<E>,
    pages: Option<&mut Pages>,
) -> Result<ViewImages, GraphError> {
    let base = &camera.camera.base;
    if let Some(plane) = &camera.camera.reflection {
        paint::<E, true>(
            renderer,
            g,
            camera.extent,
            base,
            scene,
            Some((mirror, plane)),
            pages,
        )
    } else {
        paint::<E, false>(renderer, g, camera.extent, base, scene, None, pages)
    }
}

// Specialize once per path. A disabled view takes the original loop
// without a per-instance classifier or a second mesh import.
fn paint<E: 'static, const ACTIVE: bool>(
    renderer: &mut WatercolorPipeline<E>,
    g: &mut Graph,
    size: [u32; 2],
    camera: &WatercolorCamera,
    scene: Geometry<'_, E, WatercolorMaterials>,
    reflection: Option<(&mut Mirror<E>, &PlanarReflection)>,
    mut pages: Option<&mut Pages>,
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
    let [w, h] = size;
    let data = ViewData::pack(camera, size, *shadow_side)?;
    let points = &camera.points;
    let plain = pages.is_none() && !ACTIVE && points.is_empty();
    let (mut program, desc) = if plain {
        (&programs.wash, BUFFER)
    } else {
        (&programs.points, EXTENDED)
    };
    let view = g.buffer(VIEW, desc)?;
    if plain {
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

    let mut mirror = if ACTIVE {
        let (pass, plane) = reflection.expect("active reflection");
        Some(pass.begin(g, &data, camera, plane)?)
    } else {
        None
    };
    // Import each posed mesh and control map once across all views.
    casts.clear();
    washes.clear();
    if let Some(page) = pages.as_deref_mut() {
        page.order.refresh(
            &scene,
            &data,
            page.group,
            page.contact.is_some(),
            &mut page.bytes,
        )?;
        if let Some(select) = renderer.coverage
            && page.order.dither(scene.objects, select, &mut page.bytes)
        {
            program = &programs.wash;
        }
    }
    let payload = if let Some(page) = pages.as_deref_mut() {
        let buffer = g.buffer(INSTANCES, page.desc())?;
        let bytes = &page.bytes;
        let used = scene.objects.len().div_ceil(PAGE_LEN).max(1) * PAGE_BYTES;
        g.upload_non_index_buffer(INSTANCES, buffer, 0, &bytes[..used])?;
        Some(buffer)
    } else {
        None
    };
    let indirect = pages
        .as_ref()
        .and_then(|p| p.indirect.as_ref())
        .map(|p| p.get())
        .unwrap_or_default();
    let (order, mut detail, contact) = match pages {
        Some(p) => (
            Some(&p.order),
            p.detail.as_deref_mut(),
            p.contact.as_deref_mut(),
        ),
        None => (None, None, None),
    };
    let object = |i: usize| &scene.objects[order.map_or(i, |order| order.order[i])];
    let near = if let Some(d) = detail.as_deref_mut() {
        d.draws.clear();
        let crop = d
            .config
            .get()
            .crop(&data, camera.light.radius, *shadow_side)?;
        Some((
            crop,
            target(g, NEAR, ImageDesc::depth32(*shadow_side, *shadow_side))?,
        ))
    } else {
        None
    };
    let extra = near.map(|(_, image)| Binding {
        group: 0,
        binding: 10,
        resource: Texture(image),
    });
    let mut next = 0;
    while next < scene.objects.len() {
        let start = next;
        let obj = object(start);
        next += 1;
        let cast = obj.casts_shadow && camera.settings.shadows > 0.;
        let role = mirror
            .as_ref()
            .map_or(ReflectionRole::Excluded, |p| p.role(obj));
        let source = role == ReflectionRole::Source;
        if !obj.camera_visible && !cast && !source {
            continue;
        }
        let page = payload.map(|buffer| Binding {
            group: 0,
            binding: 9,
            resource: BindingResource::Buffer {
                buffer,
                offset: (start / PAGE_LEN * PAGE_BYTES) as u64,
                size: PAGE_BYTES as u64,
            },
        });
        if page.is_some() && role != ReflectionRole::Surface {
            while next < scene.objects.len() && !next.is_multiple_of(PAGE_LEN) {
                let other = object(next);
                if !compatible(obj, other) || mirror.as_ref().is_some_and(|m| m.role(other) != role)
                {
                    break;
                }
                next += 1;
            }
        }
        let mesh = obj.import_mesh(g, scene.streams)?;
        let draw = RasterDraw {
            vertices: mesh.vertices,
            secondary_vertices: None,
            indices: mesh.indices,
            first_index: mesh.first_index,
            index_count: mesh.index_count,
            instance_count: (next - start) as u32,
            bindings: None,
            parameters: RasterConstants::default(),
        };
        if cast {
            casts.push(RasterDraw {
                bindings: if let Some(b) = page {
                    Some(g.raster_bindings(&programs.shadow, &[b])?)
                } else {
                    None
                },
                parameters: if page.is_some() {
                    first(RasterConstants::new(&[0; 16])?, start)?
                } else {
                    data.shadow(obj)?
                },
                ..draw
            });
        }
        if cast && let (Some(d), Some((crop, _))) = (detail.as_deref_mut(), near) {
            let bounds = scene.streams.meshes().source_bounds(obj.mesh)?;
            let mut run = None;
            for i in start..=next {
                let visible = i < next
                    && (obj.pose.is_some()
                        || object(i)
                            .transform
                            .bounds(bounds)
                            .is_none_or(|b| crop.intersects(&data, b)));
                if visible {
                    run.get_or_insert(i);
                } else if let Some(begin) = run.take() {
                    let base = *casts.last().unwrap();
                    d.draws.push(RasterDraw {
                        bindings: Some(
                            g.raster_bindings(&d.program, &[page.expect("detail page")])?,
                        ),
                        instance_count: (i - begin) as u32,
                        parameters: crop.parameters(first(base.parameters, begin)?)?,
                        ..base
                    });
                }
            }
        }
        if obj.camera_visible || source {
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
            let draw = RasterDraw {
                parameters: if page.is_some() && role != ReflectionRole::Surface {
                    let constants = first(order.expect("page").paint(start)?, start)?;
                    if let Some((crop, _)) = near {
                        let mut words = [0; 32];
                        words.copy_from_slice(crop.parameters(constants)?.words());
                        for (i, row) in indirect.ambient.as_chunks::<3>().0.iter().enumerate() {
                            let start = 12 + 4 * i;
                            words[start..start + 3].copy_from_slice(&row.map(f32::to_bits));
                        }
                        words[24..27].copy_from_slice(&indirect.response.map(f32::to_bits));
                        words[6..12].copy_from_slice(&indirect.rows.map(f32::to_bits));
                        RasterConstants::new(&words)?
                    } else {
                        constants
                    }
                } else {
                    frame::paint(obj, paint)?
                },
                ..draw
            };
            if let Some(mirror) = mirror.as_mut() {
                if source {
                    mirror.source(page, extra, g, inputs, draw)?;
                    if !obj.camera_visible {
                        continue;
                    }
                } else if role == ReflectionRole::Surface {
                    mirror.surface(g, inputs, draw)?;
                    continue;
                }
            }
            washes.push(RasterDraw {
                bindings: Some(if let Some(b) = page {
                    let [v, map, s, depth, near] = inputs;
                    if let Some(t) = extra {
                        g.raster_bindings(program, &[v, map, s, depth, near, b, t])?
                    } else {
                        g.raster_bindings(program, &[v, map, s, depth, near, b])?
                    }
                } else {
                    g.raster_bindings(program, &inputs)?
                }),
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

    if let (Some(d), Some((_, image))) = (detail, near) {
        g.raster(
            NEAR,
            RasterAttachments {
                colors: &[],
                color_resolves: &[],
                depth: Some(attach(image, 1.)),
            },
            |pass| pass.draw(&d.program, d.draws.iter()),
        )?;
    }
    if let Some(mirror) = &mirror {
        mirror.reflect(g)?;
    }
    let wash = Layers {
        first: target(g, WASH, ImageDesc::rgba16_float(w, h))?,
        second: target(g, CONTROL, ImageDesc::rgba8(w, h))?,
    };
    let depth = target(g, DEPTH, ImageDesc::depth32(w, h))?;
    let [r, green, b] = camera.settings.paper;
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
        |pass| {
            pass.draw(program, washes.iter())?;
            if let Some(mirror) = &mirror {
                let (water, receivers) = mirror.receivers();
                if !receivers.is_empty() {
                    pass.draw(water, receivers)?;
                }
            }
            Ok(())
        },
    )?;

    let reduced = REDUCE.record(g, &programs.reduce, size, view, &wash, depth)?;
    let h_pass = X.record(g, &programs.horizontal, size, view, &reduced, depth)?;
    let filtered = Y.record(g, &programs.vertical, size, view, &h_pass, depth)?;
    let inputs = bindings([
        if contact.is_some() {
            wash_view
        } else {
            uniform(view)
        },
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
        |pass| {
            pass.draw_fullscreen(
                contact.as_ref().map_or(&programs.paper, |c| &c.program.1),
                &inputs,
                RasterConstants::default(),
            )
        },
    )?;
    // Apply after paper. The stain never enters the edge or diffusion filters.
    let color = if let Some(c) = contact {
        let mut bytes = data.bytes;
        bytes[64..128].copy_from_slice(&camera.camera.inverse()?.to_le_bytes());
        let light = c
            .lighting
            .try_borrow()
            .map_err(|_| GraphError::invalid_input("capsules borrowed"))?;
        if ![light.sun, light.lamps]
            .iter()
            .all(|v| (0.0..=1024.).contains(v))
        {
            return Err(GraphError::invalid_input("invalid capsule light weight"));
        }
        let active = c.tiles.encode_with(
            &camera.camera.clip_from_world(),
            size,
            |p| Some(light.direction(p, camera)),
            &light.shapes,
            light
                .footprints
                .iter()
                .filter_map(|s| s.project(&camera.camera.clip_from_world())),
        )?;
        bytes[148..152].copy_from_slice(&c.screen.to_le_bytes());
        bytes[144..148].copy_from_slice(&f32::from(active).to_le_bytes());
        bytes[128..144].copy_from_slice(c.parameters.map(f32::to_le_bytes).as_flattened());
        let params = g.buffer(CONTACT, BUFFER)?;
        g.upload_non_index_buffer(CONTACT, params, 0, &bytes)?;
        let table = g.image(CONTACT, c.tiles.desc)?;
        g.upload_image(CONTACT, table, &c.tiles.bytes)?;
        let inputs = bindings([
            uniform(params),
            Texture(color),
            Texture(wash.first),
            Texture(depth),
            Sampler(SamplerDescriptor::NearestClamp),
            Texture(g.image_view(table, 0, 0)?),
        ]);
        let output = target(g, CONTACT, ImageDesc::rgba16_float(w, h))?;
        g.raster(
            CONTACT,
            RasterAttachments {
                colors: &[attach(output, [0.; 4])],
                color_resolves: &[],
                depth: None,
            },
            |pass| pass.draw_fullscreen(&c.program.0, &inputs, RasterConstants::default()),
        )?;
        output
    } else {
        color
    };
    Ok(ViewImages {
        color: color.image(),
        depth: Some(depth.image()),
    })
}

#[cfg(test)]
mod instance_tests {
    use super::*;
    #[test]
    fn page_boundary_and_inline_tail() {
        let inline = RasterConstants::new(&[3, 4, 5, 6]).unwrap();
        let pages = Pages::new(65).unwrap();
        assert_eq!(pages.desc().size, 2 * PAGE_BYTES as u64);
        assert_eq!(
            first(inline, 63).unwrap().words(),
            &[63f32.to_bits(), 4, 5, 6]
        );
        assert_eq!(first(inline, 64).unwrap().words(), &[0, 4, 5, 6]);
    }
}
