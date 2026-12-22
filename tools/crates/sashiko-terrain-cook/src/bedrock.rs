//! A common geological field sampled by meshing, material preparation and placement.
use super::*;
use sashiko_terrain::{BedrockSample, DrainageCell};

/// Regional controls. A source lithology overrides the fallback used by imported beds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BedrockSettings {
    pub fallback: Geology,
    pub joint_azimuth_deg: f32,
    pub joint_spacing_m: f32,
    pub weathering: f32,
    /// Local overrides of the derived geology. Never reshape the height field.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub patches: Vec<BedrockPatch>,
    /// Magnitude of bed-scale exfoliation before loose sediment moves.
    pub exfoliation_m: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rocks: Option<granite::RockRecipe>,
}

impl Default for BedrockSettings {
    fn default() -> Self {
        Self {
            fallback: Geology::Granite,
            joint_azimuth_deg: 21.,
            joint_spacing_m: 2.35,
            weathering: 0.45,
            patches: vec![],
            exfoliation_m: 0.,
            rocks: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BedrockPatch {
    pub id: u64,
    pub area: BrushPath,
    pub geology: Geology,
    pub joint_azimuth_deg: f32,
    pub joint_spacing_m: f32,
    pub weathering: f32,
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Transport {
    pub rock: Option<Geology>,
    pub eroded: f32,
    pub deposited: f32,
    pub weathered: f32,
}

pub(crate) type History = Option<Arc<[Transport]>>;

pub(crate) struct Site {
    pub point: [usize; 2],
    pub movement: Transport,
    pub earthwork_m: f32,
    pub graded_m: f32,
    pub road: f32,
    pub bank: f32,
    pub protection: f32,
}

impl BedrockSettings {
    pub(crate) fn relief_key(&self) -> Option<[f32; 3]> {
        (self.exfoliation_m > 0.).then_some([
            self.exfoliation_m,
            self.joint_azimuth_deg,
            self.joint_spacing_m,
        ])
    }
    pub(crate) fn validate(&self) -> io::Result<()> {
        if !(-360. ..=360.).contains(&self.joint_azimuth_deg)
            || !(0.05..=100.).contains(&self.joint_spacing_m)
            || !(0. ..=1.).contains(&self.weathering)
            || !(0. ..=3.).contains(&self.exfoliation_m)
        {
            return Err(invalid("invalid bedrock parameters"));
        }
        Ok(())
    }
    pub(crate) fn validate_patches(&self, grid: TerrainGrid) -> io::Result<()> {
        let mut ids = std::collections::BTreeSet::new();
        for p in &self.patches {
            if p.id == 0
                || !ids.insert(p.id)
                || ids.len() > 4096
                || !(-360. ..=360.).contains(&p.joint_azimuth_deg)
                || !(0.05..=100.).contains(&p.joint_spacing_m)
                || !(0. ..=1.).contains(&p.weathering)
            {
                return Err(invalid("invalid local bedrock settings"));
            }
            p.area.validate(grid)?;
        }
        Ok(())
    }

    /// A placement heuristic, not a simulation of geological time. Static moisture
    /// potential supplements the live water layer and never changes its mass.
    pub(crate) fn sample(
        &self,
        seed: u64,
        bed: &TerrainSnapshot,
        drainage: Option<&DrainageCell>,
        site: Site,
        patches: &[(&BedrockPatch, edit::Path)],
    ) -> BedrockSample {
        let p = site.point;
        let s = bed.vertex(p);
        let [x, z] = bed.grid().world(p);
        let [dx, dz, curvature] = bed.gradient(p);
        let slope_rad = dx.hypot(dz).atan();
        let history = site.movement;
        let mut geology = history.rock.unwrap_or(self.fallback);
        let mut age = self.weathering;
        let mut angle = self.joint_azimuth_deg;
        let mut pitch = self.joint_spacing_m;
        for (patch, path) in patches {
            if let Some(hit) = path.hit([x, z]) {
                if hit.weight >= 0.5 {
                    geology = patch.geology;
                }
                age = edit::mix(age, patch.weathering, hit.weight);
                // The direction of a joint is invariant to a half turn.
                let delta = (patch.joint_azimuth_deg - angle + 90.).rem_euclid(180.) - 90.;
                angle += hit.weight * delta;
                pitch = edit::mix(pitch, patch.joint_spacing_m, hit.weight);
            }
        }
        let (resistance, spacing) = match geology {
            Geology::Granite => (1., 1.),
            Geology::Sandstone => (0.82, 0.52),
            Geology::Alluvium => (0.12, 0.24),
        };
        let catchment_m2 = drainage.map_or(0., |c| c.catchment_m2);
        let bank = site.bank.max((s.river_depth * 25.).min(1.));
        let hollows = (curvature * 0.7).clamp(0., 1.);
        let retention = (1. - s.permeability * 0.65) * (1. - 0.65 * slope_rad.sin());
        let wetness = (bank + retention * (catchment_m2.ln_1p() * 0.083 + 0.25 * hollows)).min(1.);
        let alteration = geology::noise(seed ^ 0x1c4b, x / 16., z / 16.);
        let weathering =
            (age + 0.32 * wetness + 0.16 * alteration + (history.weathered * 8.).min(0.25)
                - 0.14 * slope_rad.sin())
            .clamp(0., 1.);
        let strike = geology::noise(seed ^ 0x2eaf, x / 64., z / 64.);
        let joint_azimuth_rad = (angle + strike * 15.).to_radians();
        let joint_spacing_m = pitch * spacing * (1. + 0.28 * alteration);
        let cut = (-site.earthwork_m).clamp(0., 2.);
        // A graded bank already carries the corresponding soil displacement.
        let blanket = (s.soil_depth + (site.earthwork_m - site.graded_m)).max(0.);
        let exposed = ((slope_rad - 0.35) * 1.35
            + (0.18 - blanket).clamp(-0.4, 0.18) * 1.7
            + 0.23 * cut
            + 0.28 * (history.eroded - history.deposited).clamp(-1., 1.)
            + 0.1 * alteration)
            .clamp(0., 1.);
        let exposure = exposed * resistance * (1. - site.road) * (1. - bank * 0.85);
        BedrockSample {
            geology,
            exposure,
            joint_azimuth_rad,
            joint_spacing_m,
            weathering,
            eroded_m: history.eroded,
            deposited_m: history.deposited,
            slope_rad,
            curvature,
            catchment_m2,
            wetness,
            earthwork_m: site.earthwork_m,
            road: site.road,
            bank,
            protection: site.protection,
        }
    }
}
