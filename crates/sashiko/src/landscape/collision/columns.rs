//! Reject short rain rays over open ground before visiting the physics BVH.
//! Cells conservatively enclose transformed shells, including rock lips which
//! overhang a tile edge. Only the physics query can accept a hit.
use super::*;

#[derive(Clone, Copy)]
struct Extent {
    low: f32,
    high: f32,
}

impl Default for Extent {
    fn default() -> Self {
        Self {
            low: f32::INFINITY,
            high: f32::NEG_INFINITY,
        }
    }
}

impl Extent {
    fn include(&mut self, v: f32) {
        self.low = self.low.min(v);
        self.high = self.high.max(v);
    }
}

pub(in crate::landscape) struct Columns {
    origin: [f32; 2],
    rate: f32,
    width: usize,
    height: usize,
    ranges: Box<[Extent]>,
}

impl Columns {
    pub(in crate::landscape) fn build(
        grid: crate::terrain::TerrainGrid,
        field: Option<&RockField>,
    ) -> Self {
        Self::for_sites(grid, field, field.map_or(&[], |f| f.instances.as_slice()))
    }
    pub(super) fn for_sites(
        grid: crate::terrain::TerrainGrid,
        field: Option<&RockField>,
        rocks: &[RockInstance],
    ) -> Self {
        let [origin, far] = grid.bounds();
        // At most 128 KiB. Clamp geometry *and* rays to the same end cells,
        // so queries just outside the resident bed are conservative too.
        let size = [far[0] - origin[0], far[1] - origin[1]];
        let rate = 1. / (size[0].max(size[1]) / 128.).max(2.);
        let [width, height] = size.map(|v| ((v * rate).ceil() as usize).clamp(1, 128));
        let mut table = Self {
            origin,
            rate,
            width,
            height,
            ranges: Box::default(),
        };
        let Some(field) = field else {
            return table;
        };
        if rocks.iter().all(|p| p.kind == RockKind::Scree) {
            return table;
        }
        table.ranges = vec![Extent::default(); width * height].into_boxed_slice();
        for p in rocks.iter().filter(|p| p.kind != RockKind::Scree) {
            let mesh = &field.library.prototypes[p.prototype as usize].collision;
            let mut span = [Extent::default(); 3];
            for &v in &mesh.positions {
                for (e, component) in span.iter_mut().zip(p.pose.point(v).to_array()) {
                    e.include(component);
                }
            }
            let [x0, z0] = table.cell(span[0].low, span[2].low);
            let [x1, z1] = table.cell(span[0].high, span[2].high);
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let extent = &mut table.ranges[z * width + x];
                    extent.include(span[1].low);
                    extent.include(span[1].high);
                }
            }
        }
        table
    }

    fn cell(&self, x: f32, z: f32) -> [usize; 2] {
        [
            (((x - self.origin[0]) * self.rate) as usize).min(self.width - 1),
            (((z - self.origin[1]) * self.rate) as usize).min(self.height - 1),
        ]
    }

    pub(super) fn touches(&self, from: Vec3, to: Vec3) -> bool {
        if self.ranges.is_empty() {
            return false;
        }
        let [x0, z0] = self.cell(from.x().min(to.x()), from.z().min(to.z()));
        let [x1, z1] = self.cell(from.x().max(to.x()), from.z().max(to.z()));
        if (x1 + 1 - x0) * (z1 + 1 - z0) > 16 {
            return true;
        }
        let low = from.y().min(to.y());
        let high = from.y().max(to.y());
        (z0..=z1).any(|z| {
            (x0..=x1).any(|x| {
                let span = self.ranges[z * self.width + x];
                span.low <= high && span.high >= low
            })
        })
    }
}
