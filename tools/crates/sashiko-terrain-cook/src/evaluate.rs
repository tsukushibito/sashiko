use super::*;
use edit::{Hit, Path, mix};
use sashiko_terrain::HydrologyMap;
use sashiko_terrain::TerrainChangeSet;

/// Keeps the expensive immutable input separate from the composited surface.
/// Clones share all unchanged tiles, including those held by older readers.
#[derive(Clone, Debug)]
pub struct TerrainCook {
    document: Arc<TerrainDocument>,
    source: TerrainSnapshot,
    report: ErosionReport,
    layers: TerrainSnapshot,
    drainage: Option<Arc<HydrologyMap>>,
    surface: TerrainSnapshot,
}

pub struct TerrainUpdate {
    pub cooked: TerrainCook,
    pub changes: TerrainChangeSet,
    pub recomputed: Vec<TileId>,
}

impl TerrainCook {
    pub fn new(document: TerrainDocument) -> io::Result<Self> {
        document.check_layers()?;
        let (source, report) = document.recipe.generate_with_report()?;
        let layers = compose(
            &source,
            &source,
            &document,
            1,
            &vec![true; source.grid().tile_count()],
        )?;
        let (surface, drainage) = river::route(&document, &layers, None)?;
        Ok(Self {
            document: Arc::new(document),
            source,
            report,
            layers,
            drainage,
            surface,
        })
    }
    pub fn document(&self) -> &TerrainDocument {
        &self.document
    }
    pub fn surface(&self) -> &TerrainSnapshot {
        &self.surface
    }
    pub fn source(&self) -> &TerrainSnapshot {
        &self.source
    }
    pub fn erosion(&self) -> ErosionReport {
        self.report
    }
    pub fn hydrology(&self) -> Option<&Arc<HydrologyMap>> {
        self.drainage.as_ref()
    }
    pub fn apply(&self, operations: &[TerrainOperation]) -> io::Result<TerrainUpdate> {
        self.update(self.document.apply(operations)?)
    }
    pub fn update(&self, document: TerrainDocument) -> io::Result<TerrainUpdate> {
        document.check_layers()?;
        let g = document.recipe.grid;
        let same = self.document.recipe == document.recipe;
        let (source, report, dirty) = if same {
            (
                self.source.clone(),
                self.report,
                affected(&self.document, &document),
            )
        } else {
            let (s, r) = document.recipe.generate_with_report()?;
            (s, r, vec![true; g.tile_count()])
        };
        let generation = self
            .surface
            .generation()
            .checked_add(1)
            .ok_or_else(|| invalid("terrain generation exhausted"))?;
        let layers = compose(
            &source,
            if same { &self.layers } else { &source },
            &document,
            generation,
            &dirty,
        )?;
        let (surface, drainage) = river::route(&document, &layers, Some(&self.surface))?;
        let mut changes = TerrainChangeSet::between(&self.surface, &surface);
        river::invalidate(
            &mut changes,
            g,
            self.drainage.as_deref(),
            drainage.as_deref(),
        );
        Ok(TerrainUpdate {
            changes,
            recomputed: g
                .tiles()
                .zip(dirty)
                .filter_map(|(id, changed)| changed.then_some(id))
                .collect(),
            cooked: Self {
                document: Arc::new(document),
                source,
                report,
                layers,
                drainage,
                surface,
            },
        })
    }
}

fn halo(doc: &TerrainDocument) -> usize {
    doc.layers
        .iter()
        .filter(|l| l.enabled && l.opacity > 0.)
        .flat_map(|l| &l.strokes)
        .filter(|s| matches!(s.effect, TerrainEffect::Smooth))
        .count()
}

fn affected(old: &TerrainDocument, new: &TerrainDocument) -> Vec<bool> {
    let g = new.recipe.grid;
    let mut dirty = vec![false; g.tile_count()];
    // A smooth stroke reads its immediate neighbours. Conservatively include
    // the entire chain in both the old and the new order, also on undo.
    let radius = halo(old).max(halo(new));
    let mut mark = |s: &TerrainStroke| {
        let area = Region::around(g, &Path::new(&s.area)).expand(g, radius);
        for (id, flag) in g.tiles().zip(&mut dirty) {
            *flag |= area.intersect(Region::tile(g, id)).is_some();
        }
    };
    for index in 0..old.layers.len().max(new.layers.len()) {
        let (a, b) = (old.layers.get(index), new.layers.get(index));
        if let (Some(l), Some(r)) = (a, b)
            && l.id == r.id
            && l.enabled == r.enabled
            && l.opacity == r.opacity
            && l.mask == r.mask
        {
            for i in 0..l.strokes.len().max(r.strokes.len()) {
                let (p, q) = (l.strokes.get(i), r.strokes.get(i));
                if p != q {
                    for s in p.into_iter().chain(q) {
                        mark(s);
                    }
                }
            }
        } else {
            for s in a.into_iter().chain(b).flat_map(|l| &l.strokes) {
                mark(s);
            }
        }
    }
    dirty
}

#[derive(Clone, Copy)]
struct Region {
    lo: [usize; 2],
    hi: [usize; 2],
}
impl Region {
    fn tile(g: TerrainGrid, id: TileId) -> Self {
        let lo = g.tile_origin(id);
        Self {
            lo,
            hi: lo.map(|i| i + g.cells()),
        }
    }
    fn around(g: TerrainGrid, path: &Path) -> Self {
        let lo = g
            .lattice(path.lo)
            .map(|v| (v.floor() as usize).saturating_sub(1));
        let hi = g
            .lattice(path.hi)
            .map(|v| (v.ceil() as usize).saturating_add(1));
        Self { lo, hi }
    }
    fn expand(&self, g: TerrainGrid, n: usize) -> Self {
        Self {
            lo: self.lo.map(|v| v.saturating_sub(n)),
            hi: std::array::from_fn(|k| self.hi[k].saturating_add(n).min(g.dimensions()[k] - 1)),
        }
    }
    fn intersect(&self, other: Self) -> Option<Self> {
        let lo = std::array::from_fn(|k| self.lo[k].max(other.lo[k]));
        let hi = std::array::from_fn(|k| self.hi[k].min(other.hi[k]));
        (lo[0] <= hi[0] && lo[1] <= hi[1]).then_some(Self { lo, hi })
    }
    fn points(&self) -> impl Iterator<Item = [usize; 2]> {
        let [x0, z0] = self.lo;
        let [x1, z1] = self.hi;
        (z0..=z1).flat_map(move |z| (x0..=x1).map(move |x| [x, z]))
    }
    fn index(&self, [x, z]: [usize; 2]) -> usize {
        (z - self.lo[1]) * (self.hi[0] - self.lo[0] + 1) + x - self.lo[0]
    }
}

struct Prepared<'a> {
    mask: Option<Path>,
    opacity: f32,
    strokes: Vec<(Region, Path, &'a TerrainEffect)>,
}

fn compose(
    source: &TerrainSnapshot,
    prior: &TerrainSnapshot,
    doc: &TerrainDocument,
    generation: u64,
    dirty: &[bool],
) -> io::Result<TerrainSnapshot> {
    let g = source.grid();
    let layers: Vec<_> = doc
        .layers
        .iter()
        .filter(|l| l.enabled && l.opacity > 0. && !l.strokes.is_empty())
        .map(|l| Prepared {
            mask: l.mask.as_ref().map(Path::new),
            opacity: l.opacity,
            strokes: l
                .strokes
                .iter()
                .map(|s| {
                    let path = Path::new(&s.area);
                    (Region::around(g, &path), path, &s.effect)
                })
                .collect(),
        })
        .collect();
    let pad = halo(doc);
    let mut tiles = prior.tiles().to_vec();
    for (i, id) in g.tiles().enumerate() {
        if !dirty[i] {
            continue;
        }
        let window = Region::tile(g, id).expand(g, pad);
        let active = layers.iter().any(|l| {
            l.strokes
                .iter()
                .any(|(r, ..)| r.intersect(window).is_some())
        });
        if !active {
            tiles[i] = source.tiles()[i].clone();
            continue;
        }
        let mut raster = Raster::new(source, window);
        for l in &layers {
            raster.apply(l);
        }
        let tile =
            TerrainTile::sample(g, id, |p| raster.data[window.index(p)].sample).map_err(invalid)?;
        if &tile != tiles[i].as_ref() {
            tiles[i] = Arc::new(tile);
        }
    }
    TerrainSnapshot::from_tiles(g, generation, tiles).map_err(invalid)
}

#[derive(Clone, Copy)]
struct Pixel {
    sample: TerrainSample,
    protection: f32,
}

fn modify(s: &mut TerrainSample, effect: &TerrainEffect, hit: &Hit) {
    use TerrainEffect::*;
    match effect {
        Raise { metres } => s.elevation += metres,
        Lower { metres } => s.elevation -= metres,
        Flatten { elevation } => s.elevation = *elevation,
        GroundCover { style, .. } => {
            s.cover = [0; 5];
            if let Some(k) = style {
                s.cover[*k as usize] = 255;
            }
        }
        Paint { material } => {
            s.material = *material;
            s.cover = [0; 5];
        }
        Soil {
            depth,
            hardness,
            permeability,
        } => {
            s.soil_depth = *depth;
            s.hardness = *hardness;
            s.permeability = *permeability;
        }
        Road { elevations } => {
            s.elevation = hit.level(elevations);
            s.cover = [0; 5];
            s.material = [0, 211, 0, 44];
            s.permeability = 0.12;
            s.river_depth = 0.;
            s.flow = [0.; 2];
        }
        River {
            levels,
            depth,
            speed,
        } => {
            s.elevation = hit.level(levels) - depth;
            s.cover = [0; 5];
            s.material = [30, 20, 0, 205];
            s.river_depth = *depth;
            s.flow = hit.tangent.map(|v| v * speed);
        }
        Smooth | Protect { .. } | Restore => unreachable!(),
    }
}

fn blend_sample(a: TerrainSample, b: TerrainSample, t: f32) -> TerrainSample {
    if t <= 0. || a == b {
        return a;
    }
    if t >= 1. {
        return b;
    }
    let f = |a, b| mix(a, b, t);
    TerrainSample {
        elevation: f(a.elevation, b.elevation),
        soil_depth: f(a.soil_depth, b.soil_depth),
        hardness: f(a.hardness, b.hardness),
        permeability: f(a.permeability, b.permeability),
        // Quantize cumulative weights to keep the total <= 255.
        cover: {
            let mut sum = 0.;
            std::array::from_fn(|i| {
                let prev: f32 = sum;
                sum += f(a.cover[i] as f32, b.cover[i] as f32);
                (sum.round() - prev.round()) as u8
            })
        },
        material: if a.material == b.material {
            a.material
        } else {
            weights(std::array::from_fn(|i| {
                f(a.material[i] as f32, b.material[i] as f32)
            }))
        },
        river_depth: f(a.river_depth, b.river_depth),
        flow: std::array::from_fn(|i| f(a.flow[i], b.flow[i])),
    }
}
struct Raster<'a> {
    base: &'a TerrainSnapshot,
    region: Region,
    data: Vec<Pixel>,
    before: Vec<Pixel>,
    heights: Vec<f32>,
}

impl<'a> Raster<'a> {
    fn new(base: &'a TerrainSnapshot, region: Region) -> Self {
        let data = region
            .points()
            .map(|p| Pixel {
                sample: base.vertex(p),
                protection: 0.,
            })
            .collect();
        Self {
            base,
            region,
            data,
            before: Vec::new(),
            heights: Vec::new(),
        }
    }
    fn apply(&mut self, l: &Prepared<'_>) {
        let r = self.region;
        if !l.strokes.iter().any(|(a, ..)| a.intersect(r).is_some()) {
            return;
        }
        let blend = l.opacity < 1. || l.mask.is_some();
        if blend {
            self.before.clone_from(&self.data);
        }
        let g = self.base.grid();
        for (area, path, effect) in &l.strokes {
            let Some(edit) = r.intersect(*area) else {
                continue;
            };
            if matches!(effect, TerrainEffect::Smooth) {
                self.heights.clear();
                self.heights
                    .extend(self.data.iter().map(|c| c.sample.elevation));
            }
            for p in edit.points() {
                let Some(hit) = path.hit(g.world(p)) else {
                    continue;
                };
                let cell = &mut self.data[r.index(p)];
                if let TerrainEffect::Protect { value } = effect {
                    cell.protection = mix(cell.protection, *value, hit.weight);
                    continue;
                }
                let weight = hit.weight
                    * (1. - cell.protection)
                    * match effect {
                        TerrainEffect::GroundCover { strength, .. } => *strength,
                        _ => 1.,
                    };
                if weight == 0. {
                    continue;
                }
                let mut next = cell.sample;
                match effect {
                    TerrainEffect::Restore => next = self.base.vertex(p),
                    TerrainEffect::Smooth => {
                        let [x, z] = p;
                        let q = [
                            [x.saturating_sub(1).max(r.lo[0]), z],
                            [(x + 1).min(r.hi[0]), z],
                            [x, z.saturating_sub(1).max(r.lo[1])],
                            [x, (z + 1).min(r.hi[1])],
                        ];
                        next.elevation =
                            q.map(|v| self.heights[r.index(v)]).iter().sum::<f32>() * 0.25;
                    }
                    _ => modify(&mut next, effect, &hit),
                }
                cell.sample = blend_sample(cell.sample, next, weight);
                if let TerrainEffect::River { levels, depth, .. } = effect {
                    // The banks meet the same water surface as the centreline.
                    // Interpolating depth alone would put water up the banks.
                    cell.sample.river_depth =
                        (hit.level(levels) - cell.sample.elevation).clamp(0., *depth);
                    if cell.sample.river_depth == 0. {
                        cell.sample.flow = [0.; 2];
                    }
                }
            }
        }
        if blend {
            for p in r.points() {
                let t = l.opacity
                    * l.mask
                        .as_ref()
                        .map_or(1., |m| m.hit(g.world(p)).map_or(0., |h| h.weight));
                let i = r.index(p);
                let a = self.before[i];
                let b = &mut self.data[i];
                b.sample = blend_sample(a.sample, b.sample, t);
                b.protection = mix(a.protection, b.protection, t);
            }
        }
    }
}
