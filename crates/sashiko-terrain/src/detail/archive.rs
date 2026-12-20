//! Versioned by the asset index. Fixed-width little endian, no Rust layouts.
use super::*;
use std::io::{Error, ErrorKind, Result};
pub(super) fn require(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::InvalidData,
            "invalid terrain archive",
        ))
    }
}
pub(super) struct Reader<'a>(pub &'a [u8]);
impl Reader<'_> {
    pub fn bytes<const N: usize>(&mut self) -> Result<[u8; N]> {
        let Some((value, tail)) = self.0.split_first_chunk::<N>() else {
            return Err(ErrorKind::UnexpectedEof.into());
        };
        self.0 = tail;
        Ok(*value)
    }
    pub fn count(&mut self, stride: usize) -> Result<usize> {
        let n = self.u32()? as usize;
        require(n <= self.0.len() / stride)?;
        Ok(n)
    }
    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.bytes()?))
    }
    pub fn f32(&mut self) -> Result<f32> {
        let f = f32::from_le_bytes(self.bytes()?);
        require(f.is_finite())?;
        Ok(f)
    }
    pub fn f64(&mut self) -> Result<f64> {
        let f = f64::from_le_bytes(self.bytes()?);
        require(f.is_finite() && f >= 0.)?;
        Ok(f)
    }
    pub fn point(&mut self) -> Result<Vec3> {
        Ok(Vec3::new(self.f32()?, self.f32()?, self.f32()?))
    }
}
impl DetailTile {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend((self.points.len() as u32).to_le_bytes());
        for ((p, n), w) in self.points.iter().zip(&self.normals).zip(&self.wear) {
            for v in p.to_array().into_iter().chain(n.to_array()).chain([*w]) {
                out.extend(v.to_le_bytes());
            }
        }
        for cell in &self.cells {
            out.extend(cell.start.to_le_bytes());
            out.push(cell.len() as u8);
        }
        for f in &self.faces {
            for v in f {
                out.extend(v.to_le_bytes());
            }
        }
        out
    }
}
impl TerrainDetail {
    pub fn decode(
        base: TerrainSnapshot,
        mut limit: usize,
        mut read: impl FnMut(usize) -> Result<Vec<u8>>,
    ) -> Result<Self> {
        let grid = base.grid();
        let n = grid.cells();
        let mut tiles = Vec::new();
        let mut edges = BTreeMap::new();
        for (i, id) in grid.tiles().enumerate() {
            let bytes = read(i)?;
            let mut r = Reader(&bytes);
            let size = r.count(28)?;
            require(size > 0 && size <= limit.saturating_mul(3))?;
            let mut tile = DetailTile {
                points: Vec::with_capacity(size),
                normals: Vec::with_capacity(size),
                wear: Vec::with_capacity(size),
                faces: Vec::new(),
                cells: Vec::with_capacity(n * n),
            };
            let [ox, oz] = grid.tile_origin(id);
            let [x0, z0] = grid.world([ox, oz]);
            let [x1, z1] = grid.world([ox + n, oz + n]);
            for _ in 0..size {
                let p = r.point()?;
                let normal = r.point()?;
                let wear = r.f32()?;
                require(
                    (0.0..=1.).contains(&wear)
                        && (x0..=x1).contains(&p.x())
                        && (z0..=z1).contains(&p.z())
                        && (normal.length() - 1.).abs() < 0.001,
                )?;
                if p.x() == x0 || p.x() == x1 || p.z() == z0 || p.z() == z1 {
                    let v = (p.y(), normal, wear);
                    let key = (p.x().to_bits(), p.z().to_bits());
                    let entry = edges.entry(key).or_insert((
                        v,
                        0usize,
                        1 + usize::from(
                            p.x() != grid.bounds()[0][0]
                                && p.x() != grid.bounds()[1][0]
                                && (p.x() == x0 || p.x() == x1),
                        ),
                        1 + usize::from(
                            p.z() != grid.bounds()[0][1]
                                && p.z() != grid.bounds()[1][1]
                                && (p.z() == z0 || p.z() == z1),
                        ),
                    ));
                    require(entry.0 == v)?;
                    entry.1 += 1;
                }
                tile.points.push(p);
                tile.normals.push(normal);
                tile.wear.push(wear);
            }
            let mut total = 0u32;
            for _ in 0..n * n {
                let start = r.u32()?;
                let [count] = r.bytes()?;
                require((2..=128).contains(&count) && count as usize <= limit)?;
                limit -= count as usize;
                tile.cells.push(
                    start
                        ..start
                            .checked_add(count as u32)
                            .ok_or(ErrorKind::InvalidData)?,
                );
                total += count as u32;
            }
            require(r.0.len() == total as usize * 12)?;
            let mut order: Vec<_> = tile.cells.iter().enumerate().collect();
            order.sort_unstable_by_key(|(_, r)| r.start);
            for (j, range) in order {
                require(range.start as usize == tile.faces.len())?;
                let lo = grid.world([ox + j % n, oz + j / n]);
                let hi = grid.world([ox + j % n + 1, oz + j / n + 1]);
                let mut area = 0.;
                for _ in range.clone() {
                    let face = [r.u32()?, r.u32()?, r.u32()?];
                    require(face.iter().all(|&k| (k as usize) < size))?;
                    let tri = face.map(|k| tile.points[k as usize]);
                    require(tri.iter().all(|p| {
                        (lo[0]..=hi[0]).contains(&p.x()) && (lo[1]..=hi[1]).contains(&p.z())
                    }))?;
                    let [a, b, c] = tri;
                    let y = (b - a).cross(c - a).y();
                    require(y > 0.)?;
                    area += y as f64;
                    tile.faces.push(face);
                }
                let expected = 2. * f64::from(hi[0] - lo[0]) * f64::from(hi[1] - lo[1]);
                require((area - expected).abs() < expected * 0.00001)?;
            }
            tiles.push(tile);
        }
        require(edges.values().all(|v| v.1 == v.2 * v.3))?;
        Ok(Self {
            base,
            tiles: tiles.into(),
        })
    }
    pub(super) fn triangle(&self, key: u32) -> Result<[Vec3; 3]> {
        let w = self.base.grid().dimensions()[0] - 1;
        let i = key as usize / 128;
        let (tile, faces) = self.cell([i % w, i / w]).ok_or(ErrorKind::InvalidData)?;
        Ok(faces
            .get(key as usize % 128)
            .ok_or(ErrorKind::InvalidData)?
            .map(|v| tile.points[v as usize]))
    }
}
