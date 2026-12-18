//! Compact, per-region results. Only stable IDs cross the authoring boundary.
//! Slot numbers belong to one immutable cook.
use super::*;

pub const MAX_GENERATED: usize = 2 << 20;
pub(super) const RECORD_BYTES: usize = 26;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleInfo {
    pub id: String,
    pub asset: String,
    pub ground_cover: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Generated {
    pub id: u64,
    pub rule: u8,
    pub pinned: bool,
    pub xz: [f32; 2],
    pub yaw: f32,
    pub scale: f32,
}

impl Grid {
    /// Generated positions are measured in metres with half-open cell bounds.
    pub fn region(&self, xz: [f32; 2]) -> Option<[u16; 2]> {
        let mut cell = [0; 2];
        for i in 0..2 {
            let v = (xz[i] - self.origin[i] as f32) / f32::from(self.region_m);
            if !(0.0..f32::from(self.dimensions[i])).contains(&v) {
                return None;
            }
            cell[i] = v as u16;
        }
        Some(cell)
    }
}

impl BiomeMap {
    pub fn rules(&self) -> &[RuleInfo] {
        &self.profile.rules
    }

    pub fn generated(&self, cell: [u16; 2]) -> &[Generated] {
        self.scatter.get(&cell).map_or(&[], Vec::as_slice)
    }

    pub fn instances(&self) -> impl Iterator<Item = &Generated> {
        self.scatter.values().flatten()
    }

    #[cfg(feature = "world-encode")]
    pub fn encode_scatter(&self, cell: [u16; 2]) -> Vec<u8> {
        let items = self.generated(cell);
        let mut bytes = Vec::with_capacity(items.len() * RECORD_BYTES);
        for item in items {
            bytes.extend(item.id.to_le_bytes());
            bytes.extend([item.rule, u8::from(item.pinned)]);
            for n in [item.xz[0], item.xz[1], item.yaw, item.scale] {
                bytes.extend(n.to_le_bytes());
            }
        }
        bytes
    }

    pub(super) fn decode_scatter(
        &mut self,
        cell: [u16; 2],
        bytes: &[u8],
        ids: &mut BTreeSet<u64>,
    ) -> io::Result<()> {
        let (rows, tail) = bytes.as_chunks::<RECORD_BYTES>();
        if !tail.is_empty() {
            return Err(invalid("invalid scatter record length"));
        }
        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            let id = u64::from_le_bytes(row[..8].try_into().unwrap());
            let rule = row[8];
            let [x, z, yaw, scale] = row[10..]
                .as_chunks::<4>()
                .0
                .first_chunk::<4>()
                .unwrap()
                .map(f32::from_le_bytes);
            let xz = [x, z];
            if usize::from(rule) >= self.rules().len()
                || row[9] > 1
                || self.grid.region(xz) != Some(cell)
                || !(0.0..=std::f32::consts::TAU).contains(&yaw)
                || !scale.is_finite()
                || scale <= 0.
                || !ids.insert(id)
                || items.last().is_some_and(|last: &Generated| last.id >= id)
            {
                return Err(invalid("invalid scatter instance, owner or duplicate ID"));
            }
            items.push(Generated {
                id,
                rule,
                pinned: row[9] != 0,
                xz,
                yaw,
                scale,
            });
        }
        self.scatter.insert(cell, items);
        Ok(())
    }
}

#[cfg(feature = "world-encode")]
impl BiomeMap {
    /// Install a complete set of cell records and derive its encoded count.
    pub fn set_instances(
        &mut self,
        cells: std::collections::BTreeMap<[u16; 2], Vec<Generated>>,
    ) -> io::Result<()> {
        let mut total = 0;
        for (&cell, items) in &cells {
            if items.is_empty()
                || items.len() > MAX_GENERATED - total
                || items.windows(2).any(|w| w[0].id >= w[1].id)
                || items.iter().any(|g| {
                    self.grid.region(g.xz) != Some(cell)
                        || usize::from(g.rule) >= self.rules().len()
                })
            {
                return Err(invalid("invalid generated cell"));
            }
            total += items.len();
        }
        self.scatter = cells;
        self.profile.generated = total;
        Ok(())
    }
}
