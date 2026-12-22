//! Predict coverage on the tangent plane below the eye. This is only a
//! prefetch hint. The pixel shader chooses the actual mip from derivatives
//! and always has a published ancestor for hills, cuts and off-axis views.
use super::{Lens, PageKey, PageLayout, TerrainDetail, io};
use crate::landscape::render::FOCAL;

// Copy and publication are separate updates two draws apart.
// The next draw shares the published batch.
const HORIZON: f32 = 5.;
const FAST: f32 = 0.8; // metres per draw, above the normal prediction range

#[derive(Clone, Copy, PartialEq)]
pub(super) struct View {
    pub(super) uv: [f32; 2],
    size: [f32; 2],
    height: f32,
    yaw: f32,
    pitch: f32,
    extent: [u32; 2],
    hybrid: bool,
    // Horizontal displacement through the publication horizon, in metres.
    travel: f32,
}

impl View {
    pub fn new(detail: &TerrainDetail, lens: Lens, extent: [u32; 2], hybrid: bool) -> Self {
        let [min, max] = detail.base().grid().bounds();
        let size = [max[0] - min[0], max[1] - min[1]];
        let [x, y, z] = lens.eye.to_array();
        let level = detail.height([x, z]).unwrap_or(0.);
        Self {
            uv: [(x - min[0]) / size[0], (max[1] - z) / size[1]],
            size,
            height: (y - level).max(0.10),
            yaw: lens.yaw,
            pitch: lens.pitch,
            extent,
            hybrid,
            travel: 0.,
        }
    }

    // A single large step could be a cut. Only track fast translations
    // when consecutive frame displacements agree in direction and speed.
    pub fn tracking(self, old: Option<Self>, previous: Option<Self>) -> Self {
        if let (Some(last), Some(prev)) = (old, previous) {
            let delta = |a: Self, b: Self| {
                let x = (a.uv[0] - b.uv[0]) * self.size[0];
                let z = (a.uv[1] - b.uv[1]) * self.size[1];
                [x, z]
            };
            let [x, z] = delta(self, last);
            let [a, b] = delta(last, prev);
            let speed = x.hypot(z);
            if (FAST..=10.).contains(&speed) && (x - a).hypot(z - b) <= 0.25 * speed {
                return self.predict(last);
            }
        }
        self.ahead(old)
    }

    /// Predict through the copy and publication steps. Do not extrapolate
    /// across a cut or a large rotation.
    pub fn ahead(self, old: Option<Self>) -> Self {
        let Some(old) = old else { return self };
        let delta = |k: usize| self.uv[k] - old.uv[k];
        if (0..2).any(|k| (delta(k) * self.size[k]).abs() > 0.5) {
            return self;
        }
        self.predict(old)
    }

    fn predict(self, old: Self) -> Self {
        let delta = |k: usize| self.uv[k] - old.uv[k];
        if (self.yaw - old.yaw).abs() > 0.1
            || (self.pitch - old.pitch).abs() > 0.1
            || (self.height - old.height).abs() > 0.25
        {
            return self;
        }
        let predicted = |a: f32, b: f32| a + HORIZON * (a - b);
        Self {
            uv: std::array::from_fn(|k| predicted(self.uv[k], old.uv[k])),
            travel: HORIZON * (delta(0) * self.size[0]).hypot(delta(1) * self.size[1]),
            height: predicted(self.height, old.height).max(0.1),
            yaw: predicted(self.yaw, old.yaw),
            pitch: predicted(self.pitch, old.pitch),
            ..self
        }
    }
    pub fn visit(
        self,
        layout: PageLayout,
        mut request: impl FnMut(PageKey, u32) -> io::Result<()>,
    ) -> io::Result<[u32; 2]> {
        let focus = layout
            .at_uv(self.uv, 0)
            .ok_or_else(|| io::Error::other("invalid terrain camera"))?
            .xy;
        let [w, h] = self.extent.map(|n| n.max(1) as f32);
        let half_x = w / (FOCAL * h);
        let half_y = 1. / FOCAL;
        let focal_pixels = 0.5 * h * FOCAL;
        let texels = layout.inner() as f32;
        let (s, c) = self.yaw.sin_cos();
        let (v, b) = self.pitch.sin_cos();
        let [nx, ny] = layout.tiles().map(|n| n as f32);
        // Measure distances in pages of the current mip. Account for rounding
        // to complete pages on each axis, including narrow terrain strips.
        let mut sx = self.size[0] / nx;
        let mut sy = self.size[1] / ny;
        let [mut px, mut py] = [self.uv[0] * nx, self.uv[1] * ny];
        // When tracking a moving view, keep the high-priority footprint
        // and its parents. At rest, include the lower-priority halo too.
        const PRIORITY_RHO: f32 = 2.2;
        let moving = !self.hybrid && self.travel > 0.;
        // At speed, defer pages crossed in less than the interval
        // between batches. Never defer mip 6 (8 m at 960 texels/m) or
        // coarser parents. The shader can still use resident fine pages.
        let batch_travel = if self.travel >= FAST * HORIZON {
            2. * self.travel / HORIZON
        } else {
            0.
        };
        let max_rho = if moving { PRIORITY_RHO } else { 2.65 };
        // The root is already pinned. Inspect at most a 31x31 window per
        // level, regardless of virtual dimensions or camera altitude.
        for mip in 0..layout.root().mip {
            let side = sx.max(sy);
            let altitude = self.height / side;
            // Defer new leaves beyond 1.5 pages of predicted travel.
            let defer = moving
                && ((mip == 0 && self.travel > 1.5 * side) || (mip < 6 && batch_travel > side));
            if !defer && altitude < 4. * focal_pixels / texels {
                let [cx, cy] = focus.map(|i| (i >> mip) as i32);
                let [mx, my] = layout.page_dimensions(mip).unwrap().map(|n| n as i32 - 1);
                for y in (cy - 15).max(0)..=(cy + 15).min(my) {
                    let z = (y as f32 + 0.5 - py) * sy / side;
                    for x in (cx - 15).max(0)..=(cx + 15).min(mx) {
                        let dx = (x as f32 + 0.5 - px) * sx / side;
                        let ahead = dx * s + z * c;
                        let depth = b * ahead - v * altitude;
                        let u = (dx * c - z * s).abs() - depth * half_x;
                        let t = (v * ahead + b * altitude).abs() - depth * half_y;
                        // Keep a halo for motion, slopes and page corners.
                        if depth < -1. || u.max(t) > 1.2 {
                            continue;
                        }
                        // On the tangent plane the horizontal pixel span is depth/focal.
                        // Omit a leaf only if even its far corner is well inside the
                        // direct region (0.8 mm). Keep parents for slopes and sudden cuts.
                        if self.hybrid
                            && mip == 0
                            && (depth + std::f32::consts::FRAC_1_SQRT_2) * side
                                < 0.00075 * focal_pixels
                        {
                            continue;
                        }
                        // At grazing angles the footprint grows with both
                        // depth and the reciprocal cosine to the ground.
                        let length = (dx * dx + z * z + altitude * altitude).sqrt();
                        let rho = depth.max(0.) * texels * length / (focal_pixels * altitude);
                        if rho > max_rho && length > 1.5 {
                            continue;
                        }
                        // Protect the intermediate mips before asking for
                        // fine detail. Otherwise a fast return trip can
                        // jump straight to the root between adjacent tiles.
                        let visible = depth > 0. && u.max(t) < 0.8;
                        let fallback = mip > 0 && (rho < 0.95 || length < 1.5);
                        // A parent's center may be just outside the visible
                        // frustum even when several of its children are in it.
                        let support = mip > 0 && rho < 0.55;
                        // Prefer pages fully inside the view to fringe
                        // requests. Within a tier, prefer larger projected
                        // footprints instead of the page table's slot order.
                        let interior = depth > 0. && u.max(t) < -0.5;
                        let footprint = ((2.65 - rho).max(0.) * 10.) as u32;
                        let vote = 1
                            + u32::from(mip)
                            + footprint
                            + 64 * u32::from(visible)
                            + 32 * u32::from(rho < PRIORITY_RHO)
                            + 128 * u32::from(interior)
                            + 128 * u32::from(fallback)
                            + 256 * u32::from(support);
                        request(
                            PageKey {
                                xy: [x as u32, y as u32],
                                mip,
                            },
                            vote,
                        )?;
                    }
                }
            }
            sx *= 2.;
            sy *= 2.;
            px *= 0.5;
            py *= 0.5;
        }
        Ok(focus)
    }
}

#[cfg(test)]
mod tests;
