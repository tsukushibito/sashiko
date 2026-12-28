//! Only cull a distant tree if the continuous height field hides its
//! entire crown. Each row is a prefix maximum of lower bounds on the
//! terrain skyline, indexed by horizontal slope, not by camera pixels.
//! No temporal readback, no occlusion inferred from another tree.
use super::{Mesh, Region, Vec3};
use crate::terrain::TerrainGrid;

const BINS: usize = 192;
const SCALE: f32 = 64.;
const STEPS: usize = 48;
const GUARD: f32 = 0.25;

/// A vertical cylinder about the placement origin. The final mesh includes
/// limbs and overhanging sprays, which need not stay in the source diagram.
#[derive(Clone, Copy)]
pub(super) struct Crown {
    radius: f32,
    top: f32,
}
impl Crown {
    pub(super) fn new(mesh: &Mesh, skyline: &Mesh, height: f32) -> Self {
        let mut square = 0_f32;
        let mut top = 0_f32;
        for v in mesh.vertices.iter().chain(&skyline.vertices) {
            let p = v.position;
            square = square.max(p.x() * p.x() + p.z() * p.z());
            top = top.max(p.y());
        }
        Self {
            radius: square.sqrt() / height,
            top: top / height,
        }
    }
}

pub(super) struct Ridge {
    rows: Vec<[f32; BINS]>,
    axis: usize,
    direction: f32,
    first: f32,
    inverse: f32,
}
impl Default for Ridge {
    fn default() -> Self {
        Self {
            rows: Vec::with_capacity(STEPS),
            axis: 0,
            direction: 1.,
            first: 0.,
            inverse: 0.,
        }
    }
}

impl Ridge {
    pub(super) fn update(
        &mut self,
        region: Option<&Region>,
        eye: Vec3,
        forward: Vec3,
        [w, h]: [u32; 2],
    ) {
        self.rows.clear();
        // The clearance check in Region encloses a 75 mm near plane,
        // including jitter, up to a 3:1 aspect ratio.
        if w > h.saturating_mul(3) || h < 16 || eye.x().abs().max(eye.z().abs()) > 16_384. {
            return;
        }
        if let Some((grid, bed)) = region.and_then(|r| r.occluder(eye)) {
            self.build(grid, bed, eye, forward);
        }
    }

    fn build(&mut self, grid: TerrainGrid, bed: &[f32], eye: Vec3, forward: Vec3) {
        let axis = usize::from(forward.z().abs() > forward.x().abs());
        self.axis = axis;
        let dir = [forward.x(), forward.z()][axis].signum();
        self.direction = dir;
        let origin = grid.lattice([eye.x(), eye.z()]);
        let n = grid.dimensions()[axis];
        let stride = [1, n];
        let spacing = grid.spacing();
        self.inverse = spacing.recip();
        let start = if dir > 0. {
            origin[axis].floor()
        } else {
            origin[axis].ceil()
        } + 2. * dir;
        self.first = (start - origin[axis]) * dir * spacing;
        for i in 0..STEPS {
            let at = start + dir * i as f32;
            if !(0. ..n as f32).contains(&at) {
                break;
            }
            let offset = at as usize * stride[axis];
            let step = stride[1 - axis];
            let depth = self.first + spacing * i as f32;
            let dx = depth * self.inverse / SCALE;
            let x0 = origin[1 - axis] - (BINS / 2) as f32 * dx;
            let mut row = self
                .rows
                .last()
                .copied()
                .unwrap_or([f32::NEG_INFINITY; BINS]);
            // A bin covers at most 49/64 of a cell. Even with the
            // lateral guard there can be at most one internal vertex.
            // The pond bed bounds both sides of every terrain morph.
            for (j, horizon) in row.iter_mut().enumerate() {
                let x = x0 + dx * j as f32;
                let lo = x - 0.004;
                let hi = x + dx + 0.004;
                if lo < 0. || hi >= (n - 1) as f32 {
                    continue;
                }
                let a = offset + lo as usize * step;
                let b = offset + (hi as usize + 1) * step;
                let y = bed[a].min(bed[a + step]).min(bed[b]);
                *horizon = horizon.max((y - eye.y() - GUARD) / depth);
            }
            self.rows.push(row);
        }
    }

    pub(super) fn hides(&self, delta: Vec3, height: f32, crown: Crown) -> bool {
        if self.rows.is_empty() {
            return false;
        }
        let p = [delta.x(), delta.z()];
        let d = self.direction * p[self.axis];
        let r = crown.radius * height + GUARD;
        let near = d - r;
        if near < self.first || near < super::SHADOW_DISTANCE + 8. {
            return false;
        }
        let index = (((near - self.first) * self.inverse) as usize).min(self.rows.len() - 1);
        let across = p[1 - self.axis];
        let high = |u: f32| u / if u > 0. { near } else { d + r };
        let left = (BINS / 2) as f32 - SCALE * high(r - across);
        let right = (BINS / 2) as f32 + SCALE * high(across + r);
        if left < 0. || right >= BINS as f32 {
            return false;
        }
        let top = high(delta.y() + height * crown.top + GUARD);
        self.rows[index][left as usize..=right as usize]
            .iter()
            .all(|&s| s > top)
    }
}

#[cfg(test)]
mod tests;
