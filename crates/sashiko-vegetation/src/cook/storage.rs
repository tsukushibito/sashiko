//! Standalone little-endian .tree files and .canopy sidecars for existing
//! material libraries. Counts are checked against the remaining file before
//! allocating. Legacy/corrupt files are never interpreted as current assets.
use super::{Canopy, CookedTree, Part, Surface, validate};
use crate::{Error, Mesh, Vec3, Vertex};
use std::sync::Arc;

const INVALID: Error = Error::Invalid("cooked tree (re-cook the source)");
const CANOPY: &[u8; 4] = b"SCN2";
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
        let mut out = TREE.to_vec();
        out.extend((self.parts.len() as u32).to_le_bytes());
        for part in &self.parts {
            let s = &part.surface;
            for n in s.extent {
                out.extend(n.to_le_bytes());
            }
            for f in s.factor.into_iter().chain([s.cutoff.unwrap_or(-1.)]) {
                out.extend(f.to_le_bytes());
            }
            out.extend(&*s.rgba);
            for mesh in &part.levels {
                write_mesh(&mut out, mesh);
            }
        }
        out.extend(self.canopy.encode());
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut input = Read(bytes.strip_prefix(TREE).ok_or(INVALID)?);
        let count = input.word()?;
        if !(1..=256).contains(&count) {
            return Err(INVALID);
        }
        let mut parts = Vec::with_capacity(count as usize);
        for _ in 0..count {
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
            let levels = [input.mesh()?, input.mesh()?, input.mesh()?].map(Arc::new);
            parts.push(Part { surface, levels });
        }
        Ok(Self {
            parts,
            canopy: Canopy::decode(input.0)?,
        })
    }
}
