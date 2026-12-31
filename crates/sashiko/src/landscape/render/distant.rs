//! World-space sun occlusion for an immutable valley. Only the near virtual
//! shadow follows the eye. The map is built once, before the ray scene upload.
use super::{Result, Vec3, WAIT, WindowRenderer, geometry};
use half::f16;
use sashiko_renderer_pbr::{
    core::{
        capacity::{GraphRequirements, Preparation},
        graph::{Graph, ImageDesc, ImageView},
        runtime::ManagedImage,
    },
    passes::virtual_shadow::DistantSun,
};
#[cfg(test)]
mod tests;

const NAME: &str = "landscape sun heights";
const SIDE: usize = 4096;
const DESC: ImageDesc = ImageDesc::rgba16_float(SIDE as u32 / 2, SIDE as u32 / 2);
const STRIP: usize = 3 << 20;

pub(super) struct Shadow {
    image: ManagedImage,
    sun: Vec3,
    projection: DistantSun,
}

impl Shadow {
    pub(super) fn reserve(prep: &mut Preparation) -> Result<()> {
        prep.reserve_image(DESC, 1)?;
        prep.add_graph_requirements(GraphRequirements {
            resources: 1,
            initial_ranges: 1,
            name_bytes: NAME.len(),
            upload_bytes: STRIP,
            ..Default::default()
        })?;
        Ok(())
    }

    pub(super) fn prepare(
        renderer: &mut WindowRenderer,
        rays: &geometry::Rays,
        woodland: Option<&geometry::WoodlandSource>,
        sun: Vec3,
    ) -> Result<Option<Self>> {
        let Some(projection) = Projection::new(rays.bounds, sun) else {
            return Ok(None);
        };
        let mut map = Map {
            projection,
            heights: vec![f16::MIN.to_le_bytes(); SIDE * SIDE],
        };
        for tri in &rays.triangles {
            map.triangle(*tri, |_, _, _| true);
        }
        if let Some(trees) = woodland {
            trees.cast(&mut map, sun);
        }
        let image = renderer.transfer_queue()?.upload_initial(
            NAME,
            DESC,
            map.heights.as_flattened(),
            STRIP as u64,
            WAIT,
        )?;
        Ok(Some(Self {
            image,
            sun,
            projection: DistantSun::new(projection.uv, projection.bias)?,
        }))
    }

    pub(super) fn view(
        &self,
        graph: &mut Graph,
        sun: Vec3,
    ) -> Result<Option<(ImageView, DistantSun)>> {
        if !same_direction(self.sun, sun) {
            return Ok(None);
        }
        let image = graph.import_image(NAME, self.image.snapshot())?;
        Ok(Some((graph.image_view(image, 0, 0)?, self.projection)))
    }
}

fn same_direction(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1e-4
}

#[derive(Clone, Copy)]
struct Projection {
    uv: [[f32; 4]; 2],
    bias: f32,
}

impl Projection {
    fn new([lo, hi]: [[f32; 2]; 2], sun: Vec3) -> Option<Self> {
        // Orthographic projection down each sunlight ray to y=0. Fit the
        // entire landscape's vertical envelope, including its tallest trees.
        if sun.y() <= 0.1 {
            return None;
        }
        let mut pitch = 0_f32;
        let uv = std::array::from_fn(|i| {
            let axis = i * 2;
            let slope = sun.to_array()[axis] / sun.y();
            let a = lo[i] - (112. * slope).max(-32. * slope) - 1.;
            let b = hi[i] - (112. * slope).min(-32. * slope) + 1.;
            let scale = (b - a).recip();
            pitch = pitch.max((b - a) / SIDE as f32);
            let mut row = [0., -slope * scale, 0., -a * scale];
            row[axis] = scale;
            row
        });
        Some(Self {
            uv,
            bias: 1.25 * pitch,
        })
    }

    fn pixel(self, [x, y, z]: [f32; 3]) -> [f32; 2] {
        self.uv
            .map(|[a, b, c, d]| (x * a + y * b + z * c + d) * SIDE as f32 - 0.5)
    }
}

pub(super) struct Map {
    projection: Projection,
    heights: Vec<[u8; 2]>,
}

// The four channels in one texel are the four neighbouring subpixel rays.
fn address(x: usize, y: usize) -> usize {
    ((y / 2) * (SIDE / 2) + x / 2) * 4 + (y & 1) * 2 + (x & 1)
}

impl Map {
    pub(super) fn triangle(
        &mut self,
        points: [[f32; 3]; 3],
        covers: impl Fn(usize, usize, [f32; 3]) -> bool,
    ) {
        let [[ax, ay], [bx, by], [cx, cy]] = points.map(|v| self.projection.pixel(v));
        let (u, v, s, t) = (bx - ax, by - ay, cx - ax, cy - ay);
        let det = u * t - v * s;
        if det.abs() < 1e-6 {
            return;
        }
        let scale = det.recip();
        let range = |a: f32, b: f32, c: f32| {
            let first = a.min(b).min(c).ceil().max(0.) as usize;
            let end = (a.max(b).max(c).floor() + 1.).clamp(0., SIDE as f32) as usize;
            first..end
        };
        let columns = range(ax, bx, cx);
        for y in range(ay, by, cy) {
            let dy = y as f32 - ay;
            for x in columns.clone() {
                let dx = x as f32 - ax;
                let b = (dx * t - dy * s) * scale;
                let c = (dy * u - dx * v) * scale;
                let a = 1. - b - c;
                if a.min(b).min(c) < -1e-5 || !covers(x, y, [a, b, c]) {
                    continue;
                }
                let h = a * points[0][1] + b * points[1][1] + c * points[2][1];
                let depth = &mut self.heights[address(x, y)];
                if h > f16::from_le_bytes(*depth).to_f32() {
                    *depth = f16::from_f32(h).to_le_bytes();
                }
            }
        }
    }
}
