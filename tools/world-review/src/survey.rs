//! Read-only terrain measurements. Resolve the immutable base and the requested
//! cook explicitly; never inspect a moving game pointer or an unsaved draft.
use crate::{Digest, Result, Review, invalid, landscape::Location};
use sashiko::{
    asset::world::{
        WorldSource,
        route::{Projection, Route, Water},
    },
    authoring::world::{Area, Measurement, Surface},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

mod check;
mod profile;
pub use check::{Earthworks, LineCheck};
#[cfg(feature = "studio")]
pub(crate) use profile::Profiles;
pub use profile::{Profile, ProfilePoint, ProfileQuery};

const MAX_SAMPLES: usize = 8192;
type Xz = [f32; 2];

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurveyQuery {
    #[serde(default)]
    pub points: Vec<Xz>,
    pub area: Option<Area>,
}

#[derive(Debug, Serialize)]
pub struct SurveyPoint {
    #[serde(flatten)]
    pub terrain: Measurement,
    pub landscape: Option<Location>,
    pub route: Option<String>,
    pub projection: Option<Projection>,
    pub water: Option<Water>,
    pub manual: Vec<String>,
    pub pinned: Vec<String>,
    pub generated: BTreeMap<String, usize>,
}

#[derive(Debug, Serialize)]
pub struct Survey {
    pub revision: Digest,
    pub samples: usize,
    pub capacity: usize,
    pub max_offset_cm: i16,
    pub step_m: u16,
    pub points: Vec<SurveyPoint>,
}

impl Review {
    pub fn route_source(&self, revision: Digest) -> Result<Vec<Route>> {
        WorldSource::read_routes(&self.version(revision).join("source"))
    }

    pub fn survey(&self, revision: Digest, query: SurveyQuery) -> Result<Survey> {
        let grid = &self.project.grid;
        let rules = self.project.terrain;
        let layers = self.layers(revision)?;
        let surface = Surface::new(grid, rules, &layers)?;
        let mut coords = query.points;
        let step = f32::from(grid.step_m);
        if let Some(area) = query.area {
            coords.extend(
                area.points(grid)
                    .map_err(invalid)?
                    .into_iter()
                    .map(|p| p.map(|c| f32::from(c) * step)),
            );
        }
        if !(1..=MAX_SAMPLES).contains(&coords.len()) {
            return Err(invalid("survey requires 1..8192 points"));
        }
        let mut points = Vec::with_capacity(coords.len());
        // Count generated objects by nearest terrain node once per query.
        let mut counts = BTreeMap::<[i32; 2], (BTreeMap<String, usize>, Vec<String>)>::new();
        let key = |xz: Xz| xz.map(|v| (v / step).round() as i32);
        if let Some(map) = &layers.biomes {
            let requested: BTreeSet<_> = coords.iter().copied().map(key).collect();
            for g in map.instances() {
                let at = key(g.xz);
                if requested.contains(&at) {
                    let (by_rule, pins) = counts.entry(at).or_default();
                    *by_rule
                        .entry(map.rules()[g.rule as usize].id.clone())
                        .or_default() += 1;
                    if g.pinned {
                        pins.push(format!("{:016x}", g.id));
                    }
                }
            }
        }
        for xz in coords {
            let terrain = surface.measure(xz)?;
            let (generated, pinned) = counts.get(&key(xz)).cloned().unwrap_or_default();
            let route = layers.routes.as_ref().and_then(|n| n.at(xz));
            points.push(SurveyPoint {
                landscape: layers.biomes.as_ref().and_then(|m| Location::at(m, xz)),
                route: route.map(|(line, _)| line.id().to_owned()),
                projection: route.map(|(_, p)| p),
                water: layers.routes.as_ref().and_then(|n| n.water(xz, terrain.y)),
                terrain,
                generated,
                pinned,
                manual: layers
                    .placements
                    .iter()
                    .filter(|p| key([p.x.into(), p.z.into()]) == key(xz))
                    .map(|p| p.id.clone())
                    .collect(),
            });
        }
        Ok(Survey {
            revision,
            samples: layers.terrain.len(),
            capacity: rules.capacity,
            max_offset_cm: rules.max_cm,
            step_m: grid.step_m,
            points,
        })
    }
}
