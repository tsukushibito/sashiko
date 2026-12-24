//! Eight fitted buttresses share the upper part of the original root map.
//! The fine roots still tile the untouched distal rows. One unbroken turn
//! per shaft keeps the flake projection independent of the wood grain UVs.
use super::*;

pub struct RootChart {
    slot: usize,
    arcs: Vec<f32>,
    stride: usize,
    samples: Vec<Sample>,
    pub plates: Vec<Option<[f32; 3]>>,
}

#[derive(Clone, Copy)]
struct Sample {
    wood: [f32; 2],
    turn: [f32; 2],
    // Stem azimuth, arc length, signed distance to the trunk.
    contact: [f32; 3],
}

pub struct RootSample {
    pub wood: [f32; 2],
    pub stem: [f32; 2],
    pub weight: f32,
    /// Cosine and sine of the angle from stem tangent to root tangent.
    pub turn: [f32; 2],
}

impl Sample {
    fn between(self, b: Self, t: f32) -> Self {
        let [u, s, d] = self.contact;
        let delta = (b.contact[0] - u + 0.5).rem_euclid(1.) - 0.5;
        Self {
            wood: std::array::from_fn(|i| self.wood[i] + t * (b.wood[i] - self.wood[i])),
            turn: std::array::from_fn(|i| self.turn[i] + t * (b.turn[i] - self.turn[i])),
            contact: [
                u + t * delta,
                s + t * (b.contact[1] - s),
                d + t * (b.contact[2] - d),
            ],
        }
    }
}

impl RootChart {
    pub const BORDER: usize = 8;
    pub const WIDTH: usize = Chart::WIDTH / 2 - 2 * Self::BORDER;
    pub const HEIGHT: usize = 312 - 2 * Self::BORDER;

    pub fn origin(&self) -> [usize; 2] {
        [
            self.slot % 2 * (Self::WIDTH + 2 * Self::BORDER),
            self.slot / 2 * (Self::HEIGHT + 2 * Self::BORDER),
        ]
    }

    pub(super) fn length(&self) -> f32 {
        *self.arcs.last().unwrap()
    }

    pub(in crate::tree::pine) fn fit(
        slot: usize,
        arcs: Vec<f32>,
        stride: usize,
        points: &mut [Vertex],
        contact: impl Fn(&Vertex) -> ([f32; 3], [f32; 2]),
    ) -> Self {
        let (tip, rings) = points.split_last_mut().unwrap();
        let chart = Self {
            slot,
            arcs,
            stride,
            samples: rings
                .iter()
                .map(|p| {
                    let (contact, turn) = contact(p);
                    Sample {
                        wood: p.uv,
                        contact,
                        turn,
                    }
                })
                .collect(),
            plates: vec![None; Self::WIDTH * Self::HEIGHT],
        };
        let [x, y] = chart.origin();
        assert!(
            y + Self::HEIGHT + 2 * Self::BORDER
                < (bark::DISTAL_START * Chart::HEIGHT as f32) as usize
        );
        let uv = |u: f32, t: f32| {
            [
                ((x + Self::BORDER) as f32 + u * Self::WIDTH as f32) / Chart::WIDTH as f32,
                ((y + Self::BORDER + 2) as f32 + t * (Self::HEIGHT - 4) as f32)
                    / Chart::HEIGHT as f32,
            ]
        };
        for (ring, arc) in rings.chunks_exact_mut(stride).zip(&chart.arcs) {
            for (i, p) in ring.iter_mut().enumerate() {
                p.uv = uv(i as f32 / (stride - 1) as f32, arc / chart.length());
            }
        }
        tip.uv = uv(0.5, 1.);
        chart
    }

    /// Filtered wood coordinates and projection into the common stem chart.
    pub fn sample(&self, x: usize, y: usize, stem: &Chart) -> RootSample {
        let arc = (y as f32 - 1.5) * self.length() / (Self::HEIGHT - 4) as f32;
        let i = self
            .arcs
            .partition_point(|&a| a < arc)
            .clamp(1, self.arcs.len() - 1);
        let t = ((arc - self.arcs[i - 1]) / (self.arcs[i] - self.arcs[i - 1])).clamp(0., 1.);
        let u = (x as f32 + 0.5) * (self.stride - 1) as f32 / Self::WIDTH as f32;
        let row = |j| {
            let k: usize = j * self.stride + u as usize;
            self.samples[k].between(self.samples[k + 1], u.fract())
        };
        let sample = row(i - 1).between(row(i), t);
        let [u, s, d] = sample.contact;
        let v = (2. + s / stem.length() * (Chart::HEIGHT - 4) as f32) / Chart::HEIGHT as f32;
        let f = ((d - 0.01) / 0.14).clamp(0., 1.);
        let [c, s] = sample.turn;
        let length = c.hypot(s).max(1e-6);
        RootSample {
            wood: sample.wood,
            stem: [u.rem_euclid(1.), v],
            weight: 1. - f * f * (3. - 2. * f),
            turn: [c / length, s / length],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_interpolates_across_the_back_of_the_stem() {
        let sample = |u| Sample {
            wood: [0.25, 0.75],
            turn: [1., 0.],
            contact: [u, 0., 0.],
        };
        for (a, b) in [(0.99, 0.01), (0.01, 0.99)] {
            let u = sample(a).between(sample(b), 0.5).contact[0];
            assert!((u - u.round()).abs() < 1e-5);
        }
    }
}
