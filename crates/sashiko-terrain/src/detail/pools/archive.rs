//! Retain volume curves in f64 and reference the canonical detailed faces.
use super::super::archive::{Reader, require};
use super::*;
use std::io::Result;

impl PoolNetwork {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (&h, &c) in self.ceiling.iter().zip(&self.channel_cover) {
            out.extend(h.to_le_bytes());
            out.extend(c.to_le_bytes());
        }
        out.extend((self.pools.len() as u32).to_le_bytes());
        for (p, curve) in self.pools.iter().zip(&self.curves) {
            for v in [p.bottom, p.spill, p.center[0], p.center[1]] {
                out.extend(v.to_le_bytes())
            }
            out.extend(
                match p.outlet {
                    PoolOutlet::Pool(i) => i,
                    PoolOutlet::Edge => NONE,
                    PoolOutlet::River => NONE - 1,
                }
                .to_le_bytes(),
            );
            for &v in curve {
                out.extend(v.to_le_bytes());
            }
        }
        out.extend((self.shares.len() as u32).to_le_bytes());
        for ((s, curve), cover) in self.shares.iter().zip(&self.portions).zip(&self.covers) {
            out.extend(s.cell.to_le_bytes());
            out.extend(s.pool.to_le_bytes());
            out.extend(s.intake.to_le_bytes());
            for v in curve {
                out.extend(v.to_le_bytes())
            }
            for v in cover {
                out.extend(v.to_le_bytes())
            }
        }
        out.extend((self.faces.len() as u32).to_le_bytes());
        for f in &self.faces {
            out.extend(f.key.to_le_bytes());
            out.extend(f.pool.to_le_bytes());
        }
        out.extend((self.river.faces.len() as u32).to_le_bytes());
        for (key, tri) in &self.river.faces {
            out.extend(key.to_le_bytes());
            for p in tri {
                out.extend(p.y().to_le_bytes());
            }
        }
        out
    }
    pub fn decode(detail: &TerrainDetail, map: Arc<HydrologyMap>, bytes: &[u8]) -> Result<Self> {
        let mut r = Reader(bytes);
        require(map.grid() == detail.base().grid())?;
        let n = map.cells().len();
        let mut ceiling = Vec::new();
        let mut channel_cover = Vec::new();
        for _ in 0..n {
            ceiling.push(r.f32()?);
            let c = r.f32()?;
            require((0.0..=1.0001).contains(&c))?;
            channel_cover.push(c);
        }
        let mut pools = Vec::new();
        let mut curves = Vec::new();
        fn curve(r: &mut Reader<'_>) -> Result<Curve> {
            let mut c = [0.; STEPS + 1];
            for v in &mut c {
                *v = r.f64()?;
            }
            require(c[0] == 0. && c.is_sorted())?;
            Ok(c)
        }
        for _ in 0..r.count(20 + 8 * (STEPS + 1))? {
            let bottom = r.f32()?;
            let spill = r.f32()?;
            let center = [r.f32()?, r.f32()?];
            require(bottom <= spill && map.index(center).is_some())?;
            let outlet = match r.u32()? {
                NONE => PoolOutlet::Edge,
                k if k == NONE - 1 => PoolOutlet::River,
                k => {
                    require((k as usize) < pools.len())?;
                    PoolOutlet::Pool(k)
                }
            };
            let c = curve(&mut r)?;
            pools.push(Depression {
                bottom,
                spill,
                center,
                outlet,
                capacity: c[STEPS],
            });
            curves.push(c);
        }
        let mut shares = Vec::new();
        let mut portions = Vec::new();
        let mut covers = Vec::new();
        let mut offsets = vec![0; n + 1];
        let mut last = None;
        for _ in 0..r.count(16 + 12 * (STEPS + 1))? {
            let cell = r.u32()?;
            let pool = r.u32()?;
            let intake = r.f64()?;
            require(
                last < Some((cell, pool))
                    && (cell as usize) < n
                    && (pool as usize) < pools.len()
                    && intake <= 1.,
            )?;
            last = Some((cell, pool));
            let c = curve(&mut r)?;
            let mut cover = [0.; STEPS + 1];
            for v in &mut cover {
                *v = r.f32()?;
                require(*v >= 0.)?;
            }
            offsets[cell as usize + 1] += 1;
            shares.push(PoolShare {
                pool,
                cell,
                intake,
                capacity: c[STEPS],
                full_cover: cover[STEPS],
            });
            portions.push(c);
            covers.push(cover);
        }
        for i in 1..=n {
            offsets[i] += offsets[i - 1];
        }
        let mut faces = Vec::new();
        for _ in 0..r.count(8)? {
            let key = r.u32()?;
            let pool = r.u32()?;
            require(
                (pool as usize) < pools.len()
                    && faces.last().is_none_or(|f: &PoolFace| f.key < key),
            )?;
            faces.push(PoolFace {
                key,
                pool,
                bed: detail.triangle(key)?,
            });
        }
        let mut river = WaterSheet::default();
        for _ in 0..r.count(16)? {
            let key = r.u32()?;
            require(river.faces.last().is_none_or(|f| f.0 < key))?;
            let mut tri = detail.triangle(key)?;
            for p in &mut tri {
                *p = Vec3::new(p.x(), r.f32()?, p.z())
            }
            river.faces.push((key, tri));
        }
        require(r.0.is_empty())?;
        Ok(Self {
            map,
            pools,
            faces,
            shares,
            curves,
            portions,
            covers,
            river,
            channel_cover,
            offsets,
            ceiling,
        })
    }
}
