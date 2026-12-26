//! Studio adapter for the game kernels. Rebuild placement only at the
//! document/plot boundary. Navigation and wind update the view constants.
use super::*;
use crate::{
    desktop::prairie::{self, Plane},
    grass::{Levels, Reference},
};
use sashiko::vegetation::grass::{
    package::Prototype,
    render::atlas::{Image, PITCH, Site, Table},
};
use sashiko_environment::WindField;
use sashiko_renderer_pbr::meadow::{Draw, Workspace};

pub(super) struct Prepared {
    pub tables: [Image; 2],
    segments: [[usize; 10]; 3],
}

pub(super) struct Preview {
    wide: bool,
    source: Arc<Levels>,
    design: sashiko_vegetation_cook::grass::GrassDesign,
    pub descriptions: [ImageDesc; 2],
    images: [ManagedImage; 2],
    work: Workspace,
}
pub(super) fn desc(img: &Image) -> ImageDesc {
    ImageDesc::texture_2d(
        PITCH as u32,
        img.height,
        sashiko_renderer_pbr::core::ImageFormat::Rgba32Float,
    )
}
impl Preview {
    pub fn matches(&self, g: &Reference, wide: bool) -> bool {
        self.wide == wide
            && self.design.lod == g.design.lod
            && g.levels
                .as_ref()
                .is_some_and(|l| Arc::ptr_eq(l, &self.source))
    }
    pub fn new(
        g: &Reference,
        wide: bool,
        prepared: Prepared,
        r: &mut WindowRenderer,
    ) -> Result<Self> {
        let tables = prepared.tables;
        let descriptions = tables.each_ref().map(desc);
        let [a, b] = tables;
        Ok(Self {
            source: g.levels.as_ref().unwrap().clone(),
            design: g.design.clone(),
            wide,
            descriptions,
            images: [
                upload(r, descriptions[0], &a.bytes)?,
                upload(r, descriptions[1], &b.bytes)?,
            ],
            work: Workspace::new(prepared.segments)?,
        })
    }
    pub fn draw(&mut self, frame: &mut Frame<'_>, field: &field::Field) -> Result<Draw<'_>> {
        Ok(self.work.record(
            frame,
            self.images.each_ref().map(|i| i.snapshot()),
            field.view,
            field.motion.bytes(),
            field.materials(),
            Default::default(),
        )?)
    }
}
fn extent(side: f32, wide: bool) -> (f32, usize) {
    if wide {
        let stride = prairie::stride(side);
        (stride, 2 * (prairie::EDGE / stride).ceil() as usize)
    } else {
        (side, 1)
    }
}
pub(super) fn prepare(g: &Reference, wide: bool) -> Result<Prepared> {
    let mut segments = [[1; 10]; 3];
    let mut atlas = Table::stands();
    let plot = g.levels.as_ref().unwrap();
    let verge = g.verge.as_ref().filter(|_| wide);
    for (slot, l) in std::iter::once(plot).chain(verge).enumerate() {
        let data = g.preview(l, slot != 0).map_err(|e| e.to_string())?;
        segments[slot] = atlas.add(slot, &Prototype::read(&data)?)?;
    }
    if verge.is_none() {
        segments = [segments[0]; 3];
    }
    let d = &g.design;
    let side = d.stand.side;
    let (size, count) = extent(side, wide);
    let width = size as usize * count;
    let min = -0.5 * width as f32;
    let mut ground = Table::ground([min; 2], size, [count; 2]);
    let plane = |x: usize, z: usize| {
        if wide {
            let tile = |n: usize| n as i32 - (count / 2) as i32;
            Plane::new([tile(x), tile(z)], size)
        } else {
            Plane {
                x: 0.,
                y: 0.,
                z: 0.,
                dx: 0.,
                dz: 0.,
            }
        }
    };
    for z in 0..count {
        for x in 0..count {
            let p = plane(x, z);
            let corner = |i: usize, j: usize| {
                let a = min + (x + i) as f32 * size;
                let b = min + (z + j) as f32 * size;
                Vec3::new(a, p.height(a, b), b)
            };
            let (a, b, c, d) = (corner(0, 0), corner(0, 1), corner(1, 0), corner(1, 1));
            ground.triangles(z * count + x, [[a, b, c], [c, b, d]].into_iter());
        }
    }
    ground.begin_field();
    let repeat = (size / side) as usize;
    for z in 0..width {
        for x in 0..width {
            let a = min + x as f32 + 0.5;
            let b = min + z as f32 + 0.5;
            let p = plane(x / size as usize, z / size as usize);
            let (kind, turn, height) = if wide {
                let layout = field::Layout::new(d, verge.is_some(), p, prairie::tile(a, b, size));
                let turn = layout.orientation(x / side as usize, z / side as usize, repeat);
                (usize::from(layout.verge), turn, layout.height)
            } else {
                (0, 0, 1.)
            };
            ground.placement(
                Vec3::new(a, p.height(a, b), b),
                turn,
                &[Site {
                    kind: kind as u8,
                    fill: 255,
                    height: (height * 150.).round() as u8,
                }; 16],
            );
        }
    }
    Ok(Prepared {
        tables: [ground.finish()?, atlas.finish()?],
        segments,
    })
}

pub(super) fn view(
    e: &Editor,
    camera: CameraView,
    side: f32,
    shared: bool,
    wind: &WindField,
    seconds: f32,
) -> [[f32; 4]; 13] {
    let m = &e.meadow;
    let wide = e.in_field();
    let (size, count) = extent(side, wide);
    let width = size * count as f32;
    let front = if wide {
        m.walk.pose(size).1
    } else {
        e.orbit.axes().0
    };
    let right = front.cross(Vec3::Y).normalize_or_zero();
    let up = right.cross(front);
    let slope = 28f32.to_radians().tan();
    let [w, h] = camera.extent.map(|x| x as f32);
    let row = |p: Vec3, t: f32| [p.x(), p.y(), p.z(), t];
    let mut v = [[0.; 4]; 13];
    v[0] = row(camera.camera.eye().into(), (h / 1080.).clamp(0.75, 1.4));
    v[1] = row(right, slope * w / h);
    v[2] = row(up, slope);
    v[3] = row(front, seconds);
    v[4] = [
        -0.5 * width,
        -0.5 * width,
        if shared { -width } else { width },
        width,
    ];
    let [i, j] = if wide && !m.automatic {
        m.walk.aimed(size)
    } else {
        [0, 0]
    };
    let force = if m.automatic { -1. } else { m.level as f32 };
    let span = if wide { size } else { 0. };
    v[5] = [
        force,
        if m.isolate { -span } else { span },
        i as f32,
        j as f32,
    ];
    v[6..].copy_from_slice(&wind.uniforms());
    v
}
