//! Forest floor from the crown seen from above. This affects the
//! accumulated litter and habitat for grass, independently of the sun's
//! current azimuth, camera LOD and shadow distance.
use super::*;
use crate::terrain::GroundCover;
use crate::vegetation::model::ViewLayout;

fn cover(site: &mut GroundCover, shade: f32) {
    // Never turn the mineral fraction into grass or fill a cut trail.
    let [wild, green, dry, moss, _] = site.0;
    let leaf = (wild + green + dry + 0.33 * moss) * shade;
    site.0[0] *= 1. - shade;
    site.0[1] *= 1. - shade;
    site.0[2] *= 1. - shade;
    site.0[3] *= 1. - 0.33 * shade;
    site.0[4] += leaf;
}

impl Source {
    pub(in crate::landscape::render) fn forest_floor(&self, ground: &mut Ground) {
        // Applied once to the private immutable view before DDGI albedo,
        // the ground VT and three-dimensional stands are prepared.
        let habitat = Arc::make_mut(&mut ground.habitat);
        let grid = ground.detail.base().grid();
        let [origin, _] = grid.bounds();
        let [w, h] = grid.dimensions();
        let d = grid.spacing();
        for tree in &self.sites {
            let map = &self.models[tree.key].tree.canopy;
            let top = ViewLayout::for_size(map.size).tile(8);
            // 8 x 8 plan-view footprint. Leaves reach a little beyond
            // the drip line. Round the density falloff inside the gutter.
            let side = tree.width * 1.31;
            let center = [tree.center.x(), tree.center.z()];
            let sample = |axis: usize, add: f32| {
                ((center[axis] + add * side - origin[axis]) / d).max(0.) as usize
            };
            let start = (0..4).map(|n| (Canopy::SIDE >> n).pow(2)).sum::<usize>();
            let alpha = |x: i32, z: i32| {
                if !(0..8).contains(&x) || !(0..8).contains(&z) {
                    return 0.;
                }
                let i = start + top.index(4, x as usize, z as usize);
                f32::from(map.color[i * 4 + 3]) / 255.
            };
            let [s, c] = tree.turn;
            for j in sample(1, -0.72)..=sample(1, 0.72).min(h - 1) {
                for i in sample(0, -0.72)..=sample(0, 0.72).min(w - 1) {
                    let p = grid.world([i, j]);
                    let x = p[0] - center[0];
                    let z = p[1] - center[1];
                    let u = (c * x + s * z) * 8. / side + 3.5;
                    let v = (-s * x + c * z) * 8. / side + 3.5;
                    let a = u.floor() as i32;
                    let b = v.floor() as i32;
                    if !(-1..8).contains(&a) || !(-1..8).contains(&b) {
                        continue;
                    }
                    let t = u - a as f32;
                    let q = v - b as f32;
                    let row = |b| alpha(a, b) * (1. - t) + alpha(a + 1, b) * t;
                    let shade = (row(b) * (1. - q) + row(b + 1) * q) * 0.97;
                    cover(&mut habitat.sites[j * w + i], shade);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlapping_crowns_conserve_the_mineral_fraction() {
        let mut grass = GroundCover([0.2, 0.3, 0.1, 0.1, 0.02]);
        for q in [0.5, 0.9, 1.] {
            let before = grass.0[4];
            cover(&mut grass, q);
            assert!(grass.0[4] > before);
            assert!((grass.0.iter().sum::<f32>() - 0.72).abs() < 1e-6);
        }
        assert_eq!(grass.0[0..3], [0.; 3]);
        let mut road = GroundCover([0.; 5]);
        cover(&mut road, 1.);
        assert_eq!(road.0, [0.; 5]);
    }
}
