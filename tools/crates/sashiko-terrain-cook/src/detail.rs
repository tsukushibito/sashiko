//! Optional, metre-scale surface for walking and editing. The serialized
//! recipe and the drainage solver keep their original resolution.
use super::*;
use edit::{Hit, Path, mix};
use geology::noise;
use sashiko_terrain::{DetailLevel, DetailSite, GroundRelief, TerrainDetail};

struct Layer<'a> {
    opacity: f32,
    mask: Option<Path>,
    strokes: Vec<(Path, &'a TerrainStroke)>,
}

#[derive(Copy, Clone, Default)]
struct Track {
    height: f32,
    compaction: f32,
    protection: f32,
}
impl Track {
    fn blend(self, other: Self, t: f32) -> Self {
        Self {
            height: mix(self.height, other.height, t),
            compaction: mix(self.compaction, other.compaction, t),
            protection: mix(self.protection, other.protection, t),
        }
    }
}

// Shape two wheel paths with a shallow berm and patchy compressed fines.
// Narrow roads shrink the wheel spacing and the depth together.
fn wheels(hit: Hit, radius: f32, [broad, grain]: [f32; 2]) -> Track {
    let half = sashiko_terrain::GroundTrack::wheel_offset(radius);
    let width = (half * 0.28).max(0.04);
    let d = (hit.distance - half - 0.035 * broad).abs() / width;
    let profile = |d: f32| (1. - d * d).max(0.).powi(2);
    let groove = profile(d / 1.33);
    let rim = profile((d - 1.32) / 0.73);
    Track {
        height: ((-0.043 - 0.009 * broad) * groove + 0.010 * rim + 0.008 * grain)
            * (half / 0.55).min(1.),
        compaction: groove,
        protection: 0.,
    }
}

// A monotone Hermite segment rounds a hollow without creating new extrema
// at either end or washing a sharp edit across the coarse sample.
fn hermite([a, b, c, d]: [f32; 4], t: f32) -> f32 {
    let slope = |u: f32, v: f32| if u * v > 0. { 2. * u * v / (u + v) } else { 0. };
    let (u, v) = (slope(b - a, c - b), slope(c - b, d - c));
    mix(b, c, t * t * (3. - 2. * t)) + t * (1. - t) * ((1. - t) * u - t * v)
}

fn smooth_base(src: &TerrainSnapshot, site: DetailSite) -> (f32, bool) {
    let [x, z] = site.cell;
    let [u, v] = site.fraction;
    let [w, h] = src.grid().dimensions();
    let mut bank = false;
    let rows = std::array::from_fn(|j| {
        let row = std::array::from_fn(|i| {
            let at = [
                (x + i).saturating_sub(1).min(w - 1),
                (z + j).saturating_sub(1).min(h - 1),
            ];
            let q = src.vertex(at);
            bank |= q.river_depth > 0.;
            q.elevation
        });
        hermite(row, u)
    });
    (hermite(rows, v), bank)
}

impl TerrainCook {
    /// Reconstruct sub-cell relief directly from the composited source. No
    /// information from the camera, the active tile set or a prior run enters
    /// the result. Use `TerrainDetail::changes_from` when publishing an edit.
    pub fn detail(&self, triangle_limit: usize) -> io::Result<TerrainDetail> {
        self.document().refine(
            self.surface(),
            self.hydrology().map(Arc::as_ref),
            triangle_limit,
        )
    }
}
impl TerrainDocument {
    pub fn refine(
        &self,
        src: &TerrainSnapshot,
        drainage: Option<&sashiko_terrain::HydrologyMap>,
        triangle_limit: usize,
    ) -> io::Result<TerrainDetail> {
        self.refine_after(src, drainage, triangle_limit, None)
    }
    pub(super) fn refine_after(
        &self,
        src: &TerrainSnapshot,
        drainage: Option<&sashiko_terrain::HydrologyMap>,
        triangle_limit: usize,
        reuse: Option<(&TerrainDetail, Vec<bool>)>,
    ) -> io::Result<TerrainDetail> {
        use TerrainEffect::*;
        if self.recipe.grid != src.grid() {
            return Err(invalid("incompatible terrain surface"));
        }
        let g = src.grid();
        let seed = self.recipe.seed;
        let layers: Vec<_> = self
            .layers
            .iter()
            .filter(|l| l.enabled && l.opacity > 0.)
            .map(|l| Layer {
                opacity: l.opacity,
                mask: l.mask.as_ref().map(Path::new),
                strokes: l
                    .strokes
                    .iter()
                    .filter(|s| {
                        !matches!(s.effect, GroundCover { .. } | Paint { .. } | Soil { .. })
                    })
                    .map(|s| (Path::new(&s.area), s))
                    .collect(),
            })
            .collect();
        let refine = |[x, z]: [usize; 2]| {
            let wet = [[x, z], [x + 1, z], [x, z + 1], [x + 1, z + 1]]
                .map(|p| src.vertex(p).river_depth > 0.);
            // Keep short waves, river gravel, and the collision bed on
            // matching detailed faces even in a completely submerged cell.
            if wet.contains(&true)
                && (wet.contains(&false)
                    || self
                        .scene
                        .stream
                        .is_some_and(|r| r.margin(g.world([x, z])) >= -g.spacing()))
            {
                return DetailLevel::Eighth;
            }
            let center = g.world([x, z]).map(|v| v + 0.5 * g.spacing());
            let pad = g.spacing() * std::f32::consts::FRAC_1_SQRT_2;
            let mut resolution = DetailLevel::Base;
            for l in &layers {
                if l.mask
                    .as_ref()
                    .is_some_and(|m| m.project(center, pad).is_none())
                {
                    continue;
                }
                for (path, s) in &l.strokes {
                    if matches!(s.effect, Road { .. } | Lower { .. } | Footpath { .. })
                        && path.project(center, pad).is_some()
                    {
                        // A broad tread can share the graded road mesh if it
                        // spans four intervals and each feathered edge spans
                        // one. Keep narrow trails and waterlines fine.
                        let step = g.spacing() * 0.25;
                        let fine_tread = matches!(s.effect, Footpath { .. })
                            && (s.area.radius < 2. * step
                                || s.area.radius * (1. - s.area.core) < step);
                        if matches!(s.effect, Lower { .. }) || fine_tread {
                            return DetailLevel::Eighth;
                        }
                        resolution = DetailLevel::Quarter;
                    }
                }
            }
            resolution
        };
        let sample = |site: DetailSite| {
            let p = site.world;
            let [x, z] = p;
            // Only copy an original vertex. Interpolation here would change
            // bits along shared edges, in turn changing contacts and pools.
            if let Some((old, dirty)) = &reuse
                && !dirty[site.cell[1] * g.dimensions()[0] + site.cell[0]]
                && let Some((tile, faces)) = old.cell(site.cell)
                && let Some(i) = faces.iter().flatten().map(|&i| i as usize).find(|&i| {
                    let v = tile.vertices()[i];
                    v.x() == x && v.z() == z
                })
            {
                return GroundRelief {
                    elevation: tile.vertices()[i].y(),
                    compaction: tile.compaction()[i],
                };
            }
            let (base, bank) = smooth_base(src, site);
            let broad = noise(seed, x * 0.86 + z * 0.37, z * 0.72 - x * 0.26);
            let grain = noise(seed ^ 31, x * 5.2 - z * 1.7, z * 4.6 + x * 2.3);
            let mut state = Track {
                height: if bank {
                    0.025 * broad + 0.037 * grain
                } else {
                    0.
                },
                ..Default::default()
            };
            for layer in &layers {
                let t = layer.opacity
                    * layer
                        .mask
                        .as_ref()
                        .map_or(1., |m| m.hit(p).map_or(0., |h| h.weight));
                if t == 0. {
                    continue;
                }
                let before = state;
                for (path, s) in &layer.strokes {
                    let Some(hit) = path.hit(p) else { continue };
                    let w = hit.weight * (1. - state.protection);
                    let next = match s.effect {
                        Protect { value } => {
                            state.protection = mix(state.protection, value, hit.weight);
                            continue;
                        }
                        Road {
                            grading: Some(g), ..
                        } if !g.wheel_ruts => Track::default(),
                        Road { .. } => wheels(hit, s.area.radius, [broad, grain]),
                        Footpath { depth_m } => {
                            let across = (hit.distance / s.area.radius).clamp(0., 1.);
                            let pressed =
                                (1. - across * across * 0.7 + 0.17 * grain + 0.13 * broad)
                                    .clamp(0., 1.);
                            Track {
                                height: -depth_m * pressed * (0.97 + 0.20 * grain),
                                compaction: pressed,
                                ..state
                            }
                        }
                        River { .. } => Track {
                            height: (0.028 * broad + 0.042 * grain)
                                * (hit.distance / s.area.radius).min(1.),
                            ..Default::default()
                        },
                        Lower { .. } => Track {
                            height: state.height + 0.012 * grain,
                            ..state
                        },
                        Raise { metres } => state.blend(Track::default(), (metres / 0.08).min(1.)),
                        Restore | Flatten { .. } | Smooth => Track::default(),
                        GroundCover { .. } | Paint { .. } | Soil { .. } => unreachable!(),
                    };
                    state = state.blend(
                        Track {
                            protection: state.protection,
                            ..next
                        },
                        w,
                    );
                }
                state = before.blend(state, t);
            }
            // Drainage owns the surface at each solver centre. Ease out
            // towards those anchors instead of punching isolated spikes.
            let mut elevation = base + state.height;
            if let Some(map) = drainage
                && let Some(i) = map.index(p)
            {
                let [a, b] = map.center(i);
                let radius = (g.spacing() * 0.55).min(map.cell_width() * 0.4);
                let t = ((a - x).hypot(b - z) / radius).min(1.);
                if t < 1. {
                    elevation = mix(src.height(p).unwrap(), elevation, t * t * (3. - 2. * t));
                }
            }
            GroundRelief {
                elevation,
                compaction: state.compaction.clamp(0., 1.),
            }
        };
        if let Some((previous, dirty)) = &reuse {
            previous
                .resample(src, triangle_limit, dirty, refine, sample)
                .map_err(invalid)
        } else {
            TerrainDetail::sample(src, triangle_limit, refine, sample).map_err(invalid)
        }
    }
}
