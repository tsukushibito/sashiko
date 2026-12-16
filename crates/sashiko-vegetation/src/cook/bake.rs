//! Orthographic, two-sided, alpha-tested CPU capture. Each view owns a
//! separate gutter and mip chain. RGB is straight sRGB, normals are tangent
//! space (+V points down) and A in the normal map is frontmost linear depth.
use super::{Part, Surface};
use crate::{Error, Mesh, Vec3, Vertex};

pub const VIEW_COUNT: usize = 9;
const TILE: usize = 128;
const SAMPLES: usize = 2;
const GUTTER: f32 = 1.125;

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

    fn tile(self, view: usize) -> Tile {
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
struct Tile {
    view: usize,
    origin: [usize; 2],
    extent: [usize; 2],
    transpose: bool,
}

impl Tile {
    fn uv(self, u: f32, v: f32) -> [f32; 2] {
        let [mut x, mut y] = [u * self.extent[0] as f32, v * self.extent[1] as f32];
        if self.transpose {
            std::mem::swap(&mut x, &mut y);
        }
        [
            (self.origin[0] as f32 + x) / Canopy::SIDE as f32,
            (self.origin[1] as f32 + y) / Canopy::SIDE as f32,
        ]
    }

    fn index(self, mip: usize, x: usize, y: usize) -> usize {
        let (x, y) = if self.transpose { (y, x) } else { (x, y) };
        ((self.origin[1] >> mip) + y) * (Canopy::SIDE >> mip) + (self.origin[0] >> mip) + x
    }
}

fn axes(view: usize) -> [Vec3; 3] {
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

fn grid(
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

#[derive(Clone, Copy, Default)]
struct Pixel {
    rgb: [f32; 3],
    normal: Vec3,
    depth: f32,
    alpha: f32,
}

fn encode(x: f32) -> u8 {
    (x.clamp(0., 1.) * 255.).round() as u8
}

fn filter(px: &[Pixel], width: usize) -> Vec<Pixel> {
    let mut result = Vec::with_capacity(px.len() / 4);
    for y in (0..px.len() / width).step_by(2) {
        for x in (0..width).step_by(2) {
            let mut sum = Pixel::default();
            for i in [0, 1, width, width + 1] {
                let p = px[y * width + x + i];
                for (a, b) in sum.rgb.iter_mut().zip(p.rgb) {
                    *a += p.alpha * b;
                }
                sum.normal += p.normal * p.alpha;
                sum.depth += p.depth * p.alpha;
                sum.alpha += p.alpha;
            }
            if sum.alpha > 0. {
                sum.rgb = sum.rgb.map(|c| c / sum.alpha);
                sum.depth /= sum.alpha;
                sum.normal = sum.normal.normalize_or_zero();
                sum.alpha *= 0.25;
            }
            result.push(sum);
        }
    }
    result
}

// Preserve the projected cutout silhouette as mip texels merge. Select a
// quantile of non-zero alpha independently on each tile.
fn store(atlas: &mut Canopy, tile: Tile, mut pixels: Vec<Pixel>) {
    let mut offset = 0;
    let mut coverage = 0.;
    for mip in 0..Canopy::MIPS {
        let [width, height] = tile.extent.map(|n| n >> mip);
        let mut bins = [0usize; 256];
        for pixel in &pixels {
            bins[encode(pixel.alpha) as usize] += 1;
        }
        if mip == 0 {
            coverage = bins[85..].iter().sum::<usize>() as f32 / pixels.len() as f32;
        }
        let target = (coverage * pixels.len() as f32).round() as usize;
        let mut count = 0;
        let mut scale = 1.;
        if mip > 0 && target > 0 {
            for i in (1..=255).rev() {
                count += bins[i];
                if count >= target {
                    scale = (86. / i as f32).clamp(1., 4.);
                    break;
                }
            }
        }
        for (i, pixel) in pixels.iter().enumerate() {
            let x = i % width;
            let y = i / width;
            let addr = offset + 4 * tile.index(mip, x, y);
            // Extend colour just outside the mask so linear filtering cannot
            // introduce black outlines. Keep a transparent outside border.
            let mut sample = *pixel;
            if sample.alpha == 0. {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let xx = x.wrapping_add_signed(dx);
                        let yy = y.wrapping_add_signed(dy);
                        if xx < width && yy < height && pixels[yy * width + xx].alpha > sample.alpha
                        {
                            sample = pixels[yy * width + xx];
                        }
                    }
                }
            }
            let [r, g, b] = sample.rgb.map(|c| encode(c.powf(1. / 2.2)));
            let border = x == 0 || y == 0 || x + 1 == width || y + 1 == height;
            let a = if border {
                0
            } else {
                encode(pixel.alpha * scale)
            };
            atlas.color[addr..addr + 4].copy_from_slice(&[r, g, b, a]);
            let n = if sample.alpha > 0. {
                sample.normal
            } else {
                Vec3::Z
            };
            let [x, y, z] = n.to_array().map(|c| encode(c * 0.5 + 0.5));
            atlas.normal_depth[addr..addr + 4].copy_from_slice(&[x, y, z, encode(sample.depth)]);
        }
        offset += (Canopy::SIDE >> mip).pow(2) * 4;
        if mip + 1 < Canopy::MIPS {
            pixels = filter(&pixels, width);
        }
    }
}

fn color(surface: &Surface, u: f32, v: f32) -> Option<[f32; 3]> {
    let [w, h] = surface.extent;
    let sample = |x: f32, n: u32| ((x.rem_euclid(1.) * n as f32) as usize).min(n as usize - 1);
    let offset = (sample(v, h) * w as usize + sample(u, w)) * 4;
    let p = &surface.rgba[offset..offset + 4];
    if surface
        .cutoff
        .is_some_and(|cut| p[3] as f32 / 255. * surface.factor[3] < cut)
    {
        return None;
    }
    Some(std::array::from_fn(|i| {
        (p[i] as f32 / 255.).powf(2.2) * surface.factor[i]
    }))
}

fn render(parts: &[Part], tile: Tile, center: Vec3, [w, h]: [f32; 2]) -> Vec<Pixel> {
    let view = tile.view;
    let [width, height] = tile.extent.map(|n| n * SAMPLES);
    let [r, up, front] = axes(view);
    let (h, d) = if view == 8 { (w, h) } else { (h, w) };
    let mut pixels = vec![Pixel::default(); width * height];
    let project = |p: Vec3| {
        let q = p - center;
        Vec3::new(
            (q.dot(r) / w + 0.5) * width as f32 - 0.5,
            (0.5 - q.dot(up) / h) * height as f32 - 0.5,
            q.dot(front) / d + 0.5,
        )
    };
    for part in parts {
        let mesh = &part.levels[0];
        let projected: Vec<_> = mesh.vertices.iter().map(|v| project(v.position)).collect();
        for &ids in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = ids.map(|id| projected[id as usize]);
            let e = b - a;
            let f = c - a;
            let det = e.x() * f.y() - e.y() * f.x();
            if det.abs() < 1e-8 {
                continue;
            }
            let range = |x: f32, y: f32, z: f32, limit: usize| {
                x.min(y).min(z).ceil() as usize..=(x.max(y).max(z) as usize).min(limit - 1)
            };
            let [v0, v1, v2] = ids.map(|id| &mesh.vertices[id as usize]);
            for y in range(a.y(), b.y(), c.y(), height) {
                for x in range(a.x(), b.x(), c.x(), width) {
                    let dx = x as f32 - a.x();
                    let dy = y as f32 - a.y();
                    let j = (dx * f.y() - dy * f.x()) / det;
                    let k = (dy * e.x() - dx * e.y()) / det;
                    let i = 1. - j - k;
                    if i.min(j).min(k) < -1e-5 {
                        continue;
                    }
                    let depth = a.z() + e.z() * j + f.z() * k;
                    let dst = &mut pixels[y * width + x];
                    if dst.depth >= depth {
                        continue;
                    }
                    let uv = |n: usize| v0.uv[n] * i + v1.uv[n] * j + v2.uv[n] * k;
                    let Some(rgb) = color(&part.surface, uv(0), uv(1)) else {
                        continue;
                    };
                    let n = v0.normal * i + v1.normal * j + v2.normal * k;
                    let normal = Vec3::new(n.dot(r), -n.dot(up), n.dot(front).abs().max(0.12))
                        .normalize_or_zero();
                    *dst = Pixel {
                        rgb,
                        normal,
                        alpha: 1.,
                        depth,
                    };
                }
            }
        }
    }
    filter(&pixels, width)
}

// A horizontal sheet through the centre of a narrow crown is visible as a
// shelf in profile. Drape the cap over the actual top silhouette instead.
// Extrapolate depth across transparent texels from the nearest occupied
// neighbourhood so that triangles on the rim never drop to the foot.
fn crown_depth(depth: &[Pixel], u: f32, v: f32) -> f32 {
    let x = u * 8. - 0.5;
    let y = v * 8. - 0.5;
    let distance = |i: usize| (x - (i % 8) as f32).powi(2) + (y - (i / 8) as f32).powi(2);
    let covered = || depth.iter().enumerate().filter(|(_, p)| p.alpha > 0.);
    let radius = covered().map(|(i, _)| distance(i)).fold(64., f32::min) + 2.;
    let mut weight = 0.;
    let mut value = 0.;
    for (i, p) in covered() {
        let w = (radius - distance(i)).max(0.) * p.alpha;
        value += w * p.depth;
        weight += w;
    }
    if weight > 0. { value / weight } else { 0.5 }
}

pub(super) fn bake(parts: &[Part]) -> Result<Canopy, Error> {
    let points = || {
        parts
            .iter()
            .flat_map(|p| p.levels[0].vertices.iter().map(|v| v.position))
    };
    let mut min = Vec3::ONE * 1e6;
    let mut max = -min;
    for p in points() {
        min = Vec3::new(min.x().min(p.x()), min.y().min(p.y()), min.z().min(p.z()));
        max = Vec3::new(max.x().max(p.x()), max.y().max(p.y()), max.z().max(p.z()));
    }
    let center = (min + max) * 0.5;
    let r = points()
        .map(|p| {
            let d = p - center;
            d.x().hypot(d.z())
        })
        .fold(0., f32::max);
    let size = [r * 2. * GUTTER, (max.y() - min.y()) * GUTTER];
    if size.iter().any(|v| *v < 1e-6) {
        return Err(Error::Invalid("tree bounds"));
    }
    let mut result = Canopy {
        center,
        size,
        color: vec![0; Canopy::map_bytes()],
        normal_depth: vec![0; Canopy::map_bytes()],
        relief: Mesh::default(),
    };
    let layout = ViewLayout::for_size(size);
    for view in 0..VIEW_COUNT {
        let tile = layout.tile(view);
        let image = render(parts, tile, center, size);
        // Fit the two crossing crown sheets and top cap to the filtered front
        // surface. Keep depth shallow so the two sheets still meet at the bole.
        if matches!(view, 0 | 2 | 8) {
            let mut depth = image.clone();
            for i in 0..4 {
                depth = filter(&depth, tile.extent[0] >> i);
            }
            let cells = if view == 8 { [8, 8] } else { [4, 8] };
            // Leave the skyline to the side projections. The top sheet
            // fills the centre for elevated views, inside their outline.
            let extent = if view == 8 {
                [size[0] * 0.78, size[1]]
            } else {
                size
            };
            let [width, height] = tile.extent.map(|n| n >> 4);
            grid(&mut result.relief, tile, cells, center, extent, |u, v| {
                let x = (u * (width - 1) as f32).round() as usize;
                let y = (v * (height - 1) as f32).round() as usize;
                let p = depth[y * width + x];
                if view == 8 {
                    (crown_depth(&depth, u, v) - 0.5) * size[1]
                } else if p.alpha > 0. {
                    (p.depth - 0.5) * size[0] * 0.32
                } else {
                    0.
                }
            });
        }
        store(&mut result, tile, image);
    }
    if !result.color.as_chunks::<4>().0.iter().any(|p| p[3] >= 85) {
        return Err(Error::Invalid("empty tree silhouette"));
    }
    Ok(result)
}
