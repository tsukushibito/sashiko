//! Site suitability is independent of instantaneous rain and camera position.
use super::{HydrologyMap, TerrainSnapshot};

/// Five active layers per draw. The material library may contain any number.
pub type GroundPalette = [GroundMaterial; 5];

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroundMaterial {
    pub id: String,
    pub name: String,
    pub width_m: f32,
    pub uptake: f32,
    pub capillary: f32,
    pub darkening: f32,
    pub roughness_loss: f32,
    pub film: f32,
    pub normal_scale: f32,
    pub albedo: [f32; 3],
    pub rule: u8,
    pub weight: f32,
    pub moisture: [f32; 2],
    pub slope: [f32; 2],
    pub bank: [f32; 2],
    pub soil: [f32; 2],
    pub catchment: [f32; 2],
    pub shade: [f32; 2],
}
impl GroundMaterial {
    pub fn validate(palette: &GroundPalette) -> Result<(), &'static str> {
        for (i, m) in palette.iter().enumerate() {
            if m.id.is_empty()
                || m.id.len() > 63
                || !m
                    .id
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-')
                || palette[..i].iter().any(|p| p.id == m.id)
                || m.name.trim().is_empty()
                || m.name.len() > 128
                || m.rule >= 5
                || !(0.0625..=15.99).contains(&m.width_m)
                || !(0.0..=10.).contains(&m.weight)
                || ![m.film, m.normal_scale]
                    .iter()
                    .all(|x| (0.0..=2.).contains(x))
                || ![m.uptake, m.capillary, m.darkening, m.roughness_loss]
                    .iter()
                    .chain(&m.albedo)
                    .all(|x| (0.0..=1.).contains(x))
                || !([m.moisture, m.bank, m.soil, m.catchment, m.shade]
                    .into_iter()
                    .all(|[a, b]| a >= 0. && b <= 1. && a <= b))
                || !(m.slope[0] >= 0. && m.slope[1] <= 90. && m.slope[0] <= m.slope[1])
            {
                return Err("invalid ground palette");
            }
        }
        Ok(())
    }
}

/// The remainder exposes the existing bed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundCover(pub [f32; 5]);

impl GroundCover {
    pub fn at(
        surface: &TerrainSnapshot,
        drainage: &HydrologyMap,
        at: [usize; 2],
        bank: f32,
        palette: &GroundPalette,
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
        let mut auto = std::array::from_fn::<_, 5, _>(|i| {
            let m = &palette[i];
            if ![
                (moisture, m.moisture),
                (shade, m.shade),
                (bank, m.bank),
                (catchment, m.catchment),
                (s.soil_depth.clamp(0., 1.), m.soil),
            ]
            .into_iter()
            .all(|(x, [a, b])| x >= a && x <= b)
            {
                return 0.;
            }
            if m.slope != [0., 90.] {
                let angle = n.y().clamp(0., 1.).acos().to_degrees();
                if !(m.slope[0]..=m.slope[1]).contains(&angle) {
                    return 0.;
                }
            }
            auto[m.rule as usize] * m.weight
        });
        let sum = auto.iter().sum::<f32>();
        if sum > 1. {
            for x in &mut auto {
                *x /= sum;
            }
        }
        let exposed = (1. - s.material[0] as f32 / 255.) * (1. - 0.72 * bank);
        let cover = (s.material[2] as f32 / 255. * (1.65 + 0.7 * s.soil_depth.min(1.))).min(1.)
            * (0.83 + 0.16 * patch)
            * exposed;
        let manual = s.cover.map(|w| w as f32 / 255.);
        let fraction = cover * (1. - manual.iter().sum::<f32>()).max(0.);
        Self(std::array::from_fn(|k| auto[k] * fraction + manual[k]))
    }

    /// Linear, spatially averaged diffuse response for rays wider than a leaf.
    pub fn albedo(self, bed: [f32; 3], palette: &GroundPalette) -> [f32; 3] {
        let mut out = bed;
        for (w, color) in self.0.into_iter().zip(palette.iter().map(|m| m.albedo)) {
            for k in 0..3 {
                out[k] += w * (color[k] - bed[k]);
            }
        }
        out
    }
}
