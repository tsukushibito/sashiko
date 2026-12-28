//! Local current around emergent rocks. The grid is built and dropped
//! with the water mesh. No camera, readback or per-frame field simulation.
use crate::terrain::{RockField, StreamReach};
use sashiko_math::Vec3;

const CELL: f32 = 3.;

#[derive(Clone, Copy)]
struct Stone {
    centre: Vec3,
    radius: f32,
    half_height: f32,
}

pub(super) struct Reach {
    bounds: StreamReach,
    row: usize,
    bins: Vec<Vec<Stone>>,
}

impl Reach {
    pub fn new(bounds: StreamReach, field: Option<&RockField>) -> Self {
        let [nx, nz] = [0, 1].map(|i| ((bounds.max[i] - bounds.min[i]) / CELL).ceil() as usize + 3);
        let mut grid = Self {
            bounds,
            row: nx,
            bins: vec![Vec::new(); nx * nz],
        };
        for rock in field.into_iter().flat_map(|f| &f.instances) {
            let p = rock.pose;
            let radius = 0.46 * (p.size.x() * p.size.z()).sqrt();
            if radius < 0.11 || bounds.margin([p.center.x(), p.center.z()]) < -CELL {
                continue;
            }
            let index = grid.index([p.center.x(), p.center.z()]);
            grid.bins[index].push(Stone {
                centre: p.center,
                radius: radius.min(1.45),
                half_height: 0.48 * p.size.y(),
            });
        }
        grid
    }

    fn index(&self, point: [f32; 2]) -> usize {
        let [x, z] = [0, 1]
            .map(|i| (((point[i] - self.bounds.min[i]) / CELL).floor() as i32 + 1).max(0) as usize);
        z * self.row + x
    }

    /// Deflect on approach and trail a narrowing, aerated wake downstream.
    /// Displaced flow is only a shading quantity. The footprint, free
    /// surface, collision and contact tests keep the exact same triangles.
    pub fn flow(&self, p: Vec3, velocity: &mut [f32; 2]) -> f32 {
        let point = [p.x(), p.z()];
        let weight = (self.bounds.margin(point) * 0.5).clamp(0., 1.);
        let speed = velocity[0].hypot(velocity[1]);
        if weight <= 0. || speed < 0.04 {
            return 0.;
        }
        let [u, v] = velocity.map(|d| d / speed);
        let index = self.index(point);
        let mut peak = 0.0_f32;
        let mut bend = 0.;
        let mut drive = 0.;
        for row in [index - self.row, index, index + self.row] {
            for stone in self.bins[row - 1..=row + 1].iter().flatten() {
                let q = p - stone.centre;
                let h = q.y().abs() / stone.half_height;
                let d2 = q.x() * q.x() + q.z() * q.z();
                if h >= 1.12 || d2 >= CELL * CELL {
                    continue;
                }
                let exposure = ((1.12 - h) * 3.3).min(1.);
                let r = (stone.radius * (1. - 0.72 * h * h).sqrt()).max(0.12);
                let x = (q.x() * u + q.z() * v) / r;
                let z = (q.z() * u - q.x() * v) / r;
                let d = d2.sqrt() / r;
                let rim = (1. - ((d - 1.) * 1.46).abs()).max(0.);
                let bow = ((2.1 - d) * 0.95).clamp(0., 1.);
                let wake = ((x - 0.28) * 1.5).clamp(0., 1.)
                    * (1. - (x - 1.) * 0.29).clamp(0., 1.)
                    * (1. - z.abs() / (1.15 + 0.08 * x.max(0.))).max(0.);
                let impact = weight * exposure * (1. - d2 / (CELL * CELL));
                let strength = (rim * 0.96).max(0.87 * wake).max(bow * 0.45) * impact;
                if strength > peak {
                    peak = strength;
                    bend = (z * 1.7).clamp(-1., 1.)
                        * (-x * 1.6).clamp(-0.64, 1.)
                        * bow
                        * impact
                        * 0.76;
                    drive = ((z.abs() - x.abs()) * 0.46 * bow - 0.4 * wake) * impact;
                }
            }
        }
        *velocity = [
            (u * (1. + drive) - v * bend) * speed,
            (v * (1. + drive) + u * bend) * speed,
        ];
        peak
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rock_parts_stream_on_each_side_and_leaves_a_downstream_wake() {
        let mut reach = Reach::new(
            StreamReach {
                min: [-7.; 2],
                max: [8.; 2],
                seed: 1,
            },
            None,
        );
        let index = reach.index([0., 0.]);
        reach.bins[index].push(Stone {
            centre: Vec3::ZERO,
            radius: 0.91,
            half_height: 0.6,
        });
        let sample = |x, y, z| {
            let mut v = [1.2, 0.];
            let foam = reach.flow(Vec3::new(x, y, z), &mut v);
            (foam, v)
        };
        let (left, a) = sample(-0.61, 0., 0.7);
        let (right, b) = sample(-0.61, 0., -0.7);
        assert!(left > 0.5 && right == left && a[1] > 0. && a[1] == -b[1]);
        let (wake, v) = sample(1.8, 0., 0.);
        assert!(wake > sample(-1.8, 0., 0.).0 && v[0] < 1.2 && v[0] > 0.);
        for p in [[0., 1., 0.], [3., 0., 0.], [-7., 0., 0.], [9., 0., 0.]] {
            assert_eq!(sample(p[0], p[1], p[2]), (0., [1.2, 0.]));
        }
        assert_eq!(reach.flow(Vec3::ZERO, &mut [0., 0.]), 0.);
    }
}
