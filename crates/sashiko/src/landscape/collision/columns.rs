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
        let mut table = Self::empty(grid);
        if let Some(field) = field {
            for p in rocks.iter().filter(|p| p.kind != RockKind::Scree) {
                let mesh = &field.library.prototypes[p.prototype as usize].collision;
                table.include(mesh.positions.iter().map(|&v| p.pose.point(v)));
            }
        }
        table
    }
    pub(super) fn empty(grid: crate::terrain::TerrainGrid) -> Self {
        let [origin, far] = grid.bounds();
        // At most 128 KiB. Clamp geometry *and* rays to the same end cells,
        // so queries just outside the resident bed are conservative too.
        let size = [far[0] - origin[0], far[1] - origin[1]];
        let rate = 1. / (size[0].max(size[1]) / 128.).max(2.);
        let [width, height] = size.map(|v| ((v * rate).ceil() as usize).clamp(1, 128));
        Self {
            origin,
            rate,
            width,
            height,
            ranges: Box::default(),
        }
    }
    pub(super) fn include(&mut self, vertices: impl IntoIterator<Item = Vec3>) {
        if self.ranges.is_empty() {
            self.ranges = vec![Extent::default(); self.width * self.height].into_boxed_slice();
        }
        let mut span = [Extent::default(); 3];
        for v in vertices {
            for (e, component) in span.iter_mut().zip(v.to_array()) {
                e.include(component);
            }
        }
        let [x0, z0] = self.cell(span[0].low, span[2].low);
        let [x1, z1] = self.cell(span[0].high, span[2].high);
        for z in z0..=z1 {
            for x in x0..=x1 {
                let extent = &mut self.ranges[z * self.width + x];
                extent.include(span[1].low);
                extent.include(span[1].high);
            }
        }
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
