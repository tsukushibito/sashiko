//! A tree's local skyline in world space. Sky exposure affects water and
//! ambient light at every distance. Only the direct beam takes over from
//! VSM in the far field.
use super::{BTreeMap, SHADOW_DISTANCE, Site, Vec3};
use std::f32::consts::TAU;

const N: usize = 16;
const REACH: f32 = 22.;

#[derive(Clone, Copy, Default)]
pub(super) struct Horizon {
    /// Sine of the elevation of the top of the opaque part of the
    /// adjacent crowns. Empty azimuths have an unobstructed sky.
    skyline: [u8; N],
    sky: u8,
}

pub(super) struct Beam {
    sector: usize,
    fraction: f32,
    elevation: f32,
}
impl Beam {
    pub(super) fn new(sun: Option<Vec3>) -> Self {
        let d = sun.unwrap_or(Vec3::Y);
        let a = d.z().atan2(d.x()) * (N as f32 / TAU);
        Self {
            sector: (a.floor() as i32).rem_euclid(N as i32) as usize,
            fraction: a - a.floor(),
            elevation: d.y().clamp(0., 1.),
        }
    }
}

fn smooth(v: f32) -> f32 {
    let t = v.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Clone, Copy)]
struct Crown {
    center: [f32; 2],
    base: f32,
    h: f32,
    r: f32,
}
impl Crown {
    fn of(site: &Site) -> Self {
        Self {
            center: [site.center.x(), site.center.z()],
            base: site.root.y(),
            h: site.height,
            r: site.width * 0.465,
        }
    }

    fn horizon(self, around: impl Iterator<Item = Self>, axes: &[[f32; 2]; N]) -> Horizon {
        let mut field = [0f32; N];
        for other in around {
            let [dx, dz] = [0, 1].map(|i| other.center[i] - self.center[i]);
            let d2 = dx * dx + dz * dz;
            let above = other.base + 0.936 * other.h - (self.base + 0.522 * self.h);
            if above <= 0. || d2 > REACH * REACH {
                continue;
            }
            let radius = other.r.min(0.67 * other.h);
            let r2 = radius * radius;
            for (slot, [x, z]) in field.iter_mut().zip(axes) {
                let along = x * dx + z * dz;
                if along < 0. {
                    continue;
                }
                let lateral = x * dz - z * dx;
                let chord = r2 - lateral * lateral;
                if chord <= 0. {
                    continue;
                }
                // The highest point of the lobe is on the axis. Both
                // its chord and its height fall away towards its edges.
                let c = chord.sqrt();
                let top = above - 0.26 * (radius - c);
                if top <= 0. {
                    continue;
                }
                let d = (along - 0.55 * c).max(self.r * 0.516);
                *slot = slot.max(top / (d * d + top * top).sqrt());
            }
        }
        // The blocked share of horizontal cosine-weighted irradiance
        // below an elevation is sin²(elevation).
        let sky = field.iter().map(|v| v * v).sum::<f32>() / N as f32;
        Horizon {
            skyline: field.map(|x| (x * 255.).round() as u8),
            sky: (sky * 255.).round() as u8,
        }
    }
}

impl Horizon {
    pub(super) fn prepare(sites: &mut [Site]) {
        let axes = std::array::from_fn(|i| {
            let a = i as f32 * (TAU / N as f32);
            [a.cos(), a.sin()]
        });
        let mut cells = BTreeMap::<[i32; 2], Vec<(usize, Crown)>>::new();
        let cell = |tree: Crown| tree.center.map(|d| (d / REACH).floor() as i32);
        for (i, s) in sites.iter().enumerate() {
            let c = Crown::of(s);
            cells.entry(cell(c)).or_default().push((i, c));
        }
        for (i, s) in sites.iter_mut().enumerate() {
            let tree = Crown::of(s);
            let [x, z] = cell(tree);
            let around = (z - 1..=z + 1)
                .flat_map(|j| (x - 1..=x + 1).map(move |k| [k, j]))
                .filter_map(|id| cells.get(&id))
                .flatten()
                .filter_map(|&(j, c)| (j != i).then_some(c));
            s.horizon = tree.horizon(around, &axes);
        }
    }

    pub(super) fn cover(self, beam: &Beam, distance: f32) -> [u8; 2] {
        let weight = smooth((distance / SHADOW_DISTANCE - 0.72) / 0.70);
        let angle = |i: usize| f32::from(self.skyline[i % N]) / 255.;
        let h0 = angle(beam.sector);
        let h = h0 + (angle(beam.sector + 1) - h0) * beam.fraction;
        // Project a range of shoot heights, not a binary sun test.
        let sun = smooth(0.53 + (h - beam.elevation) * 2.49) * smooth(h * 4.);
        [
            (f32::from(self.sky) * 0.86).round() as u8,
            (255. * weight * sun).round() as u8,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn side_light_tracks_world_direction_without_darkening_an_isolated_crown() {
        let c = Crown {
            base: 0.,
            h: 10.,
            r: 3.,
            center: [0.; 2],
        };
        let axes = std::array::from_fn(|i| {
            let a = i as f32 * (TAU / N as f32);
            [a.cos(), a.sin()]
        });
        let gap = Beam::new(Some(-Vec3::X));
        let toward = Beam::new(Some(Vec3::X));
        let isolated = c.horizon(std::iter::empty(), &axes);
        assert_eq!(isolated.cover(&toward, 200.), [0, 0]);
        let forest = c.horizon(
            [Crown {
                center: [6., 0.],
                h: 14.,
                ..c
            }]
            .into_iter(),
            &axes,
        );
        let shade = forest.cover(&toward, 200.);
        assert!(shade[0] > 0 && shade[1] > 225);
        assert_eq!(forest.cover(&gap, 200.), [shade[0], 0]);
        assert_eq!(forest.cover(&toward, 10.), [shade[0], 0]);
        assert_eq!(forest.cover(&gap, 0.), [shade[0], 0]);
        assert!(forest.cover(&toward, 64.)[1] < shade[1]);
        assert!(forest.cover(&Beam::new(Some(Vec3::Y)), 200.)[1] < shade[1]);
    }
}
