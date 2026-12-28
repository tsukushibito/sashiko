//! Terrain outside the screen cannot recover the silhouettes of trees,
//! talus or the gap below the bridge. Rasterize one stationary vertical
//! interval per texel in a local square on the second level of the land map.
//! Light, parallax and water normals remain live in the reflection pass.
use super::*;
use crate::{
    terrain::{BlockFinish, StreamReach},
    vegetation::model::ViewLayout,
};

struct Columns {
    bounds: [f32; 3],
    size: [usize; 2],
    data: Vec<[f32; 4]>,
}

impl Columns {
    fn new(area: StreamReach, size: [usize; 2]) -> Self {
        let [w, d] = [0, 1].map(|i| area.max[i] - area.min[i]);
        let side = w.max(d) + 100.;
        let [x, z] = [0, 1].map(|i| (area.min[i] + area.max[i] - side) * 0.5);
        Self {
            bounds: [x, z, side],
            size,
            data: vec![[0.; 4]; size[0] * size[1]],
        }
    }

    fn paint(
        &mut self,
        centre: [f32; 2],
        radius: f32,
        mut sample: impl FnMut(f32, f32) -> Option<[f32; 4]>,
    ) {
        let [x, z, side] = self.bounds;
        let [w, h] = self.size;
        let [a, b] = [centre[0] - x, centre[1] - z];
        let rect = |c: f32, n: usize| {
            let scale = n as f32 / side;
            ((c - radius) * scale).max(0.) as usize..(((c + radius) * scale).ceil() as usize).min(n)
        };
        for j in rect(b, h) {
            let dz = (j as f32 + 0.5) * side / h as f32 - b;
            for i in rect(a, w) {
                let dx = (i as f32 + 0.5) * side / w as f32 - a;
                let Some([lo, hi, albedo, coverage]) = sample(dx, dz) else {
                    continue;
                };
                let pixel = &mut self.data[j * w + i];
                if hi <= lo || coverage < 0.04 {
                    continue;
                }
                // Conserve the underside of the span. Join courses separated
                // by mortar but never bridge the air between a boulder and
                // the deck, or let a rail replace the deck below it. Solid
                // texels have full coverage and use negative reflectance.
                if pixel[2] < 0. {
                    if albedo >= 0. || lo > pixel[1] + 0.02 {
                        continue;
                    }
                    if hi >= pixel[0] - 0.02 {
                        if lo < pixel[0] {
                            pixel[0] = lo;
                            pixel[2] = albedo;
                        }
                        pixel[1] = pixel[1].max(hi);
                        continue;
                    }
                } else if albedo >= 0. && pixel[3] >= coverage * 0.73 && pixel[1] > pixel[3] * hi {
                    continue;
                }
                *pixel = [lo * coverage, hi * coverage, albedo * coverage, coverage];
            }
        }
    }
}

impl Source {
    pub(in crate::landscape::render) fn reflectors(
        &self,
        area: StreamReach,
        ground: &Ground,
        size: [usize; 2],
        dest: &mut Vec<[u8; 8]>,
    ) -> [f32; 3] {
        let mut map = Columns::new(area, size);
        // Mip 3 of the top view stores occupied area and the highest
        // surface of the actual model in its own rotated coordinates.
        const MIP: usize = 3;
        let start = (0..MIP).map(|n| (Canopy::SIDE >> n).pow(2)).sum::<usize>();
        for tree in &self.sites {
            let crown = &self.models[tree.key].tree.canopy;
            let top = ViewLayout::for_size(crown.size).tile(8);
            let [s, c] = tree.turn;
            let width = tree.width;
            let span = tree.height * crate::vegetation::model::GUTTER;
            let center = tree.center;
            map.paint([center.x(), center.z()], width * 0.72, |x, z| {
                let u = (c * x + s * z) / width + 0.5;
                let v = (-s * x + c * z) / width + 0.5;
                if !(0. ..1.).contains(&u) || !(0. ..1.).contains(&v) {
                    return None;
                }
                let [w, h] = top.extent().map(|n| (n >> MIP) as f32);
                let i = 4 * (start + top.index(MIP, (u * w) as usize, (v * h) as usize));
                let a = f32::from(crown.color[i + 3]) / 255.;
                if a < 0.05 {
                    return None;
                }
                let hi = center.y() + (f32::from(crown.normal_depth[i + 3]) / 255. - 0.5) * span;
                let ground = tree.root.y();
                let lo = if tree.trunk > 0. {
                    ground + 0.23 * tree.height
                } else {
                    ground
                };
                let green = (f32::from(crown.color[i + 1]) / 255.).powf(2.2);
                Some([lo, hi, green.clamp(0.026, 0.35), a])
            });
        }
        for rock in ground.rocks.iter().flat_map(|f| &f.instances) {
            let pose = rock.pose;
            let [w, h, d] = pose.size.to_array();
            if w.max(d) < 0.58 {
                continue;
            }
            let [x, y, z] = pose.center.to_array();
            let (s, c) = pose.yaw.sin_cos();
            map.paint([x, z], 0.6 * w.max(d), |u, v| {
                let r = ((c * u + s * v) / w).powi(2) + ((c * v - s * u) / d).powi(2);
                (r < 0.25).then(|| {
                    let radius = (0.25 - r).sqrt() * h;
                    [y - radius, y + radius, -0.107 + 0.055 * rock.wetness, 1.]
                })
            });
        }
        for b in ground
            .scene
            .blocks
            .iter()
            .filter(|b| b.finish != BlockFinish::Plain)
        {
            let [w, h, d] = b.size;
            let (s, c) = b.yaw.sin_cos();
            let [x, y, z] = b.base;
            let tone = 0.64 * (f32::from(b.tint[1]) / 255.).powf(2.2);
            map.paint([x, z], 0.5 * w.hypot(d), |u, v| {
                ((c * u + s * v).abs() <= w * 0.5 && (c * v - s * u).abs() <= d * 0.5).then_some([
                    y,
                    y + h,
                    -tone,
                    1.,
                ])
            });
        }
        dest.extend(map.data.into_iter().map(WaterSurface::pack_texel));
        map.bounds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crowns_filter_over_empty_space_but_never_erase_the_gap_below_a_bridge() {
        let mut map = Columns::new(
            StreamReach {
                min: [0., 0.],
                max: [20., 12.],
                seed: 1,
            },
            [120, 60],
        );
        let p = [10.5, 7.];
        let index = 30 * 120 + 60;
        map.paint(p, 0.44, |_, _| Some([4., 16., 0.25, 0.5]));
        assert_eq!(map.data[index], [2., 8., 0.125, 0.5]);
        map.paint(p, 0.44, |_, _| Some([2., 9., 0.34, 0.5]));
        assert_eq!(map.data[index][1], 8.);
        map.paint(p, 0.44, |_, _| Some([-0.1, 0.2, -0.09, 1.]));
        assert_eq!(map.data[index], [-0.1, 0.2, -0.09, 1.]);
        for sample in [
            [0.207, 0.6, -0.14, 1.],
            [0.6, 0.72, -0.17, 1.],
            [1.18, 1.3, -0.11, 1.],
            [3., 24., 0.21, 1.],
        ] {
            map.paint(p, 0.44, |_, _| Some(sample));
        }
        assert_eq!(map.data[index], [-0.1, 0.72, -0.09, 1.]);
        map.paint(p, 0.44, |_, _| Some([-1.4, -0.8, -0.04, 1.]));
        assert_eq!(map.data[index], [-1.4, -0.8, -0.04, 1.]);
        assert_eq!(map.data.iter().filter(|c| c[3] > 0.).count(), 1);
    }
}
