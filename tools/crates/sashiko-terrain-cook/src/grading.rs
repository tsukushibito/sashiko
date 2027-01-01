//! Cross-section of a graded road on the pre-existing bed. Influence ends
//! where the bank intersects the bed. Only the tread changes the road mask.
use super::*;
use edit::{Hit, Path, mix};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RoadGrading {
    /// Rise per horizontal metre on competent rock and loose fill.
    pub cut_tangent: f32,
    pub fill_tangent: f32,
    /// Stretch beyond both endpoints, measured along the end tangent.
    pub end_scale: f32,
    /// Finite work envelope, beyond the road. Last quarter fades out.
    pub reach_m: f32,
    /// Keep an existing ford's authored tread exactly inside the river
    /// stroke. Never extend the graded sides into the channel.
    pub authored_crossings: bool,
    /// Cut paired wheel grooves into the detailed surface. Disable when
    /// grading a walking bench and apply its narrower Footpath separately.
    pub wheel_ruts: bool,
}

impl Default for RoadGrading {
    fn default() -> Self {
        Self {
            cut_tangent: 1.36,
            fill_tangent: 0.62,
            end_scale: 1.85,
            reach_m: 48.,
            authored_crossings: false,
            wheel_ruts: true,
        }
    }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

// Smooth positive part of the height excess. A sharp intersection of the
// rising cut and falling hillside would alias into teeth on the sample grid.
// Width stays below the bank, so level ground never inverts or moves.
pub(crate) fn earthwork(depth: f32, bank: f32) -> f32 {
    let excess = depth - bank;
    // Scale the rounding on small embankments down quadratically.
    // The derivative is continuous and width/bank stays below 0.29.
    let square = bank * bank;
    let width = 3.4 * (square / (square + 35.));
    if excess.abs() >= width {
        excess.max(0.)
    } else {
        (excess + width).powi(2) / (4. * width)
    }
}

impl RoadGrading {
    pub(crate) fn valid(self) -> bool {
        (0.15..=3.).contains(&self.cut_tangent)
            && (0.15..=1.5).contains(&self.fill_tangent)
            && (1. ..=6.).contains(&self.end_scale)
            && (1. ..=256.).contains(&self.reach_m)
    }

    pub(crate) fn apply(
        self,
        mut bed: TerrainSample,
        path: &Path,
        hit: Hit,
        point: [f32; 2],
        road: f32,
    ) -> TerrainSample {
        let end = path.beyond_end(hit, point).min(hit.distance);
        let side2 = (hit.distance * hit.distance - end * end).max(0.);
        let distance = (side2 + (end / self.end_scale).powi(2)).sqrt();
        let run = (distance - path.shoulder()).max(0.);
        let limit = ease((1. - path.beyond_brush(hit) / self.reach_m) * 4.);
        let dy = bed.elevation - road;
        let cut = dy > 0.;
        let hardness = bed.hardness;
        let tangent = if cut {
            self.cut_tangent * (0.58 + hardness * 0.42)
        } else {
            self.fill_tangent
        };
        // Smooth the toe into the tread. A low relief band follows the
        // formation outside the tread without tilting the centreline.
        let toe = run * run / (run + 0.45);
        let rough = if cut { 0.24 * hardness } else { 0.055 };
        let relief = geology::noise(0x51a6, point[0] * 0.35, point[1] * 0.35);
        let bank = (tangent * toe + rough * ease(run / 2.) * relief).max(0.);
        let change = limit * earthwork(dy.abs(), bank);
        if change == 0. && hit.weight == 0. {
            return bed;
        }
        let original = bed.elevation;
        bed.elevation = if run == 0. && limit == 1. {
            road
        } else {
            bed.elevation - dy.signum() * change
        };
        let depth = bed.soil_depth;
        let moved = bed.elevation - original;
        bed.soil_depth = (depth + moved).clamp(0., 10_000.);
        let exposure = ease((-moved - depth + 0.15) / 0.45);
        let rubble = ease(1. - (run - 0.85).abs() * 0.67);
        let stone = exposure * (1. - 0.57 * rubble);
        let gravel = (1. - stone) * (0.21 + 0.57 * rubble);
        let face = [stone, 1. - stone - gravel, 0., gravel];
        let cover = ease(change / 0.32);
        bed.material = weights(std::array::from_fn(|k| {
            let pre = mix(bed.material[k] as f32, face[k] * 255., cover);
            mix(pre, [0., 211., 0., 44.][k], hit.weight)
        }));
        let removal = 1. - cover.max(hit.weight);
        bed.cover = bed.cover.map(|w| (w as f32 * removal) as u8);
        if moved > 0. {
            bed.hardness = mix(hardness, 0.43, cover);
            bed.permeability = mix(bed.permeability, 0.45, cover);
        }
        bed.permeability = mix(bed.permeability, 0.12, hit.weight);
        bed
    }
}
