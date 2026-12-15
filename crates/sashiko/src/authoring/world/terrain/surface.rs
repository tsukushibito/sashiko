//! Read-only measurements use the same mesh diagonal and offset samples
//! as the gameplay height grid, with one-sided differences at the boundary.
use super::TerrainRules;
use crate::asset::world::{Grid, Layers};
use crate::space::sculpt::TerrainEdits;
use serde::Serialize;
use std::io;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Measurement {
    pub xz: [f32; 2],
    pub y: f32,
    pub slope_deg: f32,
    pub normal: [f32; 3],
    /// Discrete Laplacian in inverse metres.
    pub curvature: f32,
    pub protected: bool,
}

pub struct Surface {
    bounds: [[i16; 2]; 2],
    step: f32,
    rules: TerrainRules,
    terrain: TerrainEdits,
}

impl Surface {
    pub fn new(grid: &Grid, rules: TerrainRules, layers: &Layers) -> io::Result<Self> {
        Ok(Self {
            bounds: grid.lattice_bounds()?,
            step: f32::from(grid.step_m),
            rules,
            terrain: TerrainEdits::from_samples(layers.terrain.clone())
                .map_err(io::Error::other)?,
        })
    }

    fn extent(&self, axis: usize) -> [f32; 2] {
        self.bounds.map(|p| f32::from(p[axis]) * self.step)
    }

    pub fn contains(&self, xz: [f32; 2]) -> bool {
        xz.into_iter().enumerate().all(|(i, c)| {
            let [lo, hi] = self.extent(i);
            (lo..=hi).contains(&c)
        })
    }

    pub fn height(&self, xz: [f32; 2]) -> io::Result<f32> {
        if !self.contains(xz) {
            return Err(io::Error::other("survey outside world"));
        }
        // The positive neighbour has zero weight at the far edge. Even
        // in that case the project callback may only see valid addresses.
        let y = self.terrain.height(xz.map(|c| c / self.step), |p| {
            self.rules.bounded_base(self.bounds, p)
        });
        if !y.is_finite() {
            return Err(io::Error::other("invalid survey height"));
        }
        Ok(y)
    }

    pub fn measure(&self, xz: [f32; 2]) -> io::Result<Measurement> {
        let step = self.step;
        let y = self.height(xz)?;
        let mut gradient = [0.; 2];
        let mut curvature = 0.;
        for i in 0..2 {
            let [lo, hi] = self.extent(i);
            let mut a = xz;
            let mut b = xz;
            a[i] = (a[i] - step).max(lo);
            b[i] = (b[i] + step).min(hi);
            let (before, after) = (self.height(a)?, self.height(b)?);
            gradient[i] = (after - before) / (b[i] - a[i]);
            if a[i] < xz[i] && b[i] > xz[i] {
                curvature += 2. * ((after - y) / (b[i] - xz[i]) - (y - before) / (xz[i] - a[i]))
                    / (b[i] - a[i]);
            }
        }
        let [dx, dz] = gradient;
        let norm = (1. + dx * dx + dz * dz).sqrt();
        if !norm.is_finite() || !curvature.is_finite() {
            return Err(io::Error::other("invalid survey gradient"));
        }
        Ok(Measurement {
            xz,
            y,
            slope_deg: dx.hypot(dz).atan().to_degrees(),
            normal: [-dx / norm, 1. / norm, -dz / norm],
            curvature,
            protected: !(self.rules.editable)(xz.map(|c| (c / step).round() as i16)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_survey_and_brush_never_read_outside_the_project_grid() {
        let rules = TerrainRules {
            base: |[x, z]| {
                assert!((-1..=1).contains(&x) && (-1..=1).contains(&z));
                f32::from(x + z)
            },
            editable: |_| true,
            max_cm: 100,
            capacity: 9,
        };
        let grid = Grid {
            world: "edges".into(),
            base: 1,
            origin: [-2, -2],
            region_m: 4,
            step_m: 2,
            dimensions: [1, 1],
        };
        let surface = Surface::new(&grid, rules, &Layers::default()).unwrap();
        for at in [[-2., -2.], [2., 2.], [2., 0.5]] {
            let m = surface.measure(at).unwrap();
            assert_eq!(m.y, (at[0] + at[1]) * 0.5);
            assert!((m.slope_deg - 0.5_f32.sqrt().atan().to_degrees()).abs() < 0.001);
        }
        for at in [[0., f32::INFINITY], [f32::NAN, 0.], [1., 8.]] {
            assert!(surface.measure(at).is_err());
        }
        use crate::space::sculpt::{Brush, Stroke};
        let smooth = Stroke {
            center: [2., 2.],
            radius: 1.,
            strength: 1.,
            brush: Brush::Smooth,
        };
        let mut points = Vec::new();
        rules.brush(&grid, &mut points, smooth).unwrap();
        assert_eq!(points, [([1, 1], -50)]);
        let outside = Stroke {
            center: [2.1, 2.],
            ..smooth
        };
        assert!(rules.brush(&grid, &mut points, outside).is_err());
        assert_eq!(points, [([1, 1], -50)]);
    }
}
