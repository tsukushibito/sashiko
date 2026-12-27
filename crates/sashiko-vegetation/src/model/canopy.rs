//! Atlas layout shared by the offline rasterizer and runtime impostor geometry.
use crate::{Error, Mesh, Vec3, Vertex};
pub const VIEW_COUNT: usize = 9;
const TILE: usize = 128;
pub const GUTTER: f32 = 1.125;

#[derive(Debug, PartialEq)]
pub struct Canopy {
    pub center: Vec3,
    /// Width (also depth) and height of a padded vertical view in metres.
    pub size: [f32; 2],
    pub color: Vec<u8>,
    pub normal_depth: Vec<u8>,
    pub relief: Mesh,
}

/// Keep vertical and horizontal texel density similar on narrow trees.
/// Both layouts use exactly the same storage, including every mip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewLayout {
    Square,
    Tall,
}

impl ViewLayout {
    pub fn for_size([width, height]: [f32; 2]) -> Self {
        // Select the closer of the 1:1 and 4:1 aspect ratios in log space.
        if height > 2. * width {
            Self::Tall
        } else {
            Self::Square
        }
    }

    pub fn tile(self, view: usize) -> Tile {
        assert!(view < VIEW_COUNT);
        let square = [TILE; 2];
        let tall = [TILE / 2, TILE * 2];
        // Six upright views occupy the first 256 rows. In the last
        // 128 rows transpose two side views alongside the square top.
        let (origin, extent, transpose) = match (self, view) {
            (Self::Square, _) | (_, 8) => ([view % 3 * TILE, view / 3 * TILE], square, false),
            (_, 0..6) => ([view * tall[0], 0], tall, false),
            _ => ([0, tall[1] + (view - 6) * tall[0]], tall, true),
        };
        Tile {
            view,
            origin,
            extent,
            transpose,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Tile {
    view: usize,
    origin: [usize; 2],
    extent: [usize; 2],
    transpose: bool,
}

impl Tile {
    pub fn view(self) -> usize {
        self.view
    }
    pub fn extent(self) -> [usize; 2] {
        self.extent
    }

    pub(crate) fn uv(self, u: f32, v: f32) -> [f32; 2] {
        let [mut x, mut y] = [u * self.extent[0] as f32, v * self.extent[1] as f32];
        if self.transpose {
            std::mem::swap(&mut x, &mut y);
        }
        [
            (self.origin[0] as f32 + x) / Canopy::SIDE as f32,
            (self.origin[1] as f32 + y) / Canopy::SIDE as f32,
        ]
    }

    pub fn index(self, mip: usize, x: usize, y: usize) -> usize {
        let (x, y) = if self.transpose { (y, x) } else { (x, y) };
        ((self.origin[1] >> mip) + y) * (Canopy::SIDE >> mip) + (self.origin[0] >> mip) + x
    }
}

pub fn axes(view: usize) -> [Vec3; 3] {
    if view == 8 {
        [Vec3::X, -Vec3::Z, Vec3::Y]
    } else {
        let (s, c) = (view as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        [Vec3::new(c, 0., -s), Vec3::Y, Vec3::new(s, 0., c)]
    }
}

impl Canopy {
    pub const SIDE: usize = TILE * 3;
    pub const MIPS: usize = 5;

    pub fn height(&self) -> f32 {
        self.size[1] / GUTTER
    }

    pub fn map_bytes() -> usize {
        (0..Self::MIPS).map(|i| (Self::SIDE >> i).pow(2) * 4).sum()
    }

    pub fn rescale(&mut self, scale: f32) -> Result<(), Error> {
        if !scale.is_finite()
            || scale <= 0.
            || self
                .size
                .iter()
                .any(|v| !(1e-6..=1e6).contains(&(*v * scale)))
        {
            return Err(Error::Invalid("canopy scale"));
        }
        self.size = self.size.map(|d| d * scale);
        self.center = self.center * scale;
        for v in &mut self.relief.vertices {
            v.position = v.position * scale;
        }
        Ok(())
    }

    /// Direction from tree centre to camera in model space.
    pub fn view(direction: Vec3) -> usize {
        if direction.y() > direction.length() * std::f32::consts::FRAC_1_SQRT_2 {
            return 8;
        }
        let angle = direction.x().atan2(direction.z());
        (angle / std::f32::consts::FRAC_PI_4).round() as i32 as usize & 7
    }

    /// Unit normal of a directional plane in model space, before wind.
    pub fn view_normal(view: usize) -> Vec3 {
        assert!(view < VIEW_COUNT);
        axes(view)[2]
    }

    const SIDES: [usize; 4] = [2, 4, 6, 9];

    const STRIPS: usize = (VIEW_COUNT - 1) * Self::SIDES.len();
    /// A deep stand for each angle and a thin strip for distant side views.
    pub const STAND_VIEWS: usize = Self::STRIPS + VIEW_COUNT * Self::SIDES.len();

    /// Fit the available crowns to the width of the cluster. Use a strip
    /// on the horizon and a deep stand for large and overhead projections.
    pub fn stand_view(view: usize, members: u32, relative_width: f32, deep: bool) -> usize {
        assert!(view < VIEW_COUNT);
        if !deep && view != 8 {
            let class = [3.6, 7.2, 14.4].partition_point(|&w| relative_width >= w);
            let count = [8, 16, 32].partition_point(|&n| members >= n);
            return class.min(count) * (VIEW_COUNT - 1) + view;
        }
        let class = Self::SIDES[1..]
            .partition_point(|&n| n * n <= members as usize && relative_width >= 0.65 * n as f32);
        Self::STRIPS + class * VIEW_COUNT + view
    }
}

impl ViewLayout {
    /// One indexed draw. In deep stands, the roots occupy a jittered grid
    /// in model space. Keep XZ and height fixed across views so a change
    /// of angle rotates the individual billboards around their own roots.
    pub fn stand(self, index: usize) -> Mesh {
        assert!(index < Canopy::STAND_VIEWS);
        let mut mesh = Mesh::default();
        if index < Canopy::STRIPS {
            let view = index % (VIEW_COUNT - 1);
            let class = index / (VIEW_COUNT - 1);
            // A single staggered row avoids shading several overlapping
            // layers of masked foliage for small silhouettes on the horizon.
            let count = 4usize << class;
            let [right, up, front] = axes(view);
            for i in 0..count {
                let noise = |step: usize| ((i * step + 7) % 31) as f32 / 31.;
                let h = if i == count / 2 {
                    1.
                } else {
                    0.74 + 0.24 * noise(17)
                };
                let w = (1.48 + 0.34 * noise(23)) / count as f32;
                let x = (i as f32 / (count - 1) as f32 - 0.5) * (1. - w);
                let z = (noise(13) - 0.5) * 0.55;
                let center = right * x + up * ((h - 1.) * 0.5) + front * z;
                grid(
                    &mut mesh,
                    self.tile(view),
                    [1, 1],
                    center,
                    [w, h],
                    |_, _| 0.,
                );
            }
            return mesh;
        }
        let deep = index - Canopy::STRIPS;
        let view = deep % VIEW_COUNT;
        let n = Canopy::SIDES[deep / VIEW_COUNT];
        for i in 0..n * n {
            let noise = |step: usize| ((i * step + 7) % 97) as f32 / 97.;
            let height = if i == n * n / 2 {
                1.
            } else {
                0.72 + 0.27 * noise(59)
            };
            let width = (0.96 + 0.26 * noise(43)) / n as f32;
            let offset = |cell: usize, jitter: f32| {
                let t = (cell as f32 + 0.48 * (jitter - 0.5)) / (n - 1) as f32;
                (t.clamp(0., 1.) - 0.5) * (1. - width)
            };
            let center = Vec3::new(
                offset(i % n, noise(37)),
                (height - 1.) * 0.5,
                offset(i / n, noise(71)),
            );
            if view == 8 {
                // From above a close stand can span the entire view.
                // Side silhouettes anchor the canopy to the ground even
                // at the far edge. Slope the top down into those sheets.
                for side in [0, 2] {
                    grid(
                        &mut mesh,
                        self.tile(side),
                        [1, 1],
                        center,
                        [width, height],
                        |_, _| 0.,
                    );
                }
                grid(
                    &mut mesh,
                    self.tile(8),
                    [2, 2],
                    center,
                    [0.78 * width, height],
                    |u, v| height * (0.45 - 0.46 * (u - 0.5).abs().max((v - 0.5).abs())),
                );
            } else {
                grid(
                    &mut mesh,
                    self.tile(view),
                    [1, 1],
                    center,
                    [width, height],
                    |_, _| 0.,
                );
            }
        }
        mesh
    }

    /// Unit quad shared by all tree prototypes. Position using the centre
    /// and dimensions of the selected view, keeping the object's yaw.
    pub fn impostor(self, view: usize) -> Mesh {
        assert!(view < VIEW_COUNT);
        let mut mesh = Mesh::default();
        grid(
            &mut mesh,
            self.tile(view),
            [1, 1],
            Vec3::ZERO,
            [1.; 2],
            |_, _| 0.,
        );
        mesh
    }
}

pub fn grid(
    mesh: &mut Mesh,
    tile: Tile,
    [nx, ny]: [usize; 2],
    center: Vec3,
    [w, h]: [f32; 2],
    depth: impl Fn(f32, f32) -> f32,
) {
    let view = tile.view;
    let [r, up, front] = axes(view);
    let height = if view == 8 { w } else { h };
    let start = mesh.vertices.len();
    for y in 0..=ny {
        for x in 0..=nx {
            let u = x as f32 / nx as f32;
            let v = y as f32 / ny as f32;
            let position =
                center + r * ((u - 0.5) * w) + up * ((0.5 - v) * height) + front * depth(u, v);
            mesh.vertices.push(Vertex {
                position,
                normal: front,
                tangent: [r.x(), r.y(), r.z(), -1.],
                uv: tile.uv(u, v),
                wind: [1. - v, 0.],
            });
            if x > 0 && y > 0 {
                let d = (start + y * (nx + 1) + x) as u32;
                let b = d - nx as u32 - 1;
                mesh.indices.extend([b - 1, d - 1, b, b, d - 1, d]);
            }
        }
    }
}
