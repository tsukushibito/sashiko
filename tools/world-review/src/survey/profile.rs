//! Longitudinal and transverse profiles. Cache just the fixed height fields
//! and routes while the section dialog is open, not the entire biome archive.
use super::{MAX_SAMPLES, Xz};
use crate::{Digest, Result, Review, invalid};
use sashiko::{
    asset::world::route::{Ribbon, Routes},
    authoring::world::Surface,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileQuery {
    /// Follow an authored centre line or supply a line in world metres.
    pub route: Option<String>,
    #[serde(default)]
    pub line: Vec<Xz>,
    /// Horizontal distance along the route for a cross section.
    pub across_at: Option<f32>,
    pub half_width: Option<f32>,
    pub spacing: Option<f32>,
}

#[derive(Debug, Serialize)]
pub struct ProfilePoint {
    pub distance: f32,
    pub xz: Xz,
    pub before: f32,
    pub after: f32,
    pub water: Option<f32>,
    pub protected: bool,
}

#[derive(Debug, Serialize)]
pub struct Profile {
    pub revision: Digest,
    pub samples: Vec<ProfilePoint>,
}

fn distance(a: Xz, b: Xz) -> f32 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn path_length(path: &[Xz]) -> f32 {
    path.windows(2).map(|p| distance(p[0], p[1])).sum()
}

fn cross(line: &Ribbon, at: f32, width: Option<f32>) -> Result<Vec<Xz>> {
    let pair = line
        .stations()
        .windows(2)
        .find(|s| s[0].distance <= at && at <= s[1].distance)
        .ok_or_else(|| invalid("cross section lies outside the route"))?;
    let (a, b) = (pair[0], pair[1]);
    let t = (at - a.distance) / (b.distance - a.distance);
    let lerp = |x: f32, y: f32| x + t * (y - x);
    let half = width.unwrap_or(lerp(a.point.width, b.point.width) * 0.5 + line.shoulder());
    if !half.is_finite() || half <= 0. {
        return Err(invalid("invalid section half_width"));
    }
    // Normalize after interpolation so a change of direction cannot shorten
    // the requested span. The midpoint stays on the sampled centre line.
    let [dx, dz]: Xz = std::array::from_fn(|i| lerp(a.tangent[i], b.tangent[i]));
    let norm = dx.hypot(dz);
    if norm < 1e-6 {
        return Err(invalid("undefined cross section at a U-turn"));
    }
    let normal = [-dz / norm, dx / norm];
    Ok([-half, half]
        .map(|d| std::array::from_fn(|k| lerp(a.point.xz[k], b.point.xz[k]) + d * normal[k]))
        .to_vec())
}

impl ProfileQuery {
    fn path(&self, profiles: &Profiles) -> Result<Vec<Xz>> {
        if let Some(id) = &self.route {
            if !self.line.is_empty() {
                return Err(invalid("specify route or line"));
            }
            let r = profiles
                .current()
                .find(id)
                .or_else(|| profiles.base.find(id))
                .ok_or_else(|| invalid(format!("unknown route {id}")))?;
            if let Some(d) = self.across_at {
                return cross(r, d, self.half_width);
            }
            if self.half_width.is_some() {
                return Err(invalid("half_width requires across_at"));
            }
            Ok(r.stations().iter().map(|s| s.point.xz).collect())
        } else if self.line.len() >= 2 && self.across_at.is_none() && self.half_width.is_none() {
            Ok(self.line.clone())
        } else {
            Err(invalid("expected a route or two or more points"))
        }
    }
}

/// Sample equal horizontal intervals without duplicating interior knots.
fn resample(points: &[Xz], spacing: f32) -> Result<Vec<(f32, Xz)>> {
    if !spacing.is_finite() || spacing <= 0. {
        return Err(invalid("invalid profile spacing"));
    }
    let mut samples = Vec::new();
    let mut start = 0.;
    for p in points.windows(2) {
        let length = distance(p[0], p[1]);
        if !length.is_finite() || length < 0.0001 {
            return Err(invalid("invalid or coincident profile points"));
        }
        while (samples.len() as f32) * spacing < start + length {
            if samples.len() >= MAX_SAMPLES - 1 {
                return Err(invalid("too many profile samples"));
            }
            let d = samples.len() as f32 * spacing;
            let t = (d - start) / length;
            samples.push((
                d,
                std::array::from_fn(|k| p[0][k] + (p[1][k] - p[0][k]) * t),
            ));
        }
        start += length;
    }
    samples.push((
        start,
        *points.last().ok_or_else(|| invalid("empty profile"))?,
    ));
    Ok(samples)
}

struct Terrain {
    surface: Surface,
    routes: Option<Arc<Routes>>,
}
impl Terrain {
    fn find(&self, id: &str) -> Option<&Ribbon> {
        self.routes.as_ref()?.find(id)
    }
}

pub(crate) struct Profiles {
    pub revision: Digest,
    base: Terrain,
    selected: Option<Terrain>,
}

impl Review {
    pub(crate) fn profiles(&self, revision: Digest) -> Result<Profiles> {
        let load = |id| -> Result<Terrain> {
            let layers = self.layers(id)?;
            Ok(Terrain {
                surface: Surface::new(&self.project.grid, self.project.terrain, &layers)?,
                routes: layers.routes,
            })
        };
        Ok(Profiles {
            revision,
            base: load(self.data.base)?,
            selected: (revision != self.data.base)
                .then(|| load(revision))
                .transpose()?,
        })
    }

    pub fn profile(&self, revision: Digest, query: &ProfileQuery) -> Result<Profile> {
        let profiles = self.profiles(revision)?;
        let path = query.path(&profiles)?;
        // Explicit spacing must fit the query budget. With no requested
        // spacing, fit even the longest valid route in one response.
        let spacing = query.spacing.unwrap_or_else(|| {
            let step = f32::from(self.project.grid.step_m);
            (step * 0.5).max(path_length(&path) / (MAX_SAMPLES - 2) as f32)
        });
        profiles.sample(&path, spacing)
    }
}

impl Profiles {
    fn current(&self) -> &Terrain {
        self.selected.as_ref().unwrap_or(&self.base)
    }

    /// Use the available chart width even for short cross sections. A power
    /// of two keeps the midpoint and end aligned, within the UI draw budget.
    #[cfg(feature = "studio")]
    pub(crate) fn chart(&self, query: &ProfileQuery) -> Result<Profile> {
        let path = query.path(self)?;
        self.sample(&path, path_length(&path) / 128.)
    }

    fn sample(&self, path: &[Xz], spacing: f32) -> Result<Profile> {
        let current = self.current();
        if path.iter().any(|&p| !current.surface.contains(p)) {
            return Err(invalid("profile outside world"));
        }
        let samples = resample(path, spacing)?
            .into_iter()
            .map(|(distance, xz)| {
                let m = current.surface.measure(xz)?;
                Ok(ProfilePoint {
                    distance,
                    xz,
                    before: if self.selected.is_some() {
                        self.base.surface.height(xz)?
                    } else {
                        m.y
                    },
                    after: m.y,
                    water: current
                        .routes
                        .as_ref()
                        .and_then(|r| r.water(xz, m.y))
                        .map(|w| w.level),
                    protected: m.protected,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Profile {
            revision: self.revision,
            samples,
        })
    }
}
