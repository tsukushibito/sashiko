use crate::{math::Vec3, streaming::RegionId};
use std::collections::{HashMap, hash_map::Entry};

/// Authored walkable surface, already inset for the agent's clearance.
/// Weld identical edge indices across regions, but not stacked floors.
#[derive(Clone, Copy, Debug)]
pub struct WalkTriangle {
    pub region: RegionId,
    pub vertices: [u32; 3],
}

struct Face {
    region: RegionId,
    points: [Vec3; 3],
    edges: [Option<usize>; 3],
}

impl Face {
    fn height(&self, p: Vec3) -> Option<f32> {
        let [a, b, c] = self.points;
        let (u, v, d) = (b - a, c - a, p - a);
        let det = u.cross(v).y();
        let x = d.cross(v).y() / det;
        let y = u.cross(d).y() / det;
        (x >= -1e-5 && y >= -1e-5 && x + y <= 1.00001).then(|| a.y() + u.y() * x + v.y() * y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteError {
    OffMesh,
    InactiveRegion,
    Disconnected,
}

/// Search crossing the fewest walkable faces. Allocates storage only at construction.
pub struct NavMesh {
    faces: Vec<Face>,
    previous: Vec<Option<(usize, Vec3)>>,
    queue: Vec<usize>,
    path: Vec<Vec3>,
}

impl NavMesh {
    pub fn new(vertices: &[Vec3], triangles: &[WalkTriangle]) -> Result<Self, &'static str> {
        let count = triangles.len();
        let mut faces: Vec<Face> = Vec::with_capacity(count);
        let mut edges = HashMap::<(u32, u32), (usize, usize)>::new();
        for &WalkTriangle {
            region,
            vertices: ids,
        } in triangles
        {
            if ids.iter().any(|&id| id as usize >= vertices.len()) {
                return Err("invalid walkable vertex index");
            }
            let points = ids.map(|id| vertices[id as usize]);
            let [a, b, c] = points;
            let normal = (b - a).cross(c - a);
            if !normal.y().is_finite()
                || normal.y().abs() < 1e-8
                || !points
                    .iter()
                    .all(|p| p.to_array().into_iter().all(f32::is_finite))
            {
                return Err("invalid or vertical walkable surface");
            }
            let mut neighbors = [None; 3];
            for i in 0..3 {
                let (u, v) = (ids[i], ids[(i + 1) % 3]);
                match edges.entry((u.min(v), u.max(v))) {
                    Entry::Vacant(e) => {
                        e.insert((faces.len(), i));
                    }
                    Entry::Occupied(e) => {
                        let &(other, edge) = e.get();
                        if faces[other].edges[edge].is_some() || neighbors.contains(&Some(other)) {
                            return Err("non-manifold or duplicate walkable surface");
                        }
                        faces[other].edges[edge] = Some(faces.len());
                        neighbors[i] = Some(other);
                    }
                }
            }
            faces.push(Face {
                region,
                points,
                edges: neighbors,
            });
        }
        Ok(Self {
            faces,
            previous: vec![None; count],
            queue: Vec::with_capacity(count),
            path: Vec::with_capacity(count),
        })
    }

    fn locate(
        &self,
        point: Vec3,
        tolerance: f32,
        active: &impl Fn(RegionId) -> bool,
    ) -> Result<(usize, Vec3), RouteError> {
        let (face, y, _, loaded) = self
            .faces
            .iter()
            .enumerate()
            .filter_map(|(i, f)| {
                let y = f.height(point)?;
                let error = (point.y() - y).abs();
                (error <= tolerance).then(|| (i, y, error, active(f.region)))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2).then(b.3.cmp(&a.3)))
            .ok_or(RouteError::OffMesh)?;
        if !loaded {
            return Err(RouteError::InactiveRegion);
        }
        Ok((face, Vec3::new(point.x(), y, point.z())))
    }

    /// Returns shared-edge midpoints followed by the projected destination.
    /// Re-query on a change of active regions. The predicate must be stable for this call.
    pub fn route(
        &mut self,
        from: Vec3,
        to: Vec3,
        height_tolerance: f32,
        active: impl Fn(RegionId) -> bool,
    ) -> Result<&[Vec3], RouteError> {
        let (start, _) = self.locate(from, height_tolerance, &active)?;
        let (goal, end) = self.locate(to, height_tolerance, &active)?;
        self.previous.fill(None);
        self.queue.clear();
        self.queue.push(start);
        self.previous[start] = Some((start, from));
        let mut cursor = 0;
        while let Some(&here) = self.queue.get(cursor) {
            if here == goal {
                break;
            }
            let face = &self.faces[here];
            for (i, next) in face.edges.iter().enumerate() {
                let Some(next) = *next else { continue };
                if self.previous[next].is_none() && active(self.faces[next].region) {
                    let midpoint = face.points[i] * 0.5 + face.points[(i + 1) % 3] * 0.5;
                    self.previous[next] = Some((here, midpoint));
                    self.queue.push(next);
                }
            }
            cursor += 1;
        }
        self.path.clear();
        self.path.push(end);
        let mut current = goal;
        while current != start {
            let (parent, via) = self.previous[current].ok_or(RouteError::Disconnected)?;
            self.path.push(via);
            current = parent;
        }
        self.path.reverse();
        Ok(&self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stacked_paths_are_separate_and_ramps_follow_region_availability() {
        let low = RegionId { x: 0, z: 0 };
        let ramp = RegionId { x: 1, z: 0 };
        let high = RegionId { x: 2, z: 0 };
        let mut points = Vec::new();
        for (x, y) in [(0., 0.), (2., 0.), (6., 1.), (6., 3.), (2., 3.), (0., 3.)] {
            points.extend([Vec3::new(x, y, 0.), Vec3::new(x, y, 1.)]);
        }
        // A switchback cannot use an edge shared only in XZ. First test two
        // overlapping decks with no authored connection.
        let quad = |region, n| {
            [
                WalkTriangle {
                    region,
                    vertices: [n, n + 1, n + 2],
                },
                WalkTriangle {
                    region,
                    vertices: [n + 1, n + 3, n + 2],
                },
            ]
        };
        let mut mesh = NavMesh::new(&points, &[quad(low, 0), quad(high, 8)].concat()).unwrap();
        let below = Vec3::new(0.4, 0.02, 0.2);
        let above = below + Vec3::Y * 3.;
        assert_eq!(
            mesh.route(below, above, 0.1, |_| true),
            Err(RouteError::Disconnected)
        );
        assert_eq!(
            mesh.route(above, above, 4., |id| id != high),
            Err(RouteError::InactiveRegion)
        );
        let mut mesh = NavMesh::new(&points, &[quad(low, 0), quad(ramp, 2)].concat()).unwrap();
        let goal = Vec3::new(5., 0.76, 0.3);
        let route = mesh.route(below, goal, 0.1, |_| true).unwrap();
        assert_eq!(route.last(), Some(&Vec3::new(5., 0.75, 0.3)));
        assert!(route.contains(&Vec3::new(2., 0., 0.5)));
        assert_eq!(
            mesh.route(below, goal, 0.1, |id| id != ramp),
            Err(RouteError::InactiveRegion)
        );
        assert_eq!(
            mesh.route(below, above, 0.1, |_| true),
            Err(RouteError::OffMesh)
        );
    }
}
