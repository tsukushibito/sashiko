use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainStroke {
    pub id: u64,
    pub area: BrushPath,
    pub effect: TerrainEffect,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TerrainEffect {
    Raise {
        metres: f32,
    },
    Lower {
        metres: f32,
    },
    Flatten {
        elevation: f32,
    },
    Smooth,
    Restore,
    /// None restores environmental distribution without changing heights or soil.
    GroundCover {
        style: Option<String>,
        strength: f32,
    },
    Paint {
        material: [u8; 4],
    },
    Soil {
        depth: f32,
        hardness: f32,
        permeability: f32,
    },
    Protect {
        value: f32,
    },
    /// A walking trail follows the existing land and compresses its
    /// fine surface. No centreline heights or wheel ruts are implied.
    Footpath {
        depth_m: f32,
    },
    /// Target centre-line heights in metres, one per control point.
    Road {
        elevations: Vec<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grading: Option<RoadGrading>,
    },
    River {
        levels: Vec<f32>,
        depth: RiverProfile,
        speed: RiverProfile,
    },
}

/// Channel depth (metres) or speed (m/s). Samples use the same segment
/// and parameter as the free surface, including on spline strokes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RiverProfile {
    Constant(f32),
    Knots(Vec<f32>),
}

impl RiverProfile {
    fn valid(&self, count: usize, check: impl Fn(&f32) -> bool) -> bool {
        match self {
            Self::Constant(v) => check(v),
            Self::Knots(values) => values.len() == count && values.iter().all(check),
        }
    }

    pub(crate) fn at(&self, hit: &Hit) -> f32 {
        match self {
            Self::Constant(v) => *v,
            Self::Knots(values) => hit.level(values),
        }
    }
}

impl From<f32> for RiverProfile {
    fn from(value: f32) -> Self {
        Self::Constant(value)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrushPath {
    pub points: Vec<[f32; 2]>,
    pub radius: f32,
    /// Fraction of the radius at full strength.
    pub core: f32,
    #[serde(default)]
    pub spline: bool,
}

impl BrushPath {
    fn steps(&self) -> usize {
        if self.spline && self.points.len() > 2 {
            8
        } else {
            1
        }
    }

    /// The centre line used by the cooker. Borrow the knots for interactive
    /// overlays without allocating or drifting from the actual support tests.
    pub fn polyline(&self) -> impl ExactSizeIterator<Item = [f32; 2]> + '_ {
        let raw = &self.points;
        let steps = self.steps();
        let count = raw.len().saturating_sub(1) * steps + usize::from(!raw.is_empty());
        (0..count).map(move |k| {
            let (i, j) = (k / steps, k % steps);
            if j == 0 {
                return raw[i];
            }
            let t = j as f32 / steps as f32;
            std::array::from_fn(|k| {
                let [a, b, c, d] =
                    [i.saturating_sub(1), i, i + 1, (i + 2).min(raw.len() - 1)].map(|l| raw[l][k]);
                b + 0.5
                    * t
                    * (c - a + t * (2. * a - 5. * b + 4. * c - d + t * (3. * (b - c) + d - a)))
            })
        })
    }
    pub fn circle(center: [f32; 2], radius: f32) -> Self {
        Self {
            points: vec![center],
            radius,
            core: 0.,
            spline: false,
        }
    }
    pub(crate) fn validate(&self, g: TerrainGrid) -> io::Result<()> {
        if self.points.is_empty()
            || self.points.len() > 4096
            || !self.points.iter().copied().all(|p| g.contains(p))
            || self.points.windows(2).any(|w| w[0] == w[1])
            || !(0. ..=1.).contains(&self.core)
            || !(self.radius > 0. && self.radius <= 100_000.)
        {
            return Err(invalid("invalid terrain brush path"));
        }
        Ok(())
    }
}

impl TerrainStroke {
    pub(crate) fn validate(&self, g: TerrainGrid) -> io::Result<()> {
        use TerrainEffect::*;
        self.area.validate(g)?;
        let valid_levels = |v: &[f32]| {
            v.len() == self.area.points.len()
                && v.len() >= 2
                && v.iter().all(|x| x.abs() <= 100_000.)
        };
        if match &self.effect {
            Raise { metres } | Lower { metres } => *metres > 0. && *metres <= 100_000.,
            Flatten { elevation } => elevation.abs() <= 100_000.,
            Smooth | Restore => true,
            GroundCover { strength, .. } => (0. ..=1.).contains(strength),
            Paint { material } => material.map(u16::from).iter().sum::<u16>() == 255,
            Soil {
                depth,
                hardness,
                permeability,
            } => {
                (0. ..=10000.).contains(depth)
                    && (0. ..=1.).contains(hardness)
                    && (0. ..=1.).contains(permeability)
            }
            Protect { value } => (0. ..=1.).contains(value),
            Footpath { depth_m } => self.area.points.len() >= 2 && (0. ..=0.12).contains(depth_m),
            Road {
                elevations,
                grading,
            } => valid_levels(elevations) && grading.is_none_or(RoadGrading::valid),
            River {
                levels,
                depth,
                speed,
            } => {
                valid_levels(levels)
                    && levels.windows(2).all(|v| v[1] <= v[0])
                    && depth.valid(levels.len(), |d| *d > 0. && *d <= 10000.)
                    && speed.valid(levels.len(), |v| (0. ..=1000.).contains(v))
            }
        } {
            Ok(())
        } else {
            Err(invalid("invalid terrain stroke parameters"))
        }
    }
}

/// Quantize with a largest-remainder pass so repeated blends always total 255.
pub fn weights(values: [f32; 4]) -> [u8; 4] {
    let values = values.map(|v| v.max(0.));
    let total = values.iter().sum::<f32>();
    if !(total > 0. && total.is_finite()) {
        return [0, 255, 0, 0];
    }
    let mut f = values.map(|v| v / total * 255.);
    let mut out = f.map(|v| v as u8);
    for v in &mut f {
        *v = v.fract();
    }
    for _ in out.map(u16::from).iter().sum::<u16>()..255 {
        let i = (0..4).max_by(|&a, &b| f[a].total_cmp(&f[b])).unwrap();
        out[i] += 1;
        f[i] = -1.;
    }
    out
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Hit {
    pub weight: f32,
    pub distance: f32,
    pub tangent: [f32; 2],
    pub index: usize,
    pub t: f32,
}
impl Hit {
    pub fn level(&self, v: &[f32]) -> f32 {
        mix(v[self.index], v[self.index + 1], self.t)
    }
}

pub(crate) fn mix(a: f32, b: f32, t: f32) -> f32 {
    if t >= 1. { b } else { a + (b - a) * t }
}

pub(crate) struct Path {
    pub lo: [f32; 2],
    pub hi: [f32; 2],
    points: Vec<[f32; 2]>,
    steps: usize,
    radius: f32,
    core: f32,
}

impl Path {
    pub(crate) fn segments(&self) -> impl Iterator<Item = ([f32; 2], [f32; 2], f32)> + '_ {
        self.points.windows(2).filter_map(|p| {
            let [x, z] = [p[1][0] - p[0][0], p[1][1] - p[0][1]];
            let length = x.hypot(z);
            (length > 0.).then(|| (p[0], [x / length, z / length], length))
        })
    }

    pub fn for_stroke(s: &TerrainStroke) -> Self {
        let mut path = Self::new(&s.area);
        if let TerrainEffect::Road {
            grading: Some(profile),
            ..
        } = s.effect
        {
            path.lo = path.lo.map(|x| x - profile.reach_m);
            path.hi = path.hi.map(|x| x + profile.reach_m);
        }
        path
    }

    /// Additional distance along the tangent of either terminal. A shared
    /// spline knot inside the path must never be treated as a road end.
    pub fn beyond_end(&self, hit: Hit, point: [f32; 2]) -> f32 {
        let tip = if hit.index == 0 && hit.t == 0. {
            self.points[0]
        } else if (hit.index + 1) * self.steps + 1 == self.points.len() && hit.t == 1. {
            *self.points.last().unwrap()
        } else {
            return 0.;
        };
        ((point[0] - tip[0]) * hit.tangent[0] + (point[1] - tip[1]) * hit.tangent[1]).abs()
    }
    pub fn shoulder(&self) -> f32 {
        self.radius * self.core
    }
    pub fn beyond_brush(&self, hit: Hit) -> f32 {
        (hit.distance - self.radius).max(0.)
    }
    pub fn new(p: &BrushPath) -> Self {
        let points: Vec<_> = p.polyline().collect();
        let steps = p.steps();
        let mut lo = [f32::INFINITY; 2];
        let mut hi = [f32::NEG_INFINITY; 2];
        for v in &points {
            for k in 0..2 {
                lo[k] = lo[k].min(v[k] - p.radius);
                hi[k] = hi[k].max(v[k] + p.radius);
            }
        }
        Self {
            points,
            steps,
            lo,
            hi,
            radius: p.radius,
            core: p.core,
        }
    }

    pub fn hit(&self, p: [f32; 2]) -> Option<Hit> {
        self.project(p, 0.)
    }
    /// Include cells straddling a path even if their centre lies just
    /// outside its falloff. The expanded support never increases brush weight.
    pub fn project(&self, [x, z]: [f32; 2], pad: f32) -> Option<Hit> {
        if x < self.lo[0] - pad
            || x > self.hi[0] + pad
            || z < self.lo[1] - pad
            || z > self.hi[1] + pad
        {
            return None;
        }
        let mut hit = Hit {
            weight: 0.,
            distance: 0.,
            tangent: [0.; 2],
            index: 0,
            t: 0.,
        };
        let mut d2 = (self.radius + pad).powi(2);
        if self.points.len() == 1 {
            let [a, b] = self.points[0];
            d2 = (x - a).powi(2) + (z - b).powi(2);
        } else {
            for (i, v) in self.points.windows(2).enumerate() {
                let [[a, b], [c, d]] = [v[0], v[1]];
                let (dx, dz) = (c - a, d - b);
                let l = dx * dx + dz * dz;
                if l == 0. {
                    continue;
                }
                let t = (((x - a) * dx + (z - b) * dz) / l).clamp(0., 1.);
                let r = (x - a - t * dx).powi(2) + (z - b - t * dz).powi(2);
                if r < d2 {
                    d2 = r;
                    hit.index = i / self.steps;
                    hit.t = ((i % self.steps) as f32 + t) / self.steps as f32;
                    hit.tangent = [dx / l.sqrt(), dz / l.sqrt()];
                }
            }
        }
        if d2 >= (self.radius + pad).powi(2) {
            return None;
        }
        hit.distance = d2.sqrt();
        let u = if d2 >= self.radius * self.radius {
            0.
        } else if self.core >= 1. {
            1.
        } else {
            ((1. - hit.distance / self.radius) / (1. - self.core)).min(1.)
        };
        hit.weight = u * u * (3. - 2. * u);
        Some(hit)
    }
}
