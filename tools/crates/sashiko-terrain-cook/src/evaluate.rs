use super::*;
use edit::{Hit, Path, mix};
use sashiko_terrain::HydrologyMap;
use sashiko_terrain::{PoolNetwork, TerrainChangeSet, TerrainDetail};
use std::sync::OnceLock;
mod strata;

pub const FACE_BUDGET: usize = 1_600_000;
#[derive(Debug, Clone)]
pub struct PreparedTerrain {
    pub detail: TerrainDetail,
    pub pools: Option<Arc<PoolNetwork>>,
}
#[derive(Debug)]
struct Preparation {
    data: PreparedTerrain,
    plan: Option<sashiko_terrain::DrainagePlan>,
}
type Cached = Arc<OnceLock<Preparation>>;

/// Keeps the expensive immutable input separate from the composited surface.
/// Clones share all unchanged tiles, including those held by older readers.
#[derive(Clone, Debug)]
pub struct TerrainCook {
    prepared: Cached,
    document: Arc<TerrainDocument>,
    source: TerrainSnapshot,
    history: bedrock::History,
    bedrock: Option<sashiko_terrain::BedrockMap>,
    rocks: Option<Arc<sashiko_terrain::RockField>>,
    report: ErosionReport,
    layers: TerrainSnapshot,
    drainage: Option<Arc<HydrologyMap>>,
    surface: TerrainSnapshot,
}

pub struct TerrainUpdate {
    pub placement_work: granite::PlacementWork,
    pub cooked: TerrainCook,
    pub changes: TerrainChangeSet,
    pub recomputed: Vec<TileId>,
}

impl TerrainCook {
    pub fn new(document: TerrainDocument) -> io::Result<Self> {
        Self::neighbour(document, None)
    }

    /// Build an independent cook for another region, sharing compatible
    /// immutable prototypes and mineral maps, never the neighbouring bed.
    pub fn neighbour(document: TerrainDocument, previous: Option<&Self>) -> io::Result<Self> {
        document.check_layers()?;
        let (source, report, history) = document
            .recipe
            .generate_tracked(document.bedrock.as_ref())?;
        let layers = document.compose(&source)?;
        let (surface, drainage) = document.channels(&layers)?;
        let mut cook = Self {
            prepared: Default::default(),
            document: Arc::new(document),
            source,
            history,
            bedrock: None,
            rocks: None,
            report,
            layers,
            drainage,
            surface,
        };
        cook.rebuild_strata(None, &mut TerrainChangeSet::default(), &[])?;
        cook.rocks = granite::prepare(&cook, previous, None, &mut Default::default())?;
        Ok(cook)
    }
    /// Share the exact preflight result between the editor, CLI and publisher.
    pub fn prepared(&self) -> io::Result<&PreparedTerrain> {
        self.prepare_detail(None)
    }
    /// Use a live predecessor for a local edit, without linking generations
    /// together. The cached result has the same budget and checks as a bake.
    pub fn prepared_after(&self, previous: &Self) -> io::Result<&PreparedTerrain> {
        self.prepare_detail(Some(previous))
    }
    /// Adopt a validated bed for the exact same authored document and
    /// samples. Rebind the snapshot to the new generation (including undo).
    pub fn reuse_bed(&self, saved: &Self) -> bool {
        let Some(prev) = saved.prepared.get() else {
            return false;
        };
        if self.prepared.get().is_some()
            || self.document != saved.document
            || self.surface.tiles() != saved.surface.tiles()
        {
            return false;
        }
        let Ok(detail) = prev.data.detail.with_materials(&self.surface) else {
            return false;
        };
        self.prepared
            .set(Preparation {
                data: PreparedTerrain {
                    detail,
                    pools: prev.data.pools.clone(),
                },
                plan: prev.plan.clone(),
            })
            .is_ok()
    }
    /// Run independent preparation once, only when this edit needs a new
    /// drainage network. Cached, paint-only and offline loads stay serial.
    pub fn prepare_edit<T>(
        &self,
        previous: &Self,
        work: impl FnOnce(&TerrainDetail, &HydrologyMap, &sashiko_terrain::WaterSheet) -> T,
    ) -> io::Result<Option<T>> {
        self.prepare_inner(Some(previous), Some(work))
    }

    fn prepare_detail(&self, previous: Option<&Self>) -> io::Result<&PreparedTerrain> {
        self.prepare_inner(
            previous,
            None::<fn(&TerrainDetail, &HydrologyMap, &sashiko_terrain::WaterSheet)>,
        )?;
        Ok(&self.prepared.get().unwrap().data)
    }
    fn prepare_inner<T>(
        &self,
        previous: Option<&Self>,
        work: Option<impl FnOnce(&TerrainDetail, &HydrologyMap, &sashiko_terrain::WaterSheet) -> T>,
    ) -> io::Result<Option<T>> {
        let mut staged = None;
        if self.prepared.get().is_none() {
            let reuse = previous.and_then(|old| {
                let detail = &old.prepared.get()?.data.detail;
                (old.document.recipe == self.document.recipe
                    && old.document.rivers == self.document.rivers)
                    .then(|| (detail, relief_changes(old, self)))
            });
            let detail = self.document.refine_after(
                &self.surface,
                self.drainage.as_deref(),
                FACE_BUDGET,
                reuse,
            )?;
            // The same triangle validity contract as PreparedStaticMesh.
            // Reject degenerate faces before a CLI writer can advance the case.
            for id in self.surface.grid().tiles() {
                let t = detail
                    .tile(id)
                    .ok_or_else(|| invalid("missing collision page"))?;
                if t.triangles().is_empty()
                    || t.triangles().iter().any(|face| {
                        let [a, b, c] = face.map(|k| t.vertices()[k as usize]);
                        let n = (b - a).cross(c - a).length();
                        !(n.is_finite() && n > 0.)
                    })
                {
                    return Err(invalid("invalid terrain collision face"));
                }
            }
            let (pools, plan) = match (self.hydrology(), previous) {
                (Some(map), Some(old)) => {
                    let plan = old.prepared.get().and_then(|p| p.plan.as_ref());
                    let (pools, plan) = if let Some(work) = work {
                        let (pools, plan, extra) = detail
                            .drainage_while(map.clone(), plan, |river| work(&detail, map, river))
                            .map_err(invalid)?;
                        staged = Some(extra);
                        (pools, plan)
                    } else {
                        detail.drainage_after(map.clone(), plan).map_err(invalid)?
                    };
                    (Some(Arc::new(pools)), Some(plan))
                }
                (Some(map), None) => (
                    Some(Arc::new(detail.drainage(map.clone()).map_err(invalid)?)),
                    None,
                ),
                (None, _) => (None, None),
            };
            let _ = self.prepared.set(Preparation {
                data: PreparedTerrain { detail, pools },
                plan,
            });
        }
        Ok(staged)
    }
    pub fn checked_changes(
        &self,
        old: &Self,
        changes: TerrainChangeSet,
    ) -> io::Result<TerrainChangeSet> {
        let mut delta = self
            .prepared()?
            .detail
            .changes_from(&old.prepared()?.detail);
        delta.drainage = changes.drainage;
        delta.bedrock = changes.bedrock;
        delta.rocks = changes.rocks;
        Ok(delta)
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
    pub fn bedrock(&self) -> Option<&sashiko_terrain::BedrockMap> {
        self.bedrock.as_ref()
    }
    pub fn rocks(&self) -> Option<&Arc<sashiko_terrain::RockField>> {
        self.rocks.as_ref()
    }
    pub fn hydrology(&self) -> Option<&Arc<HydrologyMap>> {
        self.drainage.as_ref()
    }
    pub fn apply(&self, operations: &[TerrainOperation]) -> io::Result<TerrainUpdate> {
        let update = self.update(self.document.apply(operations)?)?;
        // Check the final transforms against the final bed, even when the
        // batch also edits a road. Existing authored overhangs remain intact.
        granite::check_pins(self, &update.cooked, operations)?;
        Ok(update)
    }
    pub fn update(&self, document: TerrainDocument) -> io::Result<TerrainUpdate> {
        document.check_layers()?;
        let g = document.recipe.grid;
        let same = self.document.recipe == document.recipe
            && self
                .document
                .bedrock
                .as_ref()
                .and_then(BedrockSettings::relief_key)
                == document
                    .bedrock
                    .as_ref()
                    .and_then(BedrockSettings::relief_key)
            && self.history.is_some() == document.bedrock.is_some();
        let (source, report, history, dirty) = if same {
            (
                self.source.clone(),
                self.report,
                self.history.clone(),
                affected(&self.document, &document),
            )
        } else {
            let (s, r, h) = document
                .recipe
                .generate_tracked(document.bedrock.as_ref())?;
            (s, r, h, all_tiles(g))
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
        let paint_only = same
            && document.rivers == self.document.rivers
            && physical_layers(&document).eq(physical_layers(&self.document));
        let (surface, drainage) = if paint_only {
            // A generated channel changes elevations and mineral weights, but
            // never cover. Overlay just the changed lanes on the carved bed.
            let mut tiles = self.surface.tiles().to_vec();
            let mut minerals = false;
            for (i, id) in g.tiles().enumerate().filter(|(i, _)| dirty[*i].is_some()) {
                let a = self.layers.tiles()[i].samples();
                let b = layers.tiles()[i].samples();
                if a == b {
                    continue;
                }
                if a.iter().zip(b).any(|(a, b)| a.material != b.material) {
                    minerals = true;
                    break;
                }
                tiles[i] = Arc::new(
                    TerrainTile::sample(g, id, |p| {
                        let mut q = self.surface.vertex(p);
                        q.cover = layers.vertex(p).cover;
                        q
                    })
                    .map_err(invalid)?,
                );
            }
            let next = if minerals {
                river::route(&document, &layers, Some(&self.surface))?.0
            } else {
                TerrainSnapshot::from_tiles(g, generation, tiles).map_err(invalid)?
            };
            (next, self.drainage.clone())
        } else {
            river::route(&document, &layers, Some(&self.surface))?
        };
        let prepared = Cached::default();
        if paint_only && let Some(prev) = self.prepared.get() {
            let detail = prev.data.detail.with_materials(&surface).map_err(invalid)?;
            let _ = prepared.set(Preparation {
                data: PreparedTerrain {
                    detail,
                    pools: prev.data.pools.clone(),
                },
                plan: prev.plan.clone(),
            });
        }
        let mut changes = TerrainChangeSet::between(&self.surface, &surface);
        river::invalidate(
            &mut changes,
            g,
            self.drainage.as_deref(),
            drainage.as_deref(),
        );
        let mut cooked = Self {
            prepared,
            document: Arc::new(document),
            source,
            history,
            bedrock: None,
            rocks: None,
            report,
            layers,
            drainage,
            surface,
        };
        cooked.rebuild_strata(Some(self), &mut changes, &dirty)?;
        let mut placement_work = granite::PlacementWork::default();
        cooked.rocks = granite::prepare(&cooked, Some(self), Some(&changes), &mut placement_work)?;
        changes.rocks = sashiko_terrain::RockChanges::between(
            g,
            self.rocks.as_deref(),
            cooked.rocks.as_deref(),
        );
        Ok(TerrainUpdate {
            placement_work,
            changes,
            recomputed: g
                .tiles()
                .zip(dirty)
                .filter_map(|(id, changed)| changed.map(|_| id))
                .collect(),
            cooked,
        })
    }
}

// Include masks, protection and sub-cell paths, even if no lattice point was hit.
fn physical_layers(
    doc: &TerrainDocument,
) -> impl Iterator<Item = (f32, Option<&BrushPath>, Vec<&TerrainStroke>)> {
    doc.layers
        .iter()
        .filter(|l| l.enabled && l.opacity > 0.)
        .filter_map(|l| {
            let strokes: Vec<_> = l
                .strokes
                .iter()
                .filter(|s| {
                    !matches!(
                        s.effect,
                        TerrainEffect::Paint { .. } | TerrainEffect::GroundCover { .. }
                    )
                })
                .collect();
            (!strokes.is_empty()).then_some((l.opacity, l.mask.as_ref(), strokes))
        })
}
fn halo(doc: &TerrainDocument) -> usize {
    doc.layers
        .iter()
        .filter(|l| l.enabled && l.opacity > 0.)
        .flat_map(|l| &l.strokes)
        .filter(|s| matches!(s.effect, TerrainEffect::Smooth))
        .count()
}

fn all_tiles(g: TerrainGrid) -> Vec<Option<Region>> {
    g.tiles().map(|id| Some(Region::tile(g, id))).collect()
}
fn affected(old: &TerrainDocument, new: &TerrainDocument) -> Vec<Option<Region>> {
    let g = new.recipe.grid;
    if old.palette != new.palette {
        return all_tiles(g);
    }
    let mut dirty: Vec<Option<Region>> = vec![None; g.tile_count()];
    // A smooth stroke reads its immediate neighbours. Conservatively include
    // the entire chain in both the old and the new order, also on undo.
    let radius = halo(old).max(halo(new));
    changed_strokes(old, new, |s| {
        let area = Region::around(g, &Path::for_stroke(s)).expand(g, radius);
        for (id, target) in g.tiles().zip(&mut dirty) {
            if let Some(part) = area.intersect(Region::tile(g, id)) {
                *target = Some(target.map_or(part, |r| Region {
                    lo: std::array::from_fn(|k| part.lo[k].min(r.lo[k])),
                    hi: std::array::from_fn(|k| part.hi[k].max(r.hi[k])),
                }));
            }
        }
    });
    dirty
}

// A physical stroke can miss every lattice vertex and still change a rut.
// Conversely an edited catchment can move a channel outside the stroke.
// Mark both supports. Include Hermite's -1..=2 stencil, the padded cell
// selection for refinement and corners shared with a finer neighbour.
fn relief_changes(old: &TerrainCook, new: &TerrainCook) -> Vec<bool> {
    let g = new.surface.grid();
    let [w, h] = g.dimensions();
    let mut dirty = vec![false; w * h];
    let mut mark = |area: Region| {
        let area = area.expand(g, 3);
        for j in area.lo[1]..=area.hi[1] {
            dirty[j * w + area.lo[0]..=j * w + area.hi[0]].fill(true);
        }
    };
    changed_strokes(&old.document, &new.document, |s| {
        mark(Region::around(g, &Path::for_stroke(s)));
    });
    for (id, (before, after)) in g
        .tiles()
        .zip(old.surface.tiles().iter().zip(new.surface.tiles()))
    {
        if Arc::ptr_eq(before, after) {
            continue;
        }
        let [x, z] = g.tile_origin(id);
        let side = g.cells() + 1;
        for (i, (p, q)) in before.samples().iter().zip(after.samples()).enumerate() {
            if p.elevation != q.elevation || p.river_depth != q.river_depth {
                let at = [x + i % side, z + i / side];
                mark(Region { lo: at, hi: at });
            }
        }
    }
    dirty
}

fn changed_strokes(
    old: &TerrainDocument,
    new: &TerrainDocument,
    mut mark: impl FnMut(&TerrainStroke),
) {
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

fn prepare_layers(doc: &TerrainDocument) -> Vec<Prepared<'_>> {
    let g = doc.recipe.grid;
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
                    let path = Path::for_stroke(s);
                    (Region::around(g, &path), path, &s.effect)
                })
                .collect(),
        })
        .collect();
    layers
}

impl TerrainCook {
    /// Inspect protection at the nearest sample using the same masks as the brush.
    pub fn protection(&self, p: [f32; 2]) -> Option<f32> {
        let grid = self.source().grid();
        self.surface().query(p)?;
        let at = grid.lattice(p).map(|v| v.round() as usize);
        let mut raster = Raster::new(
            self.source(),
            Region { lo: at, hi: at },
            &self.document().palette,
        );
        for layer in prepare_layers(self.document()) {
            raster.apply(&layer);
        }
        Some(raster.data[0].protection)
    }
}

fn compose(
    source: &TerrainSnapshot,
    prior: &TerrainSnapshot,
    doc: &TerrainDocument,
    generation: u64,
    dirty: &[Option<Region>],
) -> io::Result<TerrainSnapshot> {
    let g = source.grid();
    let layers = prepare_layers(doc);
    let pad = halo(doc);
    let mut tiles = prior.tiles().to_vec();
    for (i, id) in g.tiles().enumerate() {
        let Some(changed) = dirty[i] else {
            continue;
        };
        // Recompose only the affected output, with a separate input halo
        // for every smooth operation. Outside it retain the prior composite.
        let window = changed.expand(g, pad);
        let active = layers.iter().any(|l| {
            l.strokes
                .iter()
                .any(|(r, ..)| r.intersect(window).is_some())
        });
        if !active && changed.lo == g.tile_origin(id) && changed.hi == Region::tile(g, id).hi {
            tiles[i] = source.tiles()[i].clone();
            continue;
        }
        let mut raster = Raster::new(source, window, &doc.palette);
        for l in &layers {
            raster.apply(l);
        }
        let tile = TerrainTile::sample(g, id, |p| {
            if (0..2).all(|k| (changed.lo[k]..=changed.hi[k]).contains(&p[k])) {
                raster.data[window.index(p)].sample
            } else {
                prior.vertex(p)
            }
        })
        .map_err(invalid)?;
        if &tile != tiles[i].as_ref() {
            tiles[i] = Arc::new(tile);
        }
    }
    TerrainSnapshot::from_tiles(g, generation, tiles).map_err(invalid)
}

#[derive(Clone, Copy)]
struct Pixel {
    sample: TerrainSample,
    graded_m: f32,
    protection: f32,
    road: f32,
    bank: f32,
}

fn modify(
    s: &mut TerrainSample,
    effect: &TerrainEffect,
    hit: &Hit,
    palette: &sashiko_terrain::GroundPalette,
) {
    use TerrainEffect::*;
    match effect {
        Raise { metres } => s.elevation += metres,
        Lower { metres } => s.elevation -= metres,
        Flatten { elevation } => s.elevation = *elevation,
        GroundCover { style, .. } => {
            s.cover = [0; 5];
            if let Some(k) = style {
                s.cover[palette
                    .iter()
                    .position(|m| m.id == *k)
                    .expect("validated material id")] = 255;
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
        // The narrow depression and loss of live cover both use the
        // compacted fine mesh. Do not stamp a whole drainage cell.
        Footpath { .. } => {}
        Road { elevations, .. } => {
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
            let depth = depth.at(hit);
            let speed = speed.at(hit);
            s.elevation = hit.level(levels) - depth;
            s.cover = [0; 5];
            s.material = [30, 20, 0, 205];
            s.river_depth = depth;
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
    palette: &'a sashiko_terrain::GroundPalette,
    base: &'a TerrainSnapshot,
    region: Region,
    data: Vec<Pixel>,
    before: Vec<Pixel>,
    heights: Vec<f32>,
}

impl<'a> Raster<'a> {
    fn new(
        base: &'a TerrainSnapshot,
        region: Region,
        palette: &'a sashiko_terrain::GroundPalette,
    ) -> Self {
        let data = region
            .points()
            .map(|p| Pixel {
                sample: base.vertex(p),
                graded_m: 0.,
                protection: 0.,
                road: 0.,
                bank: 0.,
            })
            .collect();
        Self {
            base,
            palette,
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
                if let TerrainEffect::Road {
                    elevations,
                    grading: Some(profile),
                } = effect
                    && !(profile.authored_crossings && self.data[r.index(p)].bank > 0.)
                {
                    let point = g.world(p);
                    if let Some(hit) = path.project(point, profile.reach_m) {
                        let cell = &mut self.data[r.index(p)];
                        // Water and previously reserved corridors take priority,
                        // including the part beyond the visible carriageway.
                        if cell.protection < 1.
                            && cell.sample.river_depth <= 0.
                            && cell.bank <= 0.
                            && (hit.weight > 0. || cell.road <= 0.)
                        {
                            let next =
                                profile.apply(cell.sample, path, hit, point, hit.level(elevations));
                            let opacity = 1. - cell.protection;
                            let previous_height = cell.sample.elevation;
                            cell.sample = blend_sample(cell.sample, next, opacity);
                            cell.graded_m += cell.sample.elevation - previous_height;
                            cell.road = mix(cell.road, 1., hit.weight * opacity);
                        }
                    }
                    continue;
                }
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
                    TerrainEffect::Restore => {
                        cell.graded_m *= 1. - weight;
                        next = self.base.vertex(p);
                    }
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
                    _ => modify(&mut next, effect, &hit, self.palette),
                }
                cell.sample = blend_sample(cell.sample, next, weight);
                if matches!(
                    effect,
                    TerrainEffect::Road { .. }
                        | TerrainEffect::River { .. }
                        | TerrainEffect::Restore
                ) {
                    cell.road = mix(
                        cell.road,
                        f32::from(matches!(effect, TerrainEffect::Road { .. })),
                        weight,
                    );
                    cell.bank = mix(
                        cell.bank,
                        f32::from(matches!(effect, TerrainEffect::River { .. })),
                        weight,
                    );
                }
                if let TerrainEffect::River { levels, depth, .. } = effect {
                    // The banks meet the same water surface as the centreline.
                    // Interpolating depth alone would put water up the banks.
                    cell.sample.river_depth =
                        (hit.level(levels) - cell.sample.elevation).clamp(0., depth.at(&hit));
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
                b.graded_m = mix(a.graded_m, b.graded_m, t);
                b.protection = mix(a.protection, b.protection, t);
                b.road = mix(a.road, b.road, t);
                b.bank = mix(a.bank, b.bank, t);
            }
        }
    }
}

impl TerrainDocument {
    pub fn compose(&self, source: &TerrainSnapshot) -> io::Result<TerrainSnapshot> {
        self.validate()?;
        if source.grid() != self.recipe.grid {
            return Err(invalid("incompatible terrain input"));
        }
        compose(source, source, self, 1, &all_tiles(source.grid()))
    }
    pub fn channels(
        &self,
        layers: &TerrainSnapshot,
    ) -> io::Result<(TerrainSnapshot, Option<Arc<HydrologyMap>>)> {
        self.validate()?;
        if layers.grid() != self.recipe.grid {
            return Err(invalid("incompatible terrain layers"));
        }
        river::route(self, layers, None)
    }
}
