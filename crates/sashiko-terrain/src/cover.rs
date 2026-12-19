//! Site suitability is independent of instantaneous rain and camera position.
use super::{HydrologyMap, TerrainSnapshot};

/// Meadow, green, dry, moss and litter. A remainder exposes the existing bed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundCover(pub [f32; 5]);

impl GroundCover {
    pub fn at(
        surface: &TerrainSnapshot,
        drainage: &HydrologyMap,
        at: [usize; 2],
        bank: f32,
    ) -> Self {
        let s = surface.vertex(at);
        if s.river_depth > 0. {
            return Self([0.; 5]);
        }
        let [x, z] = surface.grid().world(at);
        let n = surface.normal(at);
        let sun = (0.72 * n.y() + 0.60 * n.z() + 0.35 * n.x()).clamp(0., 1.);
        let patch = (0.55 * (x * 0.51 + z * 0.28).sin()
            + 0.36 * (z * 0.73 - x * 0.29).cos()
            + 0.22 * (x * 1.51 + z * 1.18).sin())
        .clamp(-1., 1.);
        let shade = (1. - sun + 0.26 * (x * 0.18 - z * 0.21).sin()).clamp(0., 1.);
        let catchment = drainage.index([x, z]).map_or(0., |i| {
            let cell = &drainage.cells()[i];
            (cell.catchment_m2 / drainage.cell_width().powi(2))
                .max(1.)
                .log2()
                .min(9.)
                / 9.
        });
        let moisture = (0.24 + 0.33 * shade + 0.27 * catchment + 0.66 * bank
            - 0.17 * s.permeability
            + 0.18 * patch)
            .clamp(0., 1.);
        let moss = ((moisture - 0.54) * 5.2).clamp(0., 1.);
        let litter = ((shade - 0.35) * 4. + 0.18 * patch).clamp(0., 1.) * (1. - moss);
        let dry = ((0.24 - moisture) * 5.5).clamp(0., 1.) * (1. - litter);
        let green = ((moisture - 0.29) * 4.8 + 0.26 * patch).clamp(0., 1.)
            * (1. - moss - litter - dry).max(0.);
        let auto = [
            (1. - dry - moss - litter - green).max(0.),
            green,
            dry,
            moss,
            litter,
        ];
        let exposed = (1. - s.material[0] as f32 / 255.) * (1. - 0.72 * bank);
        let cover = (s.material[2] as f32 / 255. * (1.65 + 0.7 * s.soil_depth.min(1.))).min(1.)
            * (0.83 + 0.16 * patch)
            * exposed;
        let manual = s.cover.map(|w| w as f32 / 255.);
        let fraction = cover * (1. - manual.iter().sum::<f32>()).max(0.);
        Self(std::array::from_fn(|k| auto[k] * fraction + manual[k]))
    }

    /// Linear, spatially averaged diffuse response for rays wider than a leaf.
    pub fn albedo(self, bed: [f32; 3]) -> [f32; 3] {
        const COLORS: [[f32; 3]; 5] = [
            [0.13, 0.096, 0.049],
            [0.086, 0.136, 0.029],
            [0.206, 0.135, 0.063],
            [0.045, 0.069, 0.019],
            [0.102, 0.063, 0.024],
        ];
        let mut out = bed;
        for (w, color) in self.0.into_iter().zip(COLORS) {
            for k in 0..3 {
                out[k] += w * (color[k] - bed[k]);
            }
        }
        out
    }
}
