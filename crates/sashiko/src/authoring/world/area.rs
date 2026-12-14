//! Convert both hand-painted selections and world-space circles to the
//! shared terrain lattice. Dependency checks and edits use the same raster.
use crate::asset::world::Grid;
use serde::{Deserialize, Serialize};

const POINT_BUDGET: usize = 1 << 20;
pub(super) type Point = [i16; 2];

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "shape", rename_all = "snake_case", deny_unknown_fields)]
pub enum Area {
    Circle {
        center: [f32; 2],
        radius: f32,
    },
    /// Inclusive [z, first x, last x] runs from a saved terrain target.
    Samples {
        grid_spans: Vec<[i16; 3]>,
    },
}

impl Area {
    pub(super) fn points(&self, grid: &Grid) -> Result<Vec<Point>, String> {
        let mut points = Vec::new();
        let mut span = |z: i16, from: i16, to: i16| -> Result<(), String> {
            if from > to
                || points.len() + (i32::from(to) - i32::from(from) + 1) as usize > POINT_BUDGET
            {
                return Err("invalid or oversized world brush".into());
            }
            for x in [from, to] {
                grid.owner([x, z], true).map_err(|e| e.to_string())?;
            }
            points.extend((from..=to).map(|x| [x, z]));
            Ok(())
        };
        match self {
            Self::Samples { grid_spans } => {
                let mut last = None;
                for &[z, from, to] in grid_spans {
                    if last.is_some_and(|prev| [z, from] <= prev) {
                        return Err("expected ordered, disjoint grid spans".into());
                    }
                    span(z, from, to)?;
                    last = Some([z, to]);
                }
            }
            Self::Circle { center, radius } => {
                let step = f64::from(grid.step_m);
                if step == 0.
                    || !radius.is_finite()
                    || *radius <= 0.
                    || !center.iter().all(|v| v.is_finite())
                {
                    return Err("invalid brush circle".into());
                }
                let [x, z] = center.map(f64::from);
                let r = f64::from(*radius);
                let bounds = |i: usize, c: f64, half: f64| -> Result<(i16, i16), String> {
                    let lo = f64::from(grid.origin[i]);
                    let hi = lo + f64::from(grid.dimensions[i]) * f64::from(grid.region_m);
                    if !(lo..=hi).contains(&c)
                        || lo / step < f64::from(i16::MIN)
                        || hi / step > f64::from(i16::MAX)
                    {
                        return Err("brush center or grid outside lattice".into());
                    }
                    Ok((
                        ((c - half).max(lo) / step).ceil() as i16,
                        ((c + half).min(hi) / step).floor() as i16,
                    ))
                };
                let (top, bottom) = bounds(1, z, r)?;
                for row in top..=bottom {
                    let dz = f64::from(row) * step - z;
                    let half = (r * r - dz * dz).max(0.).sqrt();
                    let (from, to) = bounds(0, x, half)?;
                    if from <= to {
                        span(row, from, to)?;
                    }
                }
            }
        }
        if points.is_empty() {
            return Err("brush covers no terrain samples".into());
        }
        Ok(points)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> Grid {
        Grid {
            world: "sample".into(),
            base: 1,
            origin: [-4, -4],
            dimensions: [2, 2],
            region_m: 4,
            step_m: 2,
        }
    }

    #[test]
    fn seam_and_outer_edge_have_one_owner_for_either_input() {
        let points = Area::Circle {
            center: [0., 4.],
            radius: 2.,
        }
        .points(&grid())
        .unwrap();
        let runs = Area::Samples {
            grid_spans: vec![[1, 0, 0], [2, -1, 1]],
        };
        assert_eq!(points, runs.points(&grid()).unwrap());
        assert_eq!(points, [[0, 1], [-1, 2], [0, 2], [1, 2]]);
        for grid_spans in [
            vec![],
            vec![[0, 1, 0]],
            vec![[0, -1, 0], [0, 0, 2]],
            vec![[1, 0, 3]],
        ] {
            assert!(Area::Samples { grid_spans }.points(&grid()).is_err());
        }
    }
}
