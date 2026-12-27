//! Reference silhouettes and escape directions of the unreduced
//! crown. Projection is only an input to mesh construction. Neither
//! the resulting geometry nor its normals depend on the runtime eye.
use super::*;
use crate::model::{Tile, VIEW_COUNT, ViewLayout, axes};

#[derive(Clone, Copy)]
pub(super) struct Image {
    axes: [Vec3; 3],
    scale: [f32; 3],
    tile: Tile,
}

const MIP: usize = 1;
const SIDE: usize = Canopy::SIDE;
pub(super) struct Hull<'a> {
    pub(super) atlas: &'a Canopy,
    images: [Image; VIEW_COUNT],
}

impl Image {
    // The baking pass filters 2x2 samples before storing mip 0.
    // Combine a 3x3 neighbourhood to ignore individual needle gaps.
    fn project(&self, c: &Canopy, p: Vec3) -> Option<(f32, f32)> {
        let [u, v, w] = self.axes;
        let [width, height] = self.tile.extent().map(|n| n >> MIP);
        let [sx, sy, sz] = self.scale;
        let position = p - c.center;
        let x = (0.5 + position.dot(u) * sx) * width as f32;
        let y = (0.5 - position.dot(v) * sy) * height as f32;
        if x < 0. || y < 0. || x >= width as f32 || y >= height as f32 {
            return None;
        }
        let px = x as usize;
        let py = y as usize;
        let mut weight = 0u32;
        let mut depth = 0u32;
        for j in py.saturating_sub(1)..=(py + 1).min(height - 1) {
            for i in px.saturating_sub(1)..=(px + 1).min(width - 1) {
                let k = 4 * (SIDE * SIDE + self.tile.index(MIP, i, j)) + 3;
                let alpha = u32::from(c.color[k]);
                weight += alpha;
                depth += alpha * u32::from(c.normal_depth[k]);
            }
        }
        if weight < 38 {
            return None;
        }
        let front = depth as f32 / (255. * weight as f32);
        let gap = front - (0.5 + position.dot(w) * sz);
        Some((weight as f32 / (9. * 255.), gap))
    }
}
impl<'a> Hull<'a> {
    pub(super) fn new(c: &'a Canopy) -> Result<Self, Error> {
        if c.color.len() != Canopy::map_bytes()
            || c.normal_depth.len() != Canopy::map_bytes()
            || c.size.iter().any(|x| !x.is_finite() || *x <= 0.)
        {
            return Err(Error::Invalid("woodland projections"));
        }
        let layout = ViewLayout::for_size(c.size);
        let [w, h] = c.size.map(f32::recip);
        let images = std::array::from_fn(|i| Image {
            axes: axes(i),
            tile: layout.tile(i),
            scale: if i == 8 { [w, w, h] } else { [w, h, w] },
        });
        Ok(Self { atlas: c, images })
    }

    // Four side axes and the top suffice for a silhouette. The other
    // four have the opposite depth ordering but the same projection.
    pub(super) fn fit(&self, center: Vec3, tip: Vec3) -> Vec3 {
        let support = |t: f32| {
            let p = center + (tip - center) * t;
            [0, 2, 8, 1, 3]
                .iter()
                .all(|&i| self.images[i].project(self.atlas, p).is_some())
        };
        // Stop at the first occupied part of the tip, keeping clearance
        // for the taper of the branch and for a single sparse twig.
        for t in [0.86, 0.73, 0.60, 0.47] {
            if support(t) {
                return center + (tip - center) * (t + 0.14);
            }
        }
        center + (tip - center) * 0.55
    }
    pub(super) fn sky(&self, center: Vec3) -> (Vec3, f32) {
        let mut open = 0.;
        let mut bent = Vec3::ZERO;
        for image in self.images {
            let visibility = match image.project(self.atlas, center) {
                Some((coverage, gap)) => 1. - coverage * (gap * 10.).clamp(0., 1.),
                None => 1.,
            };
            let weight = if image.tile.view() == 8 { 2.75 } else { 1. };
            let k = weight * visibility;
            open += k;
            bent += image.axes[2] * k;
        }
        (bent, open / 10.75)
    }
}
