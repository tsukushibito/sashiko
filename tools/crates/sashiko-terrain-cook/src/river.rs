use super::*;
use edit::{Path, mix};
use sashiko_terrain::{HydrologyMap, TerrainChangeSet};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiverSettings {
    /// Hydrology cell width in terrain intervals.
    pub stride: u16,
    /// None keeps authored rivers and computes drainage without carving.
    pub min_catchment_m2: Option<f32>,
    pub width_m: f32,
    pub depth_m: f32,
    pub speed_m_s: f32,
}
impl RiverSettings {
    pub(crate) fn validate(&self, g: TerrainGrid) -> io::Result<()> {
        if self.stride == 0
            || !g.spec().tile_cells.is_multiple_of(self.stride)
            || self
                .min_catchment_m2
                .is_some_and(|v| !(v > 0. && v.is_finite()))
            || !(self.width_m >= g.spacing()
                && self.width_m <= g.spacing() * 128.
                && self.depth_m > 0.
                && self.depth_m <= 100.
                && (0. ..=100.).contains(&self.speed_m_s))
        {
            return Err(invalid("invalid river geometry or drainage spacing"));
        }
        Ok(())
    }
}

#[derive(Default, Clone, Copy)]
struct Channel {
    influence: f32,
    bed: f32,
    water: f32,
    flow: [f32; 2],
}

pub(crate) fn route(
    doc: &TerrainDocument,
    terrain: &TerrainSnapshot,
    prior: Option<&TerrainSnapshot>,
) -> io::Result<(TerrainSnapshot, Option<Arc<HydrologyMap>>)> {
    let Some(r) = doc.rivers else {
        return Ok((terrain.clone(), None));
    };
    let drainage = HydrologyMap::build(terrain, r.stride).map_err(invalid)?;
    let Some(threshold) = r.min_catchment_m2 else {
        return Ok((terrain.clone(), Some(Arc::new(drainage))));
    };
    let g = terrain.grid();
    let [w, d] = g.dimensions();
    let mut channels = vec![Channel::default(); w * d];
    let overrides: Vec<_> = doc
        .layers
        .iter()
        .filter(|l| l.enabled && l.opacity > 0.)
        .flat_map(|l| {
            l.strokes.iter().filter_map(move |s| {
                let protect = match s.effect {
                    TerrainEffect::River { .. } | TerrainEffect::Road { .. } => 1.,
                    TerrainEffect::Protect { value } => value,
                    _ => return None,
                };
                Some((Path::new(&s.area), protect, l.mask.as_ref().map(Path::new)))
            })
        })
        .collect();
    let mut work = 0u64;
    for &i in drainage.order() {
        let c = drainage.cells()[i as usize];
        let Some(next) = c.downstream else {
            continue;
        };
        if c.catchment_m2 < threshold || c.basin.is_some() || c.river_depth > 0. {
            continue;
        }
        let target = drainage.cells()[next as usize];
        let scale = (c.catchment_m2 / threshold).sqrt().sqrt().min(2.5);
        let radius = r.width_m * 0.5 * scale;
        let [a, b] = drainage.center(i as usize);
        let [e, f] = drainage.center(next as usize);
        let (vx, vz) = (e - a, f - b);
        let l2 = vx * vx + vz * vz;
        let [x0, z0] = g
            .lattice([a.min(e) - radius, b.min(f) - radius])
            .map(|v| v.floor() as usize);
        let [x1, z1] = g
            .lattice([a.max(e) + radius, b.max(f) + radius])
            .map(|v| v.ceil() as usize);
        work += ((x1 - x0 + 1) * (z1 - z0 + 1)) as u64;
        if work > 100_000_000 {
            return Err(invalid("river carving exceeds resident work budget"));
        }
        let depth = r.depth_m * scale.sqrt();
        let speed = r.speed_m_s * (0.45 + c.slope.sqrt()).min(2.);
        for z in z0..=z1.min(d - 1) {
            for x in x0..=x1.min(w - 1) {
                let [px, pz] = g.world([x, z]);
                let t = (((px - a) * vx + (pz - b) * vz) / l2).clamp(0., 1.);
                let dist2 = (px - a - t * vx).powi(2) + (pz - b - t * vz).powi(2);
                let influence = 1. - dist2 / (radius * radius);
                let ch = &mut channels[z * w + x];
                if influence <= ch.influence {
                    continue;
                }
                let water = mix(c.elevation, target.spill_m.min(c.elevation), t) - depth * 0.15;
                *ch = Channel {
                    influence,
                    water,
                    bed: water - depth * influence,
                    flow: [vx, vz].map(|v| v * speed / l2.sqrt()),
                };
            }
        }
    }
    let mut tiles = Vec::with_capacity(g.tile_count());
    for (i, id) in g.tiles().enumerate() {
        let tile = TerrainTile::sample(g, id, |p| {
            let mut s = terrain.vertex(p);
            let q = channels[p[1] * w + p[0]];
            if q.influence <= 0. || s.river_depth > 0. {
                return s;
            }
            let pos = g.world(p);
            let mut protected = false;
            for (brush, value, mask) in &overrides {
                if brush.hit(pos).is_some() && mask.as_ref().is_none_or(|m| m.hit(pos).is_some()) {
                    protected = *value > 0.;
                }
            }
            if protected {
                return s;
            }
            let bank = (q.influence * 2.4).min(1.);
            s.elevation = mix(s.elevation, s.elevation.min(q.bed), bank);
            s.river_depth = (q.water - s.elevation).clamp(0., r.depth_m * 2.) * bank;
            if s.river_depth > 0. {
                s.flow = q.flow;
                s.material = weights(std::array::from_fn(|k| {
                    mix(s.material[k] as f32, [44., 15., 0., 196.][k], bank)
                }));
            }
            s
        })
        .map_err(invalid)?;
        let prev = prior
            .and_then(|p| p.tile(id))
            .filter(|t| t.as_ref() == &tile);
        tiles.push(if let Some(t) = prev {
            t.clone()
        } else if &tile == terrain.tiles()[i].as_ref() {
            terrain.tiles()[i].clone()
        } else {
            Arc::new(tile)
        });
    }
    let surface = TerrainSnapshot::from_tiles(g, terrain.generation(), tiles).map_err(invalid)?;
    let map = HydrologyMap::build(&surface, r.stride).map_err(invalid)?;
    Ok((surface, Some(Arc::new(map))))
}

pub(crate) fn invalidate(
    changes: &mut TerrainChangeSet,
    g: TerrainGrid,
    a: Option<&HydrologyMap>,
    b: Option<&HydrologyMap>,
) {
    let (Some(a), Some(b)) = (a, b) else {
        if a.is_some() || b.is_some() {
            changes.drainage = g.tiles().collect();
        }
        return;
    };
    if a.grid() != g || a.stride() != b.stride() {
        changes.drainage = g.tiles().collect();
        return;
    }
    let w = b.dimensions()[0];
    let n = g.cells() / b.stride() as usize;
    let mut dirty = vec![false; g.tile_count()];
    for id in &changes.drainage {
        dirty[g.tile_index(*id).unwrap()] = true;
    }
    for (i, (old, new)) in a.cells().iter().zip(b.cells()).enumerate() {
        if old != new {
            let id = [(i % w / n) as u16, (i / w / n) as u16];
            dirty[g.tile_index(id).unwrap()] = true;
        }
    }
    changes.drainage = g
        .tiles()
        .zip(dirty)
        .filter_map(|(id, flag)| flag.then_some(id))
        .collect();
}
