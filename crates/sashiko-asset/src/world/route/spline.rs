use super::*;
use crate::world::Sample;

#[derive(Clone, Copy, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Curve {
    Linear,
    #[default]
    Smooth,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub id: String,
    pub section: Section,
    pub material: String,
    pub shoulder: f32,
    #[serde(default)]
    pub curve: Curve,
    pub points: Vec<Knot>,
}

fn unit(v: [f32; 2]) -> io::Result<[f32; 2]> {
    let d = length(v);
    if !d.is_finite() || d < 0.001 {
        return Err(invalid("overlapping route points or U-turn"));
    }
    Ok(v.map(|x| x / d))
}

fn direction(points: &[Knot], i: usize) -> io::Result<[f32; 2]> {
    let last = points.len() - 1;
    let segment = |j: usize| unit(difference(points[j + 1].xz, points[j].xz));
    if i == 0 {
        return segment(0);
    }
    if i == last {
        return segment(last - 1);
    }
    let (a, b) = (segment(i - 1)?, segment(i)?);
    unit([a[0] + b[0], a[1] + b[1]])
}

impl Route {
    fn bake(&self, grid: &Grid, budget: &mut usize) -> io::Result<Ribbon> {
        if self.points.len() < 2
            || self.points.len() > *budget
            || !self.shoulder.is_finite()
            || self.points.iter().any(|p| !p.check(grid, self.shoulder))
        {
            return Err(invalid(
                "route needs bounded control points within the grid",
            ));
        }
        // Horizontal Hermite interpolation. Width and elevation are monotone
        // between authored knots, including a perfectly level reach.
        let mut points = vec![self.points[0]];
        *budget -= 1;
        for (i, pair) in self.points.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            let d = length(difference(b.xz, a.xz));
            let (enter, leave) = (direction(&self.points, i)?, direction(&self.points, i + 1)?);
            let steps = (d * 2. / f32::from(grid.step_m)).ceil() as usize;
            *budget = budget
                .checked_sub(steps)
                .ok_or_else(|| invalid("route station capacity exceeded"))?;
            for j in 1..steps {
                let t = j as f32 / steps as f32;
                let mut p = a.lerp(b, t);
                if self.curve == Curve::Smooth {
                    p.xz = std::array::from_fn(|k| {
                        mix(a.xz[k], b.xz[k], t * t * (3. - 2. * t))
                            + d * t * (1. - t) * ((1. - t) * enter[k] - t * leave[k])
                    });
                }
                points.push(p);
            }
            points.push(b);
        }
        let mut stations = Vec::with_capacity(points.len());
        let mut distance = 0.;
        for (i, &point) in points.iter().enumerate() {
            if i > 0 {
                distance += length(difference(point.xz, points[i - 1].xz));
            }
            stations.push(Station {
                point,
                tangent: direction(&points, i)?,
                distance,
            });
        }
        let mut line = Ribbon {
            id: self.id.clone(),
            material: self.material.clone(),
            shoulder: self.shoulder,
            section: self.section,
            stations,
            bounds: [[0.; 2]; 2],
        };
        line.prepare(grid)?;
        Ok(line)
    }
}

fn crosses(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> bool {
    let splits = |p, q, x, y| {
        let [u, v] = difference(q, p);
        let side = |w| {
            let [i, j] = difference(w, p);
            u * j - v * i
        };
        side(x) * side(y) <= 0.
    };
    (0..2).all(|i| a[i].min(b[i]) <= c[i].max(d[i]) && c[i].min(d[i]) <= a[i].max(b[i]))
        && splits(a, b, c, d)
        && splits(c, d, a, b)
}

/// Sweep on the longest axis. Check non-neighbours only. A shared endpoint
/// within the same polyline is the expected join, not an intersection.
fn check_crossings(lines: &[Ribbon]) -> io::Result<()> {
    let mut spans = Vec::new();
    for line in lines {
        for (i, p) in line.stations.windows(2).enumerate() {
            spans.push((line.id.as_str(), i, p[0].point.xz, p[1].point.xz));
        }
    }
    let range = |k: usize| {
        let min = lines
            .iter()
            .map(|r| r.bounds[0][k])
            .fold(f32::INFINITY, f32::min);
        lines.iter().map(|r| r.bounds[1][k]).fold(min, f32::max) - min
    };
    let k = usize::from(range(1) > range(0));
    spans.sort_by(|a, b| a.2[k].min(a.3[k]).total_cmp(&b.2[k].min(b.3[k])));
    for (i, &(id, n, a, b)) in spans.iter().enumerate() {
        for &(other, m, c, d) in &spans[i + 1..] {
            if c[k].min(d[k]) > a[k].max(b[k]) {
                break;
            }
            if (id != other || n.abs_diff(m) > 1) && crosses(a, b, c, d) {
                return Err(invalid(format!(
                    "route crossing: {id} segment {n} and {other} segment {m}"
                )));
            }
        }
    }
    Ok(())
}

impl Routes {
    pub fn bake(routes: &[Route], terrain: &[Sample], grid: &Grid) -> io::Result<Option<Self>> {
        if routes.is_empty() {
            return Ok(None);
        }
        if grid.step_m == 0
            || routes.len() > MAX_ROUTES
            || routes.windows(2).any(|w| w[0].id >= w[1].id)
        {
            return Err(invalid(
                "expected unique routes sorted by ID, within capacity",
            ));
        }
        let mut budget = MAX_STATIONS;
        let lines = routes
            .iter()
            .map(|route| {
                route
                    .bake(grid, &mut budget)
                    .map_err(|e| invalid(format!("route {}: {e}", route.id)))
            })
            .collect::<io::Result<Vec<_>>>()?;
        check_crossings(&lines)?;
        Ok(Some(Self {
            source: Digest::of(&serde_json::to_vec(&(routes, terrain))?),
            lines,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{Layers, Limits, WorldSource};

    fn route() -> Route {
        Route {
            id: "east".into(),
            section: Section::River {
                depth: 1.5,
                speed: 0.75,
            },
            material: "gravel".into(),
            shoulder: 2.,
            curve: Curve::Smooth,
            points: vec![
                Knot {
                    xz: [-20., 0.],
                    width: 4.,
                    y: 1.5,
                },
                Knot {
                    xz: [0., 6.],
                    width: 6.,
                    y: 1.2,
                },
                Knot {
                    xz: [20., 0.],
                    width: 5.,
                    y: 0.8,
                },
            ],
        }
    }
    fn grid() -> Grid {
        Grid {
            world: "hills".into(),
            base: 1,
            origin: [-32, -32],
            dimensions: [2, 2],
            region_m: 32,
            step_m: 2,
        }
    }
    #[test]
    fn editable_controls_and_sampled_route_survive_separate_round_trips() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!(
            "sashiko-routes-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root)?;
        let grid = grid();
        let limits = Limits {
            samples: 64,
            placements: 2,
        };
        let doc = WorldSource {
            routes: vec![route()],
            ..Default::default()
        };
        doc.write(&root.join("source"), &grid, limits)?;
        assert_eq!(doc, WorldSource::read(&root.join("source"), &grid, limits)?);
        let routes = Routes::bake(&doc.routes, &[], &grid)?.unwrap();
        let line = &routes.lines()[0];
        assert!(
            line.stations()
                .windows(2)
                .all(|w| w[0].point.y >= w[1].point.y)
        );
        assert_eq!(
            line.project([0., 6.]).unwrap().station.point,
            doc.routes[0].points[1]
        );
        let fixture = Layers {
            routes: Some(routes.into()),
            ..Default::default()
        };
        let out = root.join("world");
        let hash = fixture.clone().cook(&grid, limits, &out)?;
        let loaded = Layers::open(&out, &grid, limits)?;
        assert_eq!(loaded.layers, fixture);
        std::fs::write(out.join(hash.to_string()).join("routes.json"), "{}")?;
        assert!(Layers::open(&out, &grid, limits).is_err());
        std::fs::remove_dir_all(root)
    }

    #[test]
    fn invalid_or_crossed_lines_fail_before_they_can_generate_geometry() {
        let g = grid();
        let mut r = route();
        r.points[1].width = 0.;
        assert!(Routes::bake(&[r], &[], &g).is_err());
        let mut r = route();
        r.points[1].xz = r.points[0].xz;
        assert!(Routes::bake(&[r], &[], &g).is_err());
        let mut r = route();
        r.points[1].y = 30.;
        r.section = Section::Road { max_grade: 0.1 };
        assert!(Routes::bake(&[r], &[], &g).is_err());
        let mut r = route();
        r.section = Section::Road { max_grade: 0.1 };
        r.points = [
            [-16., -9.],
            [16., 9.],
            [16., 17.],
            [-16., 17.],
            [-16., 9.],
            [16., -9.],
        ]
        .map(|xz| Knot {
            xz,
            y: 1.,
            width: 2.,
        })
        .to_vec();
        assert!(Routes::bake(&[r], &[], &g).is_err());
    }
}
