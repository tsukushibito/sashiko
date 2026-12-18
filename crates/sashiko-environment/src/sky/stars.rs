//! Preparation only. No filesystem or renderer dependencies.
use super::*;
const W: usize = 2048;
const H: usize = 1536;
const TILE: usize = 512;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stars {
    pub count: usize,
    pub seed: u32,
    pub brightness: f32,
    pub twinkle: f32,
    pub speed: f32,
    pub axis: [f32; 3],
    pub angle_deg: f32,
    pub period_days: f32,
    pub intensity: [f32; 2],
    pub power: f32,
    /// Point size control. The core sigma in screen pixels is 0.30 + 0.13 * size.
    pub size: [f32; 2],
    pub palette: Vec<[f32; 3]>,
    /// Optional color temperature interval in kelvin, overrides palette.
    pub kelvin: Option<[f32; 2]>,
    pub clusters: Vec<Cluster>,
}
impl Default for Stars {
    fn default() -> Self {
        Self {
            count: 6000,
            seed: 42,
            brightness: 1.,
            twinkle: 0.15,
            speed: 1.,
            axis: [0., 0.57, -0.82],
            angle_deg: 0.,
            period_days: 0.99727,
            intensity: [0.00004, 0.009],
            power: 9.,
            size: [0.5, 1.1],
            palette: vec![[1., 0.85, 0.69], [0.73, 0.8, 1.], [1.; 3]],
            kelvin: None,
            clusters: vec![],
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Cluster {
    pub azimuth_deg: f32,
    pub altitude_deg: f32,
    pub radius_deg: f32,
    pub count: usize,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Star {
    pub azimuth_deg: f32,
    pub altitude_deg: f32,
    pub brightness: f32,
    pub color: [f32; 3],
    pub size: f32,
}
impl Default for Star {
    fn default() -> Self {
        Self {
            azimuth_deg: 0.,
            altitude_deg: 0.,
            brightness: 0.15,
            color: [1.; 3],
            size: 1.,
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Band {
    pub normal: [f32; 3],
    pub width_deg: f32,
    pub density: f32,
    pub brightness: f32,
    pub color: [f32; 3],
    pub seed: u32,
}
impl Default for Band {
    fn default() -> Self {
        Self {
            normal: [0.6, 0.3, 0.7],
            width_deg: 20.,
            density: 0.8,
            brightness: 1.,
            color: [0.71, 0.76, 1.],
            seed: 87,
        }
    }
}
fn range([lo, hi]: [f32; 2], a: f32, b: f32) -> bool {
    (a..=b).contains(&lo) && (lo..=b).contains(&hi)
}
fn coords(a: f32, h: f32) -> bool {
    valid_angle(a) && (-90. ..=90.).contains(&h)
}
impl Sky {
    pub(super) fn validate_stars(&self) -> Result<(), &'static str> {
        let s = &self.stars;
        if s.count > 65536
            || self.star.len() > 65536 - s.count
            || !valid_axis(s.axis)
            || !valid_angle(s.angle_deg)
            || !valid_period(s.period_days)
            || !range(s.size, 0.25, 4.)
            || !range(s.intensity, 0., 4.)
            || !(0. ..=1.).contains(&s.twinkle)
            || !(0. ..=20.).contains(&s.speed)
            || !(0. ..=100.).contains(&s.brightness)
            || !(0.01..=20.).contains(&s.power)
            || s.palette.is_empty()
            || s.palette.iter().any(|&c| !valid_color(c))
            || s.kelvin.is_some_and(|k| !range(k, 1000., 40000.))
        {
            return Err("invalid stars");
        }
        let mut left = s.count;
        for c in &s.clusters {
            if c.count > left
                || !coords(c.azimuth_deg, c.altitude_deg)
                || !(0. ..=90.).contains(&c.radius_deg)
            {
                return Err("invalid star cluster");
            }
            left -= c.count;
        }
        for a in &self.star {
            if !coords(a.azimuth_deg, a.altitude_deg)
                || !valid_color(a.color)
                || !(0. ..=4.).contains(&a.brightness)
                || !(0.25..=4.).contains(&a.size)
            {
                return Err("invalid fixed star");
            }
        }
        for b in &self.milky_way {
            if !valid_axis(b.normal)
                || !valid_color(b.color)
                || !(0.1..=180.).contains(&b.width_deg)
                || !(0. ..=1.).contains(&b.density)
                || !(0. ..=100.).contains(&b.brightness)
            {
                return Err("invalid sky band");
            }
        }
        Ok(())
    }
}
fn hash(mut n: u32) -> u32 {
    n = (n ^ (n >> 16)).wrapping_mul(0x7feb352d);
    n = (n ^ (n >> 15)).wrapping_mul(0x846ca68b);
    n ^ (n >> 16)
}
struct Random(u32);
impl Random {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e3779b9);
        (hash(self.0) >> 8) as f32 / 16777216.
    }
    fn between(&mut self, [a, b]: [f32; 2]) -> f32 {
        a + self.next() * (b - a)
    }
}
// Piecewise linear palette of warm, neutral and blue-white stellar colors.
fn temperature(k: f32) -> [f32; 3] {
    let mut prev = (1000., Vec3::new(1., 0.04, 0.));
    for (end, rgb) in [
        (3000., [1., 0.45, 0.15]),
        (6500., [1., 1., 1.]),
        (10000., [0.61, 0.73, 1.]),
        (40000., [0.34, 0.48, 1.]),
    ] {
        let next = Vec3::from(rgb);
        if k <= end {
            return (prev.1 + (next - prev.1) * ((k - prev.0) / (end - prev.0))).to_array();
        }
        prev = (end, next);
    }
    prev.1.to_array()
}
/// RGBA8 linear UNORM. Stellar RGB encodes sqrt(radiance / 4), alpha is a
/// stable density threshold. Lunar tiles are linear reflectance.
pub struct Atlas(pub Vec<u8>);
impl Atlas {
    pub const EXTENT: [u32; 2] = [W as u32, (H + TILE) as u32];
    /// Replace a single authored moon tile with tightly packed linear RGB8.
    pub fn set_moon(&mut self, i: usize, rgb: &[u8]) -> Result<(), &'static str> {
        if i >= MAX_MOONS || rgb.len() != TILE * TILE * 3 {
            return Err("expected 512x512 moon");
        }
        for (n, p) in rgb.as_chunks::<3>().0.iter().enumerate() {
            let k = 4 * ((H + n / TILE) * W + i * TILE + n % TILE);
            self.0[k..k + 3].copy_from_slice(p);
        }
        Ok(())
    }
}

// Match point_stars in celestial.hlsli. One lookup per sky pixel, bounded
// work even for deliberately coincident clusters. Duplicate to neighbours
// across edges and corners so the point spread is continuous across bins.
#[derive(Default)]
struct Catalog {
    bins: Vec<Vec<[u8; 12]>>,
}
impl Catalog {
    fn star(&mut self, d: Vec3, size: f32, color: [f32; 3], intensity: f32, rank: u8) {
        if self.bins.is_empty() {
            self.bins.resize_with(6 * 64 * 64, Vec::new);
        }
        let d = d.to_array();
        let phase = hash(d[0].to_bits() ^ d[1].to_bits()) as u8;
        let [r, g, b] = color.map(|v| (127.5 * (intensity * v).sqrt()).round() as u8);
        for axis in 0..3 {
            let m = d[axis].abs();
            if m < 0.5 {
                continue;
            }
            let x = (d[(axis + 1) % 3] / m + 1.) * 32.;
            let y = (d[(axis + 2) % 3] / m + 1.) * 32.;
            let face = axis + if d[axis] < 0. { 3 } else { 0 };
            let start = |v: f32| (v - 0.5).floor() as i32;
            for j in start(y).max(0)..=(start(y) + 1).min(63) {
                for i in start(x).max(0)..=(start(x) + 1).min(63) {
                    let coord = |p: f32, c: i32| {
                        (((p - c as f32 + 0.5) * 32767.5).round() as u16).to_le_bytes()
                    };
                    let [u, v] = coord(x, i);
                    let [s, t] = coord(y, j);
                    let bin = (face * 64 + j as usize) * 64 + i as usize;
                    self.bins[bin].push([
                        u,
                        v,
                        s,
                        t,
                        r,
                        g,
                        b,
                        rank,
                        (size * 63.75).round() as u8,
                        phase,
                        0,
                        0,
                    ]);
                }
            }
        }
    }
    fn write(self, out: &mut Atlas) {
        let mut next = 0u32;
        for (idx, mut bin) in self.bins.into_iter().enumerate() {
            if bin.is_empty() {
                continue;
            }
            // Explicitly placed stars have priority, then strongest flux.
            if bin.len() > 24 {
                bin.sort_unstable_by_key(|p| (p[7] != 0, 255 - p[4].max(p[5]).max(p[6])));
                bin.truncate(24);
            }
            let k = 4 * (idx / 64 * W + 1024 + idx % 64);
            let [a, b, c, _] = next.to_le_bytes();
            out.0[k..k + 4].copy_from_slice(&[a, b, c, bin.len() as u8]);
            let offset = 4 * 512 * W + 12 * next as usize;
            out.0[offset..offset + 12 * bin.len()].copy_from_slice(bin.as_flattened());
            next += bin.len() as u32;
        }
    }
}

// Continuous value noise on the sphere avoids stretched structures at
// the poles and a discontinuity at the longitude seam.
fn noise(d: Vec3, seed: u32) -> f32 {
    let [x, y, z] = d.to_array();
    let cell = |v: f32| v.floor() as i32 as u32;
    let fade = |v: f32| {
        let f = v - v.floor();
        f * f * (3. - 2. * f)
    };
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let at = |i, j, k| {
        let u = cell(x).wrapping_add(i).wrapping_mul(73856093);
        let v = cell(y).wrapping_add(j).wrapping_mul(19349663);
        let w = cell(z).wrapping_add(k).wrapping_mul(83492791);
        (hash(seed ^ u ^ v ^ w) >> 8) as f32 / 16777216.
    };
    let line = |j, k| mix(at(0, j, k), at(1, j, k), fade(x));
    let plane = |k| mix(line(0, k), line(1, k), fade(y));
    mix(plane(0), plane(1), fade(z))
}
fn clouds(d: Vec3, seed: u32) -> f32 {
    0.42 * noise(d, seed)
        + 0.28 * noise(d * 2.1, seed)
        + 0.17 * noise(d * 4.4, seed)
        + 0.09 * noise(d * 9.1, seed)
        + 0.04 * noise(d * 19., seed)
}
impl PreparedSky {
    /// Immutable, linear RGBA8. Build once per authored sky, outside drawing.
    pub fn atlas(&self) -> Atlas {
        let cfg = &self.0;
        let s = &cfg.stars;
        let mut out = Atlas(vec![0; 4 * W * (H + TILE)]);
        let mut catalog = Catalog::default();
        for b in &cfg.milky_way {
            let normal = Vec3::from(b.normal).normalize_or_zero();
            let width = (0.5 * b.width_deg.to_radians()).sin();
            for y in 0..512 {
                let (h, r) = ((0.5 - (y as f32 + 0.5) / 512.) * std::f32::consts::PI).sin_cos();
                for x in 0..1024 {
                    let (u, v) = (TAU * ((x as f32 + 0.5) / 1024. - 0.5)).sin_cos();
                    let d = Vec3::new(u * r, h, -v * r);
                    let q = d.dot(normal) / width;
                    if q.abs() > 1. {
                        continue;
                    }
                    let gas = clouds(d * 9., b.seed);
                    let lane = q + 0.96 * (clouds(d * 7., !b.seed) - 0.5);
                    let dust = 1. - 0.72 * (-90. * lane * lane).exp();
                    let grain = noise(d * 330., b.seed);
                    let f = 0.0016
                        * b.brightness
                        * b.density
                        * gas.powi(3)
                        * dust
                        * (0.55 + grain)
                        * (1. - q * q).powi(4);
                    for (i, c) in b.color.iter().enumerate() {
                        let p = &mut out.0[4 * (y * W + x) + i];
                        let prev = (*p as f32 / 255.).powi(2);
                        *p = (255. * (prev + 100. * f * c).sqrt()).round() as u8;
                    }
                }
            }
        }
        let mut rng = Random(s.seed);
        let mut groups = s
            .clusters
            .iter()
            .flat_map(|c| std::iter::repeat_n(c, c.count));
        for _ in 0..s.count {
            let a = rng.next() * TAU;
            let d = if let Some(c) = groups.next() {
                let axis = direction(c.azimuth_deg, c.altitude_deg);
                let side = axis
                    .cross(if axis.y().abs() > 0.99 {
                        Vec3::X
                    } else {
                        Vec3::Y
                    })
                    .normalize_or_zero();
                rotate(
                    rotate(axis, side, rng.next() * c.radius_deg.to_radians()),
                    axis,
                    a,
                )
            } else {
                let y = rng.next() * 2. - 1.;
                let r = (1. - y * y).sqrt();
                Vec3::new(r * a.sin(), y, -r * a.cos())
            };
            let [lo, hi] = s.intensity;
            let brightness = lo + (hi - lo) * rng.next().powf(s.power);
            let color = match s.kelvin {
                Some(k) => temperature(rng.between(k)),
                None => s.palette[hash(rng.next().to_bits()) as usize % s.palette.len()],
            };
            catalog.star(
                d,
                rng.between(s.size),
                color,
                brightness,
                1 + (rng.next() * 254.) as u8,
            );
        }
        for a in &cfg.star {
            catalog.star(
                direction(a.azimuth_deg, a.altitude_deg),
                a.size,
                a.color,
                a.brightness,
                0,
            )
        }
        catalog.write(&mut out);
        for i in 0..cfg.moons.len() {
            for y in 0..TILE {
                for x in 0..TILE {
                    let k = ((y + H) * W + i * TILE + x) * 4;
                    let u = x as f32 / 512.;
                    let v = y as f32 / 512.;
                    let d = Vec3::new(u, v, i as f32);
                    let mare = clouds(d * 6., 127 + i as u32);
                    let rough = clouds(d * 60., 71);
                    let l = (136.
                        + 66. * ((mare - 0.37) * 6.).clamp(0., 1.)
                        + 83. * (rough - 0.5)
                        + (hash(k as u32) & 15) as f32) as u8;
                    out.0[k..k + 4].copy_from_slice(&[l, l, l, 255]);
                }
            }
        }
        out
    }
}
