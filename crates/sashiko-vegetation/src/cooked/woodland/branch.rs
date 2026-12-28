//! A branchlet and the frames on which it grows. Keep the same frames
//! across both near meshes and the botanical specimen. Expansion occurs
//! at asset load, never during steady-state visibility or rendering.
use crate::{Error, Mesh, Vec3, Vertex, grass::blade::tangent_frame};

pub mod needles;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub axes: [Vec3; 3],
    pub base: Vec3,
}
impl Placement {
    pub fn columns(self) -> [[f32; 4]; 4] {
        let [x, y, z] = self.axes.map(|v| [v.x(), v.y(), v.z(), 0.]);
        [x, y, z, [self.base.x(), self.base.y(), self.base.z(), 1.]]
    }
    pub fn point(self, v: Vec3) -> Vec3 {
        self.base + self.axes[0] * v.x() + self.axes[1] * v.y() + self.axes[2] * v.z()
    }
}

pub struct Branch {
    /// Full terminal axes for instanced close-ups. Empty on broadleaf trees.
    pub needles: Vec<needles::Spur>,
    pub levels: [Mesh; 2],
    pub placements: Vec<Placement>,
}

#[derive(Default)]
pub struct Library {
    pub branches: Vec<Branch>,
    pub scale_y: f32,
    pub height: f32,
}

const INVALID: Error = Error::Invalid("woodland shoot frame");
pub const LIMIT: usize = 96;
pub(crate) const MAX_PLACEMENTS: usize = 65_536;
impl Library {
    pub fn shoot_count(&self) -> usize {
        self.branches.iter().map(|b| b.placements.len()).sum()
    }
    fn capacity(&self, lod: usize) -> Result<(usize, usize), Error> {
        if lod > 1
            || self.branches.is_empty()
            || self.branches.len() > LIMIT
            || !(0.15..=90.).contains(&self.height)
            || !(0.25..=4.).contains(&self.scale_y)
        {
            return Err(INVALID);
        }
        let mut vertices = 0usize;
        let mut indices = 0usize;
        for group in &self.branches {
            let m = &group.levels[lod];
            let n = group.placements.len();
            if !(1..=MAX_PLACEMENTS).contains(&n)
                || self.branches[0].needles.is_empty() != group.needles.is_empty()
            {
                return Err(INVALID);
            }
            vertices = vertices.saturating_add(m.vertices.len().saturating_mul(n));
            indices = indices.saturating_add(m.indices.len().saturating_mul(n));
        }
        // Cap the decoded result independently of file size. A small upload
        // must not be able to request an unbounded Cartesian product.
        if vertices > 8_000_000 || indices > 18_000_000 {
            return Err(Error::Capacity("branch library"));
        }
        Ok((vertices, indices))
    }
    /// Fail a cook if a different tree's branch library would silently
    /// replace either of the two detailed leaf meshes. Compare in order
    /// without holding a second expanded copy.
    pub(crate) fn check_source(&self, lod: usize, source: &Mesh) -> Result<(), Error> {
        if self.capacity(lod)? != (source.vertices.len(), source.indices.len()) {
            return Err(INVALID);
        }
        for branch in &self.branches {
            crate::model::validate(&branch.levels[lod])?;
            if lod == 0 {
                if branch.needles.len() > needles::MAX_SPURS {
                    return Err(INVALID);
                }
                for spur in &branch.needles {
                    spur.validate()?;
                }
            }
        }
        let mut vertices = source.vertices.iter();
        let mut indices = source.indices.iter();
        self.visit(
            lod,
            |v| vertices.next() == Some(&v),
            |i| indices.next() == Some(&i),
        )
    }

    pub fn expand(&self, lod: usize) -> Result<Mesh, Error> {
        let (v, i) = self.capacity(lod)?;
        let mut mesh = Mesh {
            vertices: Vec::with_capacity(v),
            indices: Vec::with_capacity(i),
        };
        self.visit(
            lod,
            |v| {
                mesh.vertices.push(v);
                true
            },
            |index| {
                mesh.indices.push(index);
                true
            },
        )?;
        crate::model::validate(&mesh)?;
        Ok(mesh)
    }

    fn visit(
        &self,
        lod: usize,
        mut vertex: impl FnMut(Vertex) -> bool,
        mut index: impl FnMut(u32) -> bool,
    ) -> Result<(), Error> {
        let mut start = 0u32;
        let fit = |v: Vec3| Vec3::new(v.x(), v.y() * self.scale_y, v.z());
        for group in &self.branches {
            let m = &group.levels[lod];
            for pose in &group.placements {
                let [a, b, c] = pose.axes.map(fit);
                let [nx, ny, nz] = [b.cross(c), c.cross(a), a.cross(b)];
                let volume = nx.dot(a);
                if !(1e-6..=128.).contains(&volume) {
                    return Err(INVALID);
                }
                let origin = fit(pose.base);
                for src in &m.vertices {
                    let [x, y, z] = src.position.to_array();
                    let position = origin + a * x + b * y + c * z;
                    let [x, y, z] = src.normal.to_array();
                    let normal = (nx * x + ny * y + nz * z).normalize_or_zero();
                    let [x, y, z, w] = src.tangent;
                    let tangent = tangent_frame(normal, a * x + b * y + c * z, w);
                    let t = (position.y() / self.height).clamp(0., 1.);
                    if !vertex(Vertex {
                        position,
                        normal,
                        tangent,
                        wind: [t * t, src.wind[1]],
                        uv: src.uv,
                    }) {
                        return Err(INVALID);
                    }
                }
                for &i in &m.indices {
                    if i as usize >= m.vertices.len() || !index(start + i) {
                        return Err(INVALID);
                    }
                }
                start += m.vertices.len() as u32;
            }
        }
        Ok(())
    }
}
