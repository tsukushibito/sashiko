use super::*;
pub(super) enum Regions {
    Uniform(usize),
    Cut(Plane, Box<[Regions; 2]>),
}

impl Regions {
    pub(super) fn plan(samples: &mut [&Site], lo: Vec3, hi: Vec3, min_size: f32) -> Self {
        let highest = samples.iter().map(|s| s.tier).max().unwrap_or(2);
        let span = hi - lo;
        let axis = (0..3).max_by(|&a, &b| span[a].total_cmp(&span[b])).unwrap();
        let edge = f32::midpoint(lo[axis], hi[axis]);
        if samples.iter().all(|s| s.tier == highest)
            || span[axis] <= min_size
            || edge <= lo[axis]
            || edge >= hi[axis]
        {
            return Self::Uniform(highest);
        }
        samples.sort_unstable_by(|a, b| a.local()[axis].total_cmp(&b.local()[axis]));
        let at = samples.partition_point(|s| s.local()[axis] <= edge);
        if at == 0 || at == samples.len() {
            return Self::Uniform(highest);
        }
        let (left, right) = samples.split_at_mut(at);
        if !left.iter().any(|s| s.detailed && s.local()[axis] < edge)
            || !right.iter().any(|s| s.detailed && s.local()[axis] > edge)
        {
            return Self::Uniform(highest);
        }
        let mut upper = hi;
        upper[axis] = edge;
        let mut lower = lo;
        lower[axis] = edge;
        let pair = [
            Self::plan(left, lo, upper, min_size),
            Self::plan(right, lower, hi, min_size),
        ];
        match pair {
            [Self::Uniform(a), Self::Uniform(b)] if a == b => Self::Uniform(a),
            _ => Self::Cut(Plane { axis, edge }, Box::new(pair)),
        }
    }
}

// The draw mesh is shared by every disconnected region of one density in
// this placement. Exact attribute welding preserves UV and normal discontinuities.
#[derive(Default)]
pub(super) struct GroupMesh {
    vertices: Vec<sashiko_asset::MeshVertex>,
    pub(super) indices: Vec<u32>,
    remap: HashMap<[u32; 12], u32>,
}

impl GroupMesh {
    pub(super) fn extend(&mut self, mesh: &MeshBlob) -> Result<(), Error> {
        for &i in &mesh.indices {
            self.push(mesh.vertices[i as usize])?;
        }
        Ok(())
    }

    pub(super) fn push(&mut self, v: sashiko_asset::MeshVertex) -> Result<(), Error> {
        let index = match self.remap.entry(split::vertex_key(v)) {
            std::collections::hash_map::Entry::Occupied(e) => *e.get(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let j = u32::try_from(self.vertices.len())?;
                self.vertices.push(v);
                *e.insert(j)
            }
        };
        self.indices.push(index);
        Ok(())
    }
    pub(super) fn finish(self) -> MeshBlob {
        MeshBlob {
            vertices: self.vertices,
            indices: self.indices,
        }
    }
}

#[derive(Default)]
pub(super) struct Group {
    pub(super) high: GroupMesh,
    pub(super) low: GroupMesh,
    pub(super) shadows: Vec<BlobRef>,
}

// A disconnected surface on the other side of a wall can have entirely
// different transport at the same spatial scale. Keep the signal on its face.
pub(super) fn group_face(
    polygon: &[sashiko_asset::MeshVertex],
    region: Regions,
    groups: &mut [Group; 3],
    planes: &mut HashSet<(usize, u32)>,
) -> Result<(), Error> {
    match region {
        Regions::Uniform(tier) => {
            for i in 2..polygon.len() {
                let tri = [polygon[0], polygon[i - 1], polygon[i]];
                let [a, b, c] = tri.map(|v| Vec3::from(v.position).as_dvec3());
                if (b - a).cross(c - a) == glam::DVec3::ZERO {
                    continue;
                }
                for v in tri {
                    groups[tier].high.push(v)?;
                }
            }
        }
        Regions::Cut(plane, children) => {
            planes.insert((
                plane.axis,
                if plane.edge == 0. {
                    0
                } else {
                    plane.edge.to_bits()
                },
            ));
            for (side, region) in children.into_iter().enumerate() {
                let clipped = tiles::clip(polygon, plane.axis, plane.edge, side == 1);
                group_face(&clipped, region, groups, planes)?;
            }
        }
    }
    Ok(())
}
