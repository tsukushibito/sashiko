//! Reference silhouettes and escape directions of the unreduced
//! crown. The same projections serve the original wood and the reduced
//! shoots during mesh preparation, independently of the runtime eye.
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

/// The trunk and all levels of its branches share one crown in model space.
pub struct Hull<'a> {
    pub(super) atlas: &'a Canopy,
    images: [Image; VIEW_COUNT],
}

impl Image {
    // The baking pass filters 2x2 samples before storing mip 0.
    // Combine a 3x3 neighbourhood to ignore individual needle gaps.
    fn footprint(&self, c: &Canopy, p: Vec3) -> Option<(usize, usize, f32)> {
        let [u, v, w] = self.axes;
        let [width, height] = self.tile.extent().map(|n| n >> MIP);
        let [sx, sy, sz] = self.scale;
        let position = p - c.center;
        let x = (0.5 + position.dot(u) * sx) * width as f32;
        let y = (0.5 - position.dot(v) * sy) * height as f32;
        if x < 0. || y < 0. || x >= width as f32 || y >= height as f32 {
            return None;
        }
        Some((x as usize, y as usize, 0.5 + position.dot(w) * sz))
    }

    fn gather(&self, c: &Canopy, px: usize, py: usize, mut sample: impl FnMut(u32, u32)) {
        let [width, height] = self.tile.extent().map(|n| n >> MIP);
        for j in py.saturating_sub(1)..=(py + 1).min(height - 1) {
            for i in px.saturating_sub(1)..=(px + 1).min(width - 1) {
                let k = 4 * (SIDE * SIDE + self.tile.index(MIP, i, j)) + 3;
                sample(u32::from(c.color[k]), u32::from(c.normal_depth[k]));
            }
        }
    }

    fn project(&self, c: &Canopy, p: Vec3) -> Option<(f32, f32)> {
        let (px, py, receiver) = self.footprint(c, p)?;
        let mut weight = 0u32;
        let mut depth = 0u32;
        self.gather(c, px, py, |alpha, front| {
            weight += alpha;
            depth += alpha * front;
        });
        if weight < 38 {
            return None;
        }
        let front = depth as f32 / (255. * weight as f32);
        let gap = front - receiver;
        Some((weight as f32 / (9. * 255.), gap))
    }

    fn cover(&self, c: &Canopy, p: Vec3) -> f32 {
        let Some((px, py, receiver)) = self.footprint(c, p) else {
            return 0.;
        };
        // Compare before filtering so that a rear branch cannot cancel
        // nearer leaves. Allow one depth code for coincident surfaces,
        // then ramp up over roughly two texels of the projection.
        let mut blocked = 0.;
        self.gather(c, px, py, |alpha, front| {
            let gap = front as f32 - receiver * 255. - 1.;
            blocked += alpha as f32 * (gap / 8.).clamp(0., 1.);
        });
        blocked / (9. * 255.)
    }

    fn weight(&self) -> f32 {
        if self.tile.view() == 8 { 2.75 } else { 1. }
    }
}
impl<'a> Hull<'a> {
    pub fn new(c: &'a Canopy) -> Result<Self, Error> {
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
    /// Ambient visibility of a wood surface in model space. Keep a broad
    /// component for glancing reflections and weight the forward hemisphere
    /// by the surface cosine. The viewer and the sun can move freely.
    pub fn opening(&self, position: Vec3, normal: Vec3) -> f32 {
        let mut open = 0.;
        let mut total = 0.;
        for image in &self.images {
            let cosine = normal.dot(image.axes[2]).max(0.);
            let weight = image.weight() * (1. + 2. * cosine);
            open += weight * (1. - image.cover(self.atlas, position));
            total += weight;
        }
        open / total
    }

    pub(super) fn sky(&self, center: Vec3) -> (Vec3, f32) {
        let mut open = 0.;
        let mut bent = Vec3::ZERO;
        for image in self.images {
            let visibility = match image.project(self.atlas, center) {
                Some((coverage, gap)) => 1. - coverage * (gap * 10.).clamp(0., 1.),
                None => 1.,
            };
            let k = image.weight() * visibility;
            open += k;
            bent += image.axes[2] * k;
        }
        (bent, open / 10.75)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canopy(size: [f32; 2]) -> Canopy {
        Canopy {
            center: Vec3::new(0.5, 2., -0.25),
            size,
            color: vec![0; Canopy::map_bytes()],
            normal_depth: vec![0; Canopy::map_bytes()],
            relief: Mesh::default(),
        }
    }

    fn patch(c: &mut Canopy, view: usize, alpha: u8) {
        let tile = ViewLayout::for_size(c.size).tile(view);
        let [x, y] = tile.extent().map(|n| n >> (MIP + 1));
        for j in y - 2..=y + 2 {
            for i in x - 2..=x + 2 {
                let k = 4 * (SIDE * SIDE + tile.index(MIP, i, j)) + 3;
                c.color[k] = alpha;
                c.normal_depth[k] = 192;
            }
        }
    }

    #[test]
    fn only_foliage_in_front_of_the_branch_occludes_it() {
        for size in [[4., 4.], [3., 12.]] {
            for view in [0, 6, 8] {
                let mut c = canopy(size);
                let [right, _, toward] = axes(view);
                let span = if view == 8 { size[1] } else { size[0] };
                let visibility = |c: &Canopy| Hull::new(c).unwrap().opening(c.center, toward);
                assert_eq!(visibility(&c), 1.);
                patch(&mut c, view, 128);
                let partial = visibility(&c);
                patch(&mut c, view, 255);
                let h = Hull::new(&c).unwrap();
                let covered = h.opening(c.center, toward);
                assert!(covered < partial && partial < 1.);
                assert!(covered < h.opening(c.center, -toward));
                assert_eq!(h.opening(c.center + toward * (0.3 * span), toward), 1.);
                assert_eq!(h.opening(c.center + right * (0.25 * size[0]), toward), 1.);
                c.rescale(1.7).unwrap();
                assert_eq!(visibility(&c), covered);
            }
        }
    }

    #[test]
    fn depth_filter_retains_foreground_leaves_and_rejects_self_occlusion() {
        let mut c = canopy([5., 5.]);
        let tile = ViewLayout::Square.tile(8);
        let [x, y] = tile.extent().map(|n| n >> (MIP + 1));
        let receiver = c.center;
        let index = |dx| 4 * (SIDE * SIDE + tile.index(MIP, x + dx, y)) + 3;
        // One leaf in front, one behind. Their mean depth is precisely
        // the receiver depth. Only the front leaf covers the branch.
        for (dx, depth) in [(0, 192), (1, 63)] {
            c.color[index(dx)] = 255;
            c.normal_depth[index(dx)] = depth;
        }
        let cover = |c: &Canopy| Hull::new(c).unwrap().images[8].cover(c, receiver);
        assert!((cover(&c) - 1. / 9.).abs() < 1e-6);
        c.normal_depth[index(0)] = 128;
        assert_eq!(cover(&c), 0.);
    }

    #[test]
    fn an_enclosed_branch_sees_less_sky_than_the_stem_below_it() {
        let mut c = canopy([4., 6.]);
        for view in 0..VIEW_COUNT {
            patch(&mut c, view, 255);
        }
        let h = Hull::new(&c).unwrap();
        let crown = h.opening(c.center, Vec3::X);
        let stem = h.opening(c.center - Vec3::Y * 2., Vec3::X);
        assert!((0.0..0.05).contains(&crown));
        assert!(stem > 0.5 && stem < 1.);
    }
}
