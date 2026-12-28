//! Standalone little-endian .tree files and .canopy sidecars for existing
//! material libraries. Counts are checked against the remaining file before
//! allocating. Legacy/corrupt files are never interpreted as current assets.
use super::{Canopy, CookedTree, Part, Surface, validate};
use crate::cooked::woodland::branch::{
    Branch, LIMIT, Library, MAX_PLACEMENTS, Placement,
    needles::{MAX_LEAVES, MAX_SPURS, Needle, Spur},
};
use crate::{Error, Mesh, Vec3, Vertex};
use std::sync::Arc;

const INVALID: Error = Error::Invalid("cooked tree (re-cook the source)");
const CANOPY: &[u8; 4] = b"SCN2";
// STW2 requires the shoot ordering and terminal atlas of the six-level renderer.
const WOODLAND: &[u8; 4] = b"STW2";
const TREE: &[u8; 4] = b"STR1";
const VERTEX_BYTES: usize = 14 * 4;

fn write_mesh(out: &mut Vec<u8>, mesh: &Mesh) {
    out.extend((mesh.vertices.len() as u32).to_le_bytes());
    out.extend((mesh.indices.len() as u32).to_le_bytes());
    for v in &mesh.vertices {
        for n in v
            .position
            .to_array()
            .into_iter()
            .chain(v.normal.to_array())
            .chain(v.uv)
            .chain(v.tangent)
            .chain(v.wind)
        {
            out.extend(n.to_le_bytes());
        }
    }
    for i in &mesh.indices {
        out.extend(i.to_le_bytes());
    }
}

fn write_branchlets(out: &mut Vec<u8>, library: &Library) {
    out.extend(library.height.to_le_bytes());
    out.extend(library.scale_y.to_le_bytes());
    out.extend((library.branches.len() as u32).to_le_bytes());
    for branch in &library.branches {
        for mesh in &branch.levels {
            write_mesh(out, mesh);
        }
        out.extend((branch.needles.len() as u32).to_le_bytes());
        for spur in &branch.needles {
            for x in spur.base.to_array().into_iter().chain(spur.tip.to_array()) {
                out.extend(x.to_le_bytes());
            }
            out.extend((spur.leaves.len() as u32).to_le_bytes());
            for b in &spur.leaves {
                for x in b
                    .base
                    .to_array()
                    .into_iter()
                    .chain(b.span.to_array())
                    .chain(b.right.to_array())
                    .chain([b.roll, b.arch])
                {
                    out.extend(x.to_le_bytes());
                }
                out.extend((b.cell as u32).to_le_bytes());
            }
        }
        out.extend((branch.placements.len() as u32).to_le_bytes());
        for frame in &branch.placements {
            for v in frame.axes.into_iter().chain([frame.base]) {
                for f in v.to_array() {
                    out.extend(f.to_le_bytes());
                }
            }
        }
    }
}

struct Read<'a>(&'a [u8]);

impl<'a> Read<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let (data, tail) = self.0.split_at_checked(n).ok_or(INVALID)?;
        self.0 = tail;
        Ok(data)
    }

    fn word(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn floats<const N: usize>(&mut self) -> Result<[f32; N], Error> {
        let mut a = [0.; N];
        for x in &mut a {
            *x = f32::from_bits(self.word()?);
            if !x.is_finite() {
                return Err(INVALID);
            }
        }
        Ok(a)
    }

    fn spur(&mut self) -> Result<Spur, Error> {
        let base = self.floats::<3>()?.into();
        let tip = self.floats::<3>()?.into();
        let count = self.word()? as usize;
        if !(1..=MAX_LEAVES).contains(&count) || count > self.0.len() / 48 {
            return Err(INVALID);
        }
        let mut leaves = Vec::with_capacity(count);
        for _ in 0..count {
            let base = self.floats::<3>()?.into();
            let span = self.floats::<3>()?.into();
            let right = self.floats::<3>()?.into();
            let [roll, arch] = self.floats()?;
            leaves.push(Needle {
                base,
                span,
                right,
                roll,
                arch,
                cell: self.word()? as usize,
            });
        }
        let spur = Spur { base, tip, leaves };
        spur.validate()?;
        Ok(spur)
    }
    fn branchlets(&mut self) -> Result<Library, Error> {
        let [height, scale_y] = self.floats()?;
        let n = self.word()? as usize;
        if !(1..=LIMIT).contains(&n) {
            return Err(INVALID);
        }
        let mut branches = Vec::with_capacity(n);
        for _ in 0..n {
            let levels = [self.mesh()?, self.mesh()?];
            let spurs = self.word()? as usize;
            if spurs > MAX_SPURS {
                return Err(INVALID);
            }
            let mut needles = Vec::with_capacity(spurs);
            for _ in 0..spurs {
                needles.push(self.spur()?);
            }
            let count = self.word()? as usize;
            if !(1..=MAX_PLACEMENTS).contains(&count) || count > self.0.len() / 48 {
                return Err(INVALID);
            }
            let mut placements = Vec::with_capacity(count);
            for _ in 0..count {
                let axes = [
                    self.floats::<3>()?,
                    self.floats::<3>()?,
                    self.floats::<3>()?,
                ]
                .map(Vec3::from);
                let base = Vec3::from(self.floats::<3>()?);
                placements.push(Placement { axes, base });
            }
            branches.push(Branch {
                levels,
                placements,
                needles,
            });
        }
        Ok(Library {
            height,
            scale_y,
            branches,
        })
    }

    fn mesh(&mut self) -> Result<Mesh, Error> {
        let count = self.word()? as usize;
        let n = self.word()? as usize;
        if count > self.0.len() / VERTEX_BYTES || n > (self.0.len() - count * VERTEX_BYTES) / 4 {
            return Err(INVALID);
        }
        let mut vertices = Vec::with_capacity(count);
        for _ in 0..count {
            vertices.push(Vertex {
                position: self.floats::<3>()?.into(),
                normal: self.floats::<3>()?.into(),
                uv: self.floats()?,
                tangent: self.floats()?,
                wind: self.floats()?,
            });
        }
        let indices = self
            .take(n * 4)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| u32::from_le_bytes(*bytes))
            .collect();
        let result = Mesh { vertices, indices };
        validate(&result)?;
        Ok(result)
    }
}

impl Canopy {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(2 * Self::map_bytes() + 16384);
        out.extend(CANOPY);
        for value in self.center.to_array().into_iter().chain(self.size) {
            out.extend(value.to_le_bytes());
        }
        out.extend(&self.color);
        out.extend(&self.normal_depth);
        write_mesh(&mut out, &self.relief);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut input = Read(bytes.strip_prefix(CANOPY).ok_or(INVALID)?);
        let center = Vec3::from(input.floats::<3>()?);
        let size = input.floats::<2>()?;
        if size.iter().any(|x| !(1e-6..=1e6).contains(x)) || center.length() > 1e6 {
            return Err(INVALID);
        }
        let color = input.take(Self::map_bytes())?.to_vec();
        let normal_depth = input.take(Self::map_bytes())?.to_vec();
        let relief = input.mesh()?;
        if !input.0.is_empty() || relief.indices.len() != 256 * 3 || relief.vertices.len() != 171 {
            return Err(INVALID);
        }
        Ok(Self {
            center,
            size,
            color,
            normal_depth,
            relief,
        })
    }
}

impl CookedTree {
    pub fn encode(&self) -> Vec<u8> {
        self.archive(None)
    }
    /// Store the stems and compound shoots verbatim. Keep one copy of
    /// each individual-leaf cluster, irrespective of the stand density.
    pub fn encode_woodland(&self, library: &Library) -> Result<Vec<u8>, Error> {
        if self.parts.len() != 2 {
            return Err(INVALID);
        }
        for (lod, level) in self.parts[1].levels[..2].iter().enumerate() {
            library.check_source(lod, level)?;
        }
        Ok(self.archive(Some(library)))
    }
    fn archive(&self, library: Option<&Library>) -> Vec<u8> {
        let mut out = if library.is_some() { WOODLAND } else { TREE }.to_vec();
        out.extend((self.parts.len() as u32).to_le_bytes());
        for (index, part) in self.parts.iter().enumerate() {
            let s = &part.surface;
            for n in s.extent {
                out.extend(n.to_le_bytes());
            }
            for f in s.factor.into_iter().chain([s.cutoff.unwrap_or(-1.)]) {
                out.extend(f.to_le_bytes());
            }
            out.extend(&*s.rgba);
            if index == 1
                && let Some(groups) = library
            {
                write_branchlets(&mut out, groups);
                write_mesh(&mut out, &part.levels[2]);
            } else {
                for mesh in &part.levels {
                    write_mesh(&mut out, mesh);
                }
            }
        }
        out.extend(self.canopy.encode());
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        Ok(Self::decode_with_library(bytes)?.0)
    }
    /// Woodland models return their shoot library. This also identifies
    /// the six-level tree format when it has no extra close-up needles.
    /// Placement ranges correspond exactly to the decoded level zero order.
    pub fn decode_with_library(bytes: &[u8]) -> Result<(Self, Option<Library>), Error> {
        let mut shoots = None;
        let woodland = bytes.starts_with(WOODLAND);
        let mut input = Read(
            bytes
                .strip_prefix(if woodland { WOODLAND } else { TREE })
                .ok_or(INVALID)?,
        );
        let count = input.word()?;
        if !(1..=256).contains(&count) || (woodland && count != 2) {
            return Err(INVALID);
        }
        let mut parts = Vec::with_capacity(count as usize);
        for index in 0..count {
            let extent = [input.word()?, input.word()?];
            if extent.iter().any(|w| !(1..=8192).contains(w)) {
                return Err(INVALID);
            }
            let factor = input.floats()?;
            let [c] = input.floats::<1>()?;
            let rgba = input.take((extent[0] * extent[1] * 4) as usize)?.into();
            let surface = Surface {
                extent,
                factor,
                rgba,
                cutoff: (c != -1.).then_some(c),
            };
            surface.validate()?;
            let levels = if woodland && index == 1 {
                let branchlets = input.branchlets()?;
                let sprays = input.mesh()?;
                let levels = [branchlets.expand(0)?, branchlets.expand(1)?, sprays];
                shoots = Some(branchlets);
                levels
            } else {
                [input.mesh()?, input.mesh()?, input.mesh()?]
            }
            .map(Arc::new);
            parts.push(Part { surface, levels });
        }
        Ok((
            Self {
                parts,
                canopy: Canopy::decode(input.0)?,
            },
            shoots,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn groups() -> Library {
        let mesh = Mesh {
            vertices: [Vec3::ZERO, Vec3::X, Vec3::Z]
                .map(|position| Vertex {
                    position,
                    normal: Vec3::Y,
                    tangent: [1., 0., 0., 1.],
                    uv: [0.25, 0.74],
                    wind: [0., 0.4],
                })
                .to_vec(),
            indices: vec![0, 1, 2],
        };
        Library {
            height: 8.,
            scale_y: 2.,
            branches: vec![Branch {
                needles: Vec::new(),
                levels: [mesh.clone(), mesh],
                placements: [1., 2.]
                    .map(|y| Placement {
                        base: Vec3::Y * y,
                        axes: [Vec3::X, Vec3::Y, Vec3::Z],
                    })
                    .to_vec(),
            }],
        }
    }

    #[test]
    fn shared_shoots_keep_frames_and_reject_truncation_before_expansion() {
        let mut bytes = Vec::new();
        write_branchlets(&mut bytes, &groups());
        for n in 0..bytes.len() {
            assert!(Read(&bytes[..n]).branchlets().is_err());
        }
        let mut r = Read(&bytes);
        let library = r.branchlets().unwrap();
        assert!(r.0.is_empty());
        for level in 0..2 {
            let mesh = library.expand(level).unwrap();
            assert_eq!(mesh.indices, [0, 1, 2, 3, 4, 5]);
            assert_eq!(mesh.vertices[3].position, Vec3::Y * 4.);
            assert_eq!(mesh.vertices[4].wind, [0.25, 0.4]);
        }
        let count = bytes.len() - 2 * 48 - 4;
        for (at, value) in [
            (8, LIMIT as u32 + 1),
            (count, 0),
            (count, 65_537),
            (count + 4, u32::MAX),
        ] {
            let mut bad = bytes.clone();
            bad[at..at + 4].copy_from_slice(&value.to_le_bytes());
            assert!(Read(&bad).branchlets().is_err());
        }
    }

    #[test]
    fn full_needles_use_one_frame_and_reject_invalid_buds() {
        let mut original = groups();
        original.branches[0].needles = vec![Spur {
            base: Vec3::ZERO,
            tip: Vec3::Y,
            leaves: vec![Needle {
                base: Vec3::Y,
                span: Vec3::Y * 0.026,
                right: Vec3::X * 0.003,
                roll: 0.17,
                arch: -0.06,
                cell: 5,
            }],
        }];
        let mut bytes = Vec::new();
        write_branchlets(&mut bytes, &original);
        let saved = Read(&bytes).branchlets().unwrap();
        let twig = &saved.branches[0].needles;
        assert_eq!(twig.len(), 1);
        let mesh = crate::cooked::woodland::branch::needles::model(twig).unwrap();
        assert_eq!(mesh.indices.len(), (8 + 5) * 3);
        let offset = bytes.len() - 2 * 48 - 4 - 48 - 28 - 4;
        for (k, v) in [(0, 17u32), (28, 161), (32, 0x7fc0_0000), (76, 3)] {
            let mut bad = bytes.clone();
            bad[offset + k..offset + k + 4].copy_from_slice(&v.to_le_bytes());
            assert!(Read(&bad).branchlets().is_err());
        }
        for n in offset..offset + 80 {
            assert!(Read(&bytes[..n]).branchlets().is_err());
        }
    }

    #[test]
    fn a_cook_cannot_substitute_a_different_set_of_buds() {
        let mut library = groups();
        let mut mesh = library.expand(1).unwrap();
        library.check_source(1, &mesh).unwrap();
        mesh.indices.swap(0, 1);
        assert!(library.check_source(1, &mesh).is_err());
        mesh.indices.swap(0, 1);
        library.branches[0].placements[1].base += Vec3::X;
        assert!(library.check_source(1, &mesh).is_err());
        library.branches[0].placements.pop();
        assert!(library.check_source(1, &mesh).is_err());
    }

    #[test]
    fn reject_collapsed_frame_and_bounded_file_with_excessive_expansion() {
        let mut library = groups();
        assert!(library.expand(2).is_err());
        let p = library.branches[0].placements[0];
        library.branches[0].placements[0].axes[1] = Vec3::X;
        assert!(library.expand(0).is_err());
        let b = &mut library.branches[0];
        b.placements = vec![p; 65536];
        let v = b.levels[0].vertices[0];
        b.levels[0].vertices.resize(123, v);
        assert!(matches!(library.expand(0), Err(Error::Capacity(_))));
    }
}
