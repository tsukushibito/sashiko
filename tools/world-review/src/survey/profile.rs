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

/// Keep the distances defined by the route or section. Recovering a known
/// width from the rounded world endpoints can add a duplicate final sample.
#[derive(Clone, Copy)]
struct Vertex {
    distance: f32,
    xz: Xz,
}

fn cross(line: &Ribbon, at: f32, width: Option<f32>) -> Result<Vec<Vertex>> {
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
        .map(|d| Vertex {
            distance: d + half,
            xz: std::array::from_fn(|k| lerp(a.point.xz[k], b.point.xz[k]) + d * normal[k]),
        })
        .to_vec())
}

impl ProfileQuery {
    fn path(&self, profiles: &Profiles) -> Result<Vec<Vertex>> {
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
            Ok(r.stations()
                .iter()
                .map(|s| Vertex {
                    distance: s.distance,
                    xz: s.point.xz,
                })
                .collect())
        } else if self.line.len() >= 2 && self.across_at.is_none() && self.half_width.is_none() {
            let mut path = Vec::with_capacity(self.line.len());
            let mut distance = 0.;
            path.push(Vertex {
                distance,
                xz: self.line[0],
            });
            for p in self.line.windows(2) {
                distance += (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]);
                path.push(Vertex { distance, xz: p[1] });
            }
            Ok(path)
        } else {
            Err(invalid("expected a route or two or more points"))
        }
    }
}

/// Sample equal horizontal intervals without duplicating interior knots.
fn resample(points: &[Vertex], interval: impl FnOnce(f32) -> f32) -> Result<Vec<Vertex>> {
    let last = *points.last().ok_or_else(|| invalid("empty profile"))?;
    let spacing = interval(last.distance);
    if !spacing.is_finite() || spacing <= 0. {
        return Err(invalid("invalid profile spacing"));
    }
    let mut samples = Vec::new();
    for p in points.windows(2) {
        let (a, b) = (p[0], p[1]);
        let length = b.distance - a.distance;
        if !length.is_finite() || length < 0.0001 || a.xz == b.xz {
            return Err(invalid("invalid or coincident profile points"));
        }
        while (samples.len() as f32) * spacing < b.distance {
            if samples.len() >= MAX_SAMPLES - 1 {
                return Err(invalid("too many profile samples"));
            }
            let distance = samples.len() as f32 * spacing;
            let t = (distance - a.distance) / length;
            samples.push(Vertex {
                distance,
                xz: std::array::from_fn(|k| a.xz[k] + (b.xz[k] - a.xz[k]) * t),
            });
        }
    }
    samples.push(last);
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
        // Explicit spacing must fit the query budget. With no requested
        // spacing, fit even the longest valid route in one response.
        let step = f32::from(self.project.grid.step_m);
        self.profiles(revision)?.sample(query, |length| {
            query
                .spacing
                .unwrap_or((step * 0.5).max(length / (MAX_SAMPLES - 2) as f32))
        })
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
        self.sample(query, |length| length / 128.)
    }

    fn sample(&self, query: &ProfileQuery, interval: impl FnOnce(f32) -> f32) -> Result<Profile> {
        let path = query.path(self)?;
        let current = self.current();
        if path.iter().any(|p| !current.surface.contains(p.xz)) {
            return Err(invalid("profile outside world"));
        }
        let samples = resample(&path, interval)?
            .into_iter()
            .map(|Vertex { distance, xz }| {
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
