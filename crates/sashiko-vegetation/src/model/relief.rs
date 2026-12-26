//! Optional detail companion for a four-part, root-relative tree. The plain
//! .tree remains usable with the standard forest. The companion adds tangent
//! maps, a coverage-preserving spray atlas and spatial groups of lifted bark.
use crate::{Error, Mesh, Vec3, Vertex, grass::blade::tangent_frame};
use std::ops::Range;

const INVALID: Error = Error::Invalid("tree detail (re-cook the source)");
const MAGIC: &[u8; 4] = b"SBD5";
const VERTEX_BYTES: usize = 20;
const MAX_CORNERS: usize = 4_000_000;

pub struct Skin {
    pub extent: [u32; 2],
    /// BC3 mip chains, sRGB base + alpha, tangent XY + AO + transmission
    /// (local opening on baked roots and trunk),
    /// and occlusion + roughness + rain response. On needle cards
    /// the third map stores direction RGB and needle fraction A.
    pub channels: [Vec<u8>; 3],
}

impl Skin {
    pub fn mips([w, h]: [u32; 2]) -> Result<u32, Error> {
        if [w, h]
            .iter()
            .any(|&n| !n.is_power_of_two() || !(16..=4096).contains(&n))
        {
            return Err(INVALID);
        }
        Ok(w.min(h).ilog2() - 1)
    }

    fn size(extent: [u32; 2]) -> Result<usize, Error> {
        Ok((0..Self::mips(extent)?)
            .map(|n| ((extent[0] >> n) * (extent[1] >> n)) as usize)
            .sum())
    }
}

/// Meshlets are contiguous. A page owns complete flakes so a view never
/// detaches a curled tip from its underside during a coverage transition.
pub struct Page {
    pub center: Vec3,
    pub radius: f32,
    pub indices: Range<u32>,
    pub meshlets: Range<usize>,
}

#[derive(Default)]
pub struct Bark {
    pub mesh: Mesh,
    pub pages: Vec<Page>,
    sizes: Vec<[u8; 2]>,
}

/// Root-relative growth axis and measurements of the original triangular needles.
/// The four rows are uploaded unchanged to the vegetation atlas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shoot {
    /// xyz origin, mean needle arc length in metres
    pub base: [f32; 4],
    /// xyz displacement from base to bud, number of pairs
    pub bud: [f32; 4],
    /// xyz local up, total width × arc length before overlap (m²)
    pub up: [f32; 4],
    /// Old fraction, live pigment and relative minimum/maximum length.
    pub variation: [f32; 4],
}
impl Shoot {
    fn validate(self) -> Result<(), Error> {
        let axis = |p: [f32; 4]| Vec3::new(p[0], p[1], p[2]);
        if self
            .base
            .into_iter()
            .chain(self.bud)
            .chain(self.up)
            .chain(self.variation)
            .any(|x| !x.is_finite() || x.abs() > 4096.)
            || !(0.001..=1.).contains(&self.base[3])
            || !(0.001..=1.).contains(&axis(self.bud).length())
            || !(1.0..=512.).contains(&self.bud[3])
            || self.bud[3].fract() != 0.
            || !(0.99..=1.01).contains(&axis(self.up).length())
            || !(0.000001..=1.).contains(&self.up[3])
            || !self.variation[..2].iter().all(|v| (0.0..=1.).contains(v))
            || !(0.05..=1.01).contains(&self.variation[2])
            || !(0.99..=4.).contains(&self.variation[3])
            || axis(self.up).cross(axis(self.bud)).length() < 0.0001
        {
            return Err(INVALID);
        }
        Ok(())
    }
}
pub struct TreeDetail {
    pub shoots: Vec<Shoot>,
    pub bark: Bark,
    /// One ambient visibility byte per vertex, including separate undersides.
    pub plate_visibility: Vec<u8>,
    /// BC3 RG stores the opening axis and A stores accessibility on the stem chart.
    /// Shares the extent and mip layout of skins[1].
    pub stem_visibility: Vec<u8>,
    /// The sun and probe rays share the woody axes and shoot clusters.
    /// Sunlight also resolves the cutouts in each cluster.
    pub shadow: Shadow,
    /// Roots, baked trunk, branches, sprays, outer bark, exposed wood.
    pub skins: [Skin; 6],
    /// The original fine-grain chart, in the order of the LOD0 stem.
    pub wood_uv: Vec<[f32; 2]>,
}

pub struct Shadow {
    pub faces: Vec<[Vec3; 3]>,
    pub wood: usize,
    /// One triplet per face after the opaque prefix. Atlas layout belongs
    /// to the author, including which part of the spray casts a shadow.
    pub crown_uv: Vec<[[f32; 2]; 3]>,
}

impl Shadow {
    fn validate(&self) -> Result<(), Error> {
        if self.wood == 0
            || self.wood >= self.faces.len()
            || self.faces.len() > 65_536
            || self.crown_uv.len() != self.faces.len() - self.wood
            || self
                .crown_uv
                .iter()
                .flatten()
                .flatten()
                .any(|v| !(0.0..=1.).contains(v))
            || self
                .faces
                .iter()
                .flatten()
                .any(|v| v.to_array().iter().any(|p| !(-128.0..128.0).contains(p)))
        {
            return Err(INVALID);
        }
        Ok(())
    }
}

impl Bark {
    pub const VERTICES: usize = 64;
    pub const TRIANGLES: usize = 124;

    pub fn push_page(&mut self, meshlets: &[Mesh]) -> Result<(), Error> {
        let start = self.begin_page();
        let (mut vertices, mut indices, _) = start;
        // Validate the entire batch before appending its first meshlet.
        // A failed page must leave no orphaned ranges in the next page.
        for m in meshlets {
            super::validate(m)?;
            let nv = m.vertices.len();
            let nt = m.indices.len() / 3;
            if !(3..=Self::VERTICES).contains(&nv) || nt > Self::TRIANGLES {
                return Err(INVALID);
            }
            vertices += nv;
            indices += nt * 3;
            if vertices > MAX_CORNERS || indices > MAX_CORNERS * 3 {
                return Err(INVALID);
            }
        }
        for m in meshlets {
            let base = self.mesh.vertices.len() as u32;
            self.mesh.vertices.extend_from_slice(&m.vertices);
            self.mesh.indices.extend(m.indices.iter().map(|v| v + base));
            self.sizes
                .push([m.vertices.len() as u8, (m.indices.len() / 3) as u8]);
        }
        self.end_page(start)
    }

    fn begin_page(&self) -> (usize, usize, usize) {
        (
            self.mesh.vertices.len(),
            self.mesh.indices.len(),
            self.sizes.len(),
        )
    }
    fn end_page(&mut self, (first, begin, start): (usize, usize, usize)) -> Result<(), Error> {
        if start == self.sizes.len() {
            return Err(INVALID);
        }
        let pts = &self.mesh.vertices[first..];
        let mut lo = pts[0].position;
        let mut hi = lo;
        for v in pts {
            for a in 0..3 {
                lo[a] = lo[a].min(v.position[a]);
                hi[a] = hi[a].max(v.position[a]);
            }
        }
        let center = (lo + hi) * 0.5;
        let radius = pts
            .iter()
            .map(|v| v.position.distance_squared(center))
            .fold(0., f32::max)
            .sqrt();
        self.pages.push(Page {
            center,
            radius,
            indices: begin as u32..self.mesh.indices.len() as u32,
            meshlets: start..self.sizes.len(),
        });
        Ok(())
    }

    pub fn meshlet_count(&self) -> usize {
        self.sizes.len()
    }
}

// Absolute fixed point keeps shared positions bit-identical even when a
// triangle crosses a meshlet boundary. Position error is below 0.014 mm.
fn pack_vertex(v: &Vertex, bytes: &mut Vec<u8>) -> Result<(), Error> {
    // The outer cork uses a right-handed frame. Wind is applied once to
    // the whole instance, never interpolated across a plate boundary.
    if v.tangent[3] != 1. {
        return Err(INVALID);
    }
    for x in v.position.to_array() {
        let value = (x * 65536.).round() as i32;
        if !(-8_388_608..8_388_608).contains(&value) {
            return Err(INVALID);
        }
        bytes.extend(&value.to_le_bytes()[..3]);
    }
    for x in v
        .normal
        .to_array()
        .into_iter()
        .chain(v.tangent[..3].iter().copied())
    {
        bytes.push((x * 127.).round() as i8 as u8);
    }
    for u in v.uv {
        let q = i16::try_from((u * 8192.).round() as i32).map_err(|_| INVALID)?;
        bytes.extend(q.to_le_bytes());
    }
    Ok(())
}
fn vertex(bytes: &[u8]) -> Result<Vertex, Error> {
    let position = Vec3::from(std::array::from_fn(|a| {
        let i = a * 3;
        (i32::from_le_bytes([0, bytes[i], bytes[i + 1], bytes[i + 2]]) >> 8) as f32 / 65536.
    }));
    let axis = |offset: usize| {
        Vec3::from(std::array::from_fn(|i| bytes[offset + i] as i8 as f32)).normalize_or_zero()
    };
    let normal = axis(9);
    if normal.dot(normal) < 0.99 {
        return Err(INVALID);
    }
    let tangent = tangent_frame(normal, axis(12), 1.);
    let uv = std::array::from_fn(|i| {
        i16::from_le_bytes([bytes[15 + 2 * i], bytes[16 + 2 * i]]) as f32 / 8192.
    });
    Ok(Vertex {
        position,
        normal,
        uv,
        tangent,
        wind: [0.; 2],
    })
}

fn take<'a>(bytes: &mut &'a [u8], n: usize) -> Result<&'a [u8], Error> {
    let (head, tail) = bytes.split_at_checked(n).ok_or(INVALID)?;
    *bytes = tail;
    Ok(head)
}
fn word(bytes: &mut &[u8]) -> Result<u32, Error> {
    Ok(u32::from_le_bytes(take(bytes, 4)?.try_into().unwrap()))
}

impl TreeDetail {
    /// Switch the nearest stem back to the wood under the individual
    /// sheets. In the portable asset all levels carry the baked surface.
    pub fn expose_wood(&self, stem: &mut Mesh) -> Result<(), Error> {
        if stem.vertices.len() != self.wood_uv.len() {
            return Err(INVALID);
        }
        for (v, &uv) in stem.vertices.iter_mut().zip(&self.wood_uv) {
            v.uv = uv;
        }
        Ok(())
    }

    pub fn encode(&self, tree_sha256: [u8; 32]) -> Result<Vec<u8>, Error> {
        let mut out = MAGIC.to_vec();
        out.extend(tree_sha256);
        self.shadow.validate()?;
        out.extend((self.shadow.wood as u32).to_le_bytes());
        out.extend((self.shadow.faces.len() as u32).to_le_bytes());
        for p in self.shadow.faces.iter().flatten() {
            for v in p.to_array() {
                out.extend(v.to_le_bytes());
            }
        }
        for uv in self.shadow.crown_uv.iter().flatten().flatten() {
            out.extend(uv.to_le_bytes());
        }
        if !(1..=MAX_CORNERS / 12).contains(&self.shoots.len()) {
            return Err(INVALID);
        }
        out.extend((self.shoots.len() as u32).to_le_bytes());
        for &shoot in &self.shoots {
            shoot.validate()?;
            for x in shoot
                .base
                .into_iter()
                .chain(shoot.bud)
                .chain(shoot.up)
                .chain(shoot.variation)
            {
                out.extend(x.to_le_bytes());
            }
        }
        for skin in &self.skins {
            let n = Skin::size(skin.extent)?;
            for side in skin.extent {
                out.extend(side.to_le_bytes());
            }
            for map in &skin.channels {
                if map.len() != n {
                    return Err(INVALID);
                }
                out.extend(map);
            }
        }
        if self.stem_visibility.len() != Skin::size(self.skins[1].extent)?
            || self.plate_visibility.len() != self.bark.mesh.vertices.len()
        {
            return Err(INVALID);
        }
        out.extend_from_slice(&self.stem_visibility);
        if !(3..=MAX_CORNERS).contains(&self.wood_uv.len()) {
            return Err(INVALID);
        }
        out.extend((self.wood_uv.len() as u32).to_le_bytes());
        for &u in self.wood_uv.iter().flatten() {
            if !u.is_finite() {
                return Err(INVALID);
            }
            out.extend(u.to_le_bytes());
        }
        let bark = &self.bark;
        if !bark.pages.is_empty() {
            super::validate(&bark.mesh)?;
        }
        out.extend(
            u32::try_from(bark.pages.len())
                .map_err(|_| INVALID)?
                .to_le_bytes(),
        );
        let mut vi = 0;
        let mut ii = 0;
        let mut next_group = 0;
        for page in &bark.pages {
            let groups = bark.sizes.get(page.meshlets.clone()).ok_or(INVALID)?;
            if page.meshlets.start != next_group
                || groups.is_empty()
                || page.indices.start as usize != ii
            {
                return Err(INVALID);
            }
            next_group = page.meshlets.end;
            out.extend((groups.len() as u32).to_le_bytes());
            for &[nv, nt] in groups {
                out.extend([nv, nt]);
                let end = vi + nv as usize;
                for (v, light) in bark
                    .mesh
                    .vertices
                    .get(vi..end)
                    .ok_or(INVALID)?
                    .iter()
                    .zip(&self.plate_visibility[vi..end])
                {
                    pack_vertex(v, &mut out)?;
                    out.push(*light);
                }
                let next = ii + 3 * nt as usize;
                for &index in bark.mesh.indices.get(ii..next).ok_or(INVALID)? {
                    if !(vi..end).contains(&(index as usize)) {
                        return Err(INVALID);
                    }
                    out.push((index as usize - vi) as u8);
                }
                vi = end;
                ii = next;
            }
            if page.indices.end as usize != ii {
                return Err(INVALID);
            }
        }
        if next_group != bark.sizes.len()
            || vi != bark.mesh.vertices.len()
            || ii != bark.mesh.indices.len()
        {
            return Err(INVALID);
        }
        Ok(out)
    }
    pub fn decode(mut bytes: &[u8], tree_sha256: [u8; 32]) -> Result<Self, Error> {
        if take(&mut bytes, 4)? != MAGIC || take(&mut bytes, 32)? != tree_sha256 {
            return Err(INVALID);
        }
        let wood = word(&mut bytes)? as usize;
        let count = word(&mut bytes)? as usize;
        if wood == 0 || wood >= count || count > 65_536 {
            return Err(INVALID);
        }
        let mut chunk = take(&mut bytes, count * 36)?;
        let mut faces = Vec::with_capacity(count);
        for _ in 0..count {
            let mut face = [Vec3::ZERO; 3];
            for point in &mut face {
                for i in 0..3 {
                    point[i] = f32::from_bits(word(&mut chunk)?);
                }
            }
            faces.push(face);
        }
        let mut chunk = take(&mut bytes, (count - wood) * 24)?;
        let mut crown_uv = vec![[[0.; 2]; 3]; count - wood];
        for uv in crown_uv.iter_mut().flatten().flatten() {
            *uv = f32::from_bits(word(&mut chunk)?);
        }
        let shadow = Shadow {
            faces,
            wood,
            crown_uv,
        };
        shadow.validate()?;
        let n = word(&mut bytes)? as usize;
        if !(1..=MAX_CORNERS / 12).contains(&n) {
            return Err(INVALID);
        }
        let mut data = take(&mut bytes, 64 * n)?;
        let mut shoots = Vec::with_capacity(n);
        for _ in 0..n {
            let mut row = || -> Result<[f32; 4], Error> {
                let mut v = [0.; 4];
                for f in &mut v {
                    *f = f32::from_bits(word(&mut data)?);
                }
                Ok(v)
            };
            let shoot = Shoot {
                base: row()?,
                bud: row()?,
                up: row()?,
                variation: row()?,
            };
            shoot.validate()?;
            shoots.push(shoot);
        }
        let mut read_skin = || -> Result<Skin, Error> {
            let extent = [word(&mut bytes)?, word(&mut bytes)?];
            let size = Skin::size(extent)?;
            let mut channel = || take(&mut bytes, size).map(<[u8]>::to_vec);
            Ok(Skin {
                extent,
                channels: [channel()?, channel()?, channel()?],
            })
        };
        let skins = [
            read_skin()?,
            read_skin()?,
            read_skin()?,
            read_skin()?,
            read_skin()?,
            read_skin()?,
        ];
        let stem_visibility = take(&mut bytes, Skin::size(skins[1].extent)?)?.to_vec();
        let n = word(&mut bytes)? as usize;
        if !(3..=MAX_CORNERS).contains(&n) {
            return Err(INVALID);
        }
        let mut raw = take(&mut bytes, n * 8)?;
        let mut wood_uv = Vec::with_capacity(n);
        for _ in 0..n {
            let uv = [
                f32::from_bits(word(&mut raw)?),
                f32::from_bits(word(&mut raw)?),
            ];
            if uv.iter().any(|v| !v.is_finite()) {
                return Err(INVALID);
            }
            wood_uv.push(uv);
        }
        let mut bark = Bark::default();
        let mut plate_visibility = Vec::new();
        let pages = word(&mut bytes)?;
        for _ in 0..pages {
            let start = bark.begin_page();
            let groups = word(&mut bytes)?;
            for _ in 0..groups {
                let [nv, nt] = take(&mut bytes, 2)? else {
                    unreachable!()
                };
                let (n, t) = (*nv as usize, *nt as usize);
                let base = bark.mesh.vertices.len();
                if !(3..=Bark::VERTICES).contains(&n)
                    || !(1..=Bark::TRIANGLES).contains(&t)
                    || base + n > MAX_CORNERS
                    || bark.mesh.indices.len() + t * 3 > MAX_CORNERS * 3
                {
                    return Err(INVALID);
                }
                let raw = take(&mut bytes, n * VERTEX_BYTES)?;
                for v in raw.as_chunks::<VERTEX_BYTES>().0 {
                    bark.mesh.vertices.push(vertex(v)?);
                    plate_visibility.push(v[19]);
                }
                for &index in take(&mut bytes, 3 * t)? {
                    if index >= *nv {
                        return Err(INVALID);
                    }
                    bark.mesh.indices.push(base as u32 + index as u32);
                }
                bark.sizes.push([*nv, *nt]);
            }
            bark.end_page(start)?;
        }
        if !bytes.is_empty() {
            return Err(INVALID);
        }
        Ok(Self {
            shoots,
            skins,
            bark,
            plate_visibility,
            stem_visibility,
            shadow,
            wood_uv,
        })
    }
}

#[cfg(test)]
mod tests;
