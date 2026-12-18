//! A sorted list of (tile, segment) pairs. The index is derived once on cook
//! or load. Point queries and lattice iteration read the same candidate list.
use super::{Station, invalid};
use std::io;

const SIDE: i16 = 8;
type Tile = [i16; 2];
pub(super) type Entry = (Tile, u16);

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Lookup {
    pub(super) bounds: [[f32; 2]; 2],
    step: f32,
    entries: Vec<Entry>,
}

impl Lookup {
    pub(super) fn build(
        stations: &[Station],
        shoulder: f32,
        step: f32,
        remaining: &mut usize,
    ) -> io::Result<Self> {
        let mut index = Self {
            bounds: [[f32::INFINITY; 2], [f32::NEG_INFINITY; 2]],
            step,
            entries: Vec::new(),
        };
        // Use the largest margin even on a narrower reach so pruning never
        // changes which segment is nearest when the width varies.
        let mut margin = 0f32;
        for s in stations {
            let d = s.point.width * 0.5 + shoulder;
            margin = margin.max(d);
            for (i, p) in s.point.xz.into_iter().enumerate() {
                index.bounds[0][i] = index.bounds[0][i].min(p - d);
                index.bounds[1][i] = index.bounds[1][i].max(p + d);
            }
        }
        if index
            .bounds
            .iter()
            .flatten()
            .any(|v| !(f32::from(i16::MIN)..=f32::from(i16::MAX)).contains(&(v / step)))
        {
            return Err(invalid("route outside terrain lattice"));
        }
        for (i, pair) in stations.windows(2).enumerate() {
            let (a, b) = (pair[0].point.xz, pair[1].point.xz);
            let first = index.tile(std::array::from_fn(|k| {
                (a[k].min(b[k]) - margin).max(index.bounds[0][k])
            }));
            let last = index.tile(std::array::from_fn(|k| {
                (a[k].max(b[k]) + margin).min(index.bounds[1][k])
            }));
            for x in first[0]..=last[0] {
                for z in first[1]..=last[1] {
                    *remaining = remaining
                        .checked_sub(1)
                        .ok_or_else(|| invalid("route spatial index capacity exceeded"))?;
                    index.entries.push(([x, z], i as u16));
                }
            }
        }
        index.entries.sort_unstable();
        Ok(index)
    }

    fn tile(&self, p: [f32; 2]) -> Tile {
        p.map(|c| (c / (self.step * f32::from(SIDE))).floor() as i16)
    }

    pub(super) fn near(&self, xz: [f32; 2]) -> &[Entry] {
        if xz
            .iter()
            .enumerate()
            .any(|(i, x)| !(self.bounds[0][i]..=self.bounds[1][i]).contains(x))
        {
            return &[];
        }
        let key = self.tile(xz);
        let rest = &self.entries[self.entries.partition_point(|e| e.0 < key)..];
        &rest[..rest.partition_point(|e| e.0 == key)]
    }

    #[cfg(feature = "world-encode")]
    pub(super) fn lattice(&self) -> impl Iterator<Item = ([i16; 2], [f32; 2], &[Entry])> {
        self.entries
            .chunk_by(|a, b| a.0 == b.0)
            .flat_map(move |group| {
                let [x, z] = group[0].0.map(|n| n * SIDE);
                (0..SIDE).flat_map(move |dx| {
                    (0..SIDE).map(move |dz| {
                        let p = [x + dx, z + dz];
                        (p, p.map(|n| f32::from(n) * self.step), group)
                    })
                })
            })
    }
}
