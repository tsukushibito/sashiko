//! The document may advance while a slow preview is being built. Only the
//! newest request can replace the last successful (and exportable) snapshot.
use super::{
    Document, Result,
    texture::{Maps, herb::HerbMaps},
};
use sashiko_authoring::EditHistory;
use sashiko_vegetation_cook::{
    Mesh,
    cook::{Canopy, CookedTree, TreeSource, cook_tree},
    cooked::woodland::{branch::Library, volume::Volumes},
    herb::{self, HerbAsset, HerbSkeleton},
    tree::{Segment, TreeAsset, TreeBuilder, TreeSkeleton, pine, woodland},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
};

mod imported;
use imported::Imported;

pub enum Preview {
    Pine(Box<PinePreview>),
    Grass(Box<crate::grass::Reference>),
    Tree(Box<TreePreview>),
    Herb(Box<HerbPreview>),
    Imported(Box<Imported>),
}

pub struct PinePreview {
    pub design: pine::Design,
    pub model: pine::Model,
    pub maps: Arc<crate::texture::pine::Bank>,
}
pub struct TreePreview {
    pub design: Document,
    pub tree: Skeleton,
    pub asset: TreeAsset,
    pub canopy: Canopy,
    pub lobes: Option<Volumes>,
    pub maps: Arc<Maps>,
}
pub enum Skeleton {
    Simulated(TreeSkeleton),
    Woodland(Vec<Segment>, woodland::Specimen),
}
impl Skeleton {
    pub fn specimen(&self) -> Option<&woodland::Specimen> {
        match self {
            Self::Simulated(_) => None,
            Self::Woodland(_, s) => Some(s),
        }
    }
    pub fn segments(&self) -> &[Segment] {
        match self {
            Self::Simulated(t) => t.segments(),
            Self::Woodland(s, _) => s,
        }
    }
    pub fn axes(&self) -> impl Iterator<Item = (sashiko_vegetation_cook::Vec3, &Segment)> {
        let segments = self.segments();
        segments.iter().map(|s| {
            (
                s.parent
                    .map_or(sashiko_vegetation_cook::Vec3::ZERO, |i| segments[i].tip),
                s,
            )
        })
    }
}
impl TreePreview {
    pub fn shoot_span(&self) -> f32 {
        match &self.design {
            Document::Tree(d) => d.species.leaf_span_m,
            Document::Woodland(d) => d.shoot_span(),
            _ => unreachable!(),
        }
    }
}
pub struct HerbPreview {
    pub plant: HerbSkeleton,
    pub asset: HerbAsset,
    pub maps: HerbMaps,
}

// Frame a shoot from its local growth axis before expansion. The
// archive and the editable tree share these forms, not a species label.
fn shoot_span(library: &Library) -> f32 {
    library
        .branches
        .iter()
        .flat_map(|b| &b.levels[0].vertices)
        .map(|v| v.position.y())
        .fold(0.01, f32::max)
}

impl Preview {
    pub fn matches(&self, doc: &Document) -> bool {
        match (self, doc) {
            (Self::Pine(p), Document::Pine(d)) => &p.design == d,
            (Self::Grass(g), Document::Grass(d)) => &g.design == d.as_ref(),
            (Self::Tree(t), _) => &t.design == doc,
            (Self::Herb(h), Document::Herb(d)) => h.plant.design() == d,
            _ => false,
        }
    }
    pub fn height(&self) -> f32 {
        match self {
            Self::Pine(p) => p.model.height(),
            Self::Grass(g) => g.mesh.height,
            Self::Tree(t) => t.asset.height,
            Self::Herb(h) => h.asset.height,
            Self::Imported(t) => t
                .woodland
                .as_ref()
                .map_or_else(|| t.model.canopy.height(), |w| w.height),
        }
    }
    pub fn woodland_foliage(&self) -> Option<(&Mesh, f32)> {
        match self {
            Self::Tree(t) => {
                let library = &t.tree.specimen()?.library;
                Some((&t.asset.lods[0].foliage, shoot_span(library)))
            }
            Self::Imported(t) => {
                let span = t.woodland.as_ref()?.shoot_span;
                Some((&t.model.parts[1].levels[0], span))
            }
            _ => None,
        }
    }
    pub fn canopy(&self) -> Option<&Canopy> {
        match self {
            Self::Tree(p) => Some(&p.canopy),
            Self::Imported(p) => Some(&p.model.canopy),
            Self::Herb(_) | Self::Grass(_) | Self::Pine(_) => None,
        }
    }

    /// Only an editable specimen owns the original. Imported woodland
    /// snapshots have the same game levels but no editing controls.
    pub fn lobes(&self) -> Option<&Volumes> {
        match self {
            Self::Tree(t) => t.lobes.as_ref(),
            Self::Imported(t) => t.woodland.as_ref().map(|w| &w.lobes),
            _ => None,
        }
    }

    pub fn tree(&self) -> Option<&TreePreview> {
        if let Self::Tree(t) = self {
            Some(t)
        } else {
            None
        }
    }
}

#[derive(Default)]
struct PreviewCache {
    woodland: Option<(woodland::Species, Arc<Maps>)>,
    pine: Option<Arc<crate::texture::pine::Bank>>,
    grass: crate::grass::Cache,
    builder: TreeBuilder,
    maps: Option<(String, Arc<Maps>)>,
}

impl PreviewCache {
    fn prepare(
        &mut self,
        design: Document,
        materials: &Path,
        cancelled: impl Fn() -> bool,
    ) -> Result<Preview> {
        let (tree, asset, maps) = match &design {
            Document::Woodland(d) => {
                let model = woodland::grow(d, &cancelled)?;
                let maps = match &self.woodland {
                    Some((key, maps)) if *key == d.species => maps.clone(),
                    _ => {
                        let maps = Arc::new(Maps::woodland(d.species));
                        self.woodland = Some((d.species, maps.clone()));
                        maps
                    }
                };
                (
                    Skeleton::Woodland(model.skeleton, model.specimen),
                    model.asset,
                    maps,
                )
            }
            Document::Pine(design) => {
                let model = pine::generate(design, cancelled)?;
                if self.pine.is_none() {
                    self.pine = Some(Arc::new(crate::texture::pine::Bank::load(materials, true)?));
                }
                let maps = self.pine.as_ref().unwrap().clone();
                return Ok(Preview::Pine(Box::new(PinePreview {
                    design: design.clone(),
                    model,
                    maps,
                })));
            }
            Document::Grass(g) => {
                return Ok(Preview::Grass(Box::new(
                    self.grass.build(g, materials, cancelled)?,
                )));
            }
            Document::Herb(d) => {
                let plant = herb::grow(d)?;
                let asset = herb::build_asset(&plant)?;
                if cancelled() {
                    return Err(sashiko_vegetation_cook::Error::Cancelled.into());
                }
                let maps = HerbMaps::bake(&[&asset]);
                return Ok(Preview::Herb(Box::new(HerbPreview { plant, asset, maps })));
            }
            Document::Tree(design) => {
                let (tree, asset) = self.builder.build(design, &cancelled)?;
                if cancelled() {
                    return Err(sashiko_vegetation_cook::Error::Cancelled.into());
                }
                let key = &design.species.material;
                let maps = match &self.maps {
                    Some((name, maps)) if name == key => maps.clone(),
                    _ => {
                        let maps = Arc::new(Maps::load(materials, key)?);
                        self.maps = Some((key.clone(), maps.clone()));
                        maps
                    }
                };
                (Skeleton::Simulated(tree), asset, maps)
            }
        };
        if cancelled() {
            return Err(sashiko_vegetation_cook::Error::Cancelled.into());
        }
        let canopy = cook_tree(TreeSource::Generated(&asset, maps.surfaces()))?.canopy;
        let lobes = if let Some(specimen) = tree.specimen() {
            let l = &asset.lods[2];
            Some(sashiko_vegetation_cook::cooked::woodland::volume::build(
                &canopy,
                &l.wood,
                &l.foliage,
                specimen.library.shoot_count(),
            )?)
        } else {
            None
        };
        Ok(Preview::Tree(Box::new(TreePreview {
            canopy,
            lobes,
            design,
            tree,
            asset,
            maps,
        })))
    }
}

type Completed = (u64, std::result::Result<Arc<Preview>, String>);

struct Worker {
    generation: Arc<AtomicU64>,
    requests: Option<mpsc::Sender<(u64, Document)>>,
    results: mpsc::Receiver<Completed>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Worker {
    fn new(materials: PathBuf, mut cache: PreviewCache) -> Result<Self> {
        let generation = Arc::new(AtomicU64::new(0));
        let newest = generation.clone();
        let (tx, rx) = mpsc::channel();
        let (completed, results) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("vegetation".into())
            .spawn(move || {
                while let Ok(first) = rx.recv() {
                    let (id, d) = rx.try_iter().last().unwrap_or(first);
                    let stale = || newest.load(Ordering::Relaxed) != id;
                    let result = cache.prepare(d, &materials, stale);
                    if !stale()
                        && completed
                            .send((id, result.map(Arc::new).map_err(|e| e.to_string())))
                            .is_err()
                    {
                        break;
                    }
                }
            })?;
        Ok(Self {
            generation,
            requests: Some(tx),
            results,
            handle: Some(handle),
        })
    }

    fn submit(&self, d: Document) -> Result<()> {
        let id = self
            .generation
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1);
        self.requests
            .as_ref()
            .unwrap()
            .send((id, d))
            .map_err(|_| "preview worker stopped".into())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.requests.take();
        if let Some(worker) = self.handle.take() {
            let _ = worker.join();
        }
    }
}

pub struct Studio {
    pub preview: Arc<Preview>,
    pub reference: Arc<Preview>,
    pub busy: bool,
    history: EditHistory<Document>,
    worker: Worker,
}

impl Studio {
    pub fn new(document: Document, materials: PathBuf) -> Result<Self> {
        Self::start(document, materials, PreviewCache::default())
    }

    fn start(document: Document, materials: PathBuf, mut cache: PreviewCache) -> Result<Self> {
        let preview = Arc::new(cache.prepare(document.clone(), &materials, || false)?);
        let worker = Worker::new(materials, cache)?;
        Ok(Self {
            reference: preview.clone(),
            preview,
            worker,
            // One current document and up to 64 undo steps.
            history: EditHistory::new(document, 65.try_into().unwrap()),
            busy: false,
        })
    }

    /// A is a read-only snapshot. Loading or dropping another .tree never
    /// changes the editable B document or the undo stack.
    pub fn reference_tree(&mut self, path: &Path) -> Result<()> {
        self.reference = Arc::new(Preview::Imported(Box::new(Imported::read(path)?)));
        Ok(())
    }

    pub fn document(&self) -> &Document {
        self.history.current()
    }

    pub fn change(&mut self, next: Document, continue_gesture: bool) -> Result<bool> {
        next.validate()?;
        if self.document() == &next {
            return Ok(false);
        }
        self.worker.submit(next.clone())?;
        if continue_gesture {
            self.history.amend(next);
        } else {
            self.history.push(next);
        }
        self.busy = true;
        Ok(true)
    }

    /// Undo must never cross from one project asset into a different save target.
    pub fn reset_history(&mut self) {
        self.history = EditHistory::new(self.document().clone(), 65.try_into().unwrap());
    }

    pub fn step(&mut self, redo: bool) -> Result<()> {
        let moved = if redo {
            self.history.redo()
        } else {
            self.history.undo()
        };
        if moved {
            if let Err(e) = self.worker.submit(self.document().clone()) {
                if redo {
                    self.history.undo();
                } else {
                    self.history.redo();
                }
                return Err(e);
            }
            self.busy = true;
        }
        Ok(())
    }

    pub fn poll(&mut self) -> Result<bool> {
        while self.busy {
            match self.worker.results.try_recv() {
                Ok((id, result)) => {
                    if id == self.worker.generation.load(Ordering::Relaxed) {
                        self.busy = false;
                        self.preview = result?;
                        return Ok(true);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.busy = false;
                    return Err("preview worker stopped".into());
                }
            }
        }
        Ok(false)
    }

    /// Save only an editable, successfully generated design. Rename within the
    /// same directory so a failed write keeps the previous document intact.
    pub fn save(&self, folder: &Path) -> Result<()> {
        self.current()?;
        let design = self.document();
        let bytes = serde_json::to_vec_pretty(design)?;
        fs::create_dir_all(folder)?;
        let temp = folder.join(format!("design-{}.json.tmp", std::process::id()));
        fs::write(&temp, bytes)?;
        fs::rename(temp, folder.join("design.json"))?;
        Ok(())
    }

    pub fn export(&self, folder: &Path) -> Result<()> {
        let p = self.current()?;
        let out = folder.join("gltf");
        match p.as_ref() {
            Preview::Pine(p) => crate::export::pine(&out, &p.design, &p.model, &p.maps),
            Preview::Grass(g) => g.export(&out),
            Preview::Imported(_) => Err("imported reference is read only".into()),
            Preview::Tree(t) => {
                crate::export::gltf(&out, &t.design, &t.asset, &t.maps, t.tree.specimen())
            }
            Preview::Herb(h) => crate::export::herb_gltf(&out, h.plant.design(), &h.asset, &h.maps),
        }
    }

    pub fn current(&self) -> Result<&Arc<Preview>> {
        if self.busy || !self.preview.matches(self.document()) {
            return Err("最新の生成結果がありません".into());
        }
        Ok(&self.preview)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use sashiko_vegetation_cook::tree::Design;

    // UI state tests run on hosts without the Git LFS originals or a GPU.
    pub(crate) fn grass_fixture(d: sashiko_vegetation_cook::grass::GrassDesign) -> Result<Studio> {
        let cache = PreviewCache {
            grass: crate::grass::Cache::fixture(&d),
            ..Default::default()
        };
        Studio::start(Document::Grass(Box::new(d)), PathBuf::new(), cache)
    }

    pub(crate) fn fixture() -> Result<Studio> {
        let image = || crate::texture::Image::build(4, |_, _| [255; 4]);
        let maps = Arc::new(Maps {
            woodland: false,
            bark: image(),
            twigs: image(),
            detail: crate::texture::Image::build(2, |_, _| [128, 128, 255, 0]),
            normal: image(),
            orm: image(),
        });
        let initial = crate::Document::Tree(Box::new(Design::preset("sugi")?));
        let Document::Tree(t) = &initial else {
            unreachable!()
        };
        let cache = PreviewCache {
            maps: Some((t.species.material.clone(), maps)),
            ..Default::default()
        };
        Studio::start(initial, PathBuf::new(), cache)
    }

    use std::time::{Duration, Instant};

    pub(crate) fn settle(studio: &mut Studio) -> Result<()> {
        let start = Instant::now();
        while !studio.poll()? {
            assert!(start.elapsed() < Duration::from_secs(30));
            thread::yield_now();
        }
        Ok(())
    }

    #[test]
    fn lighting_edit_reuses_the_initial_workers_geometry_and_maps() -> Result<()> {
        let mut s = fixture()?;
        let original = s.reference.clone();
        let original = original.tree().unwrap();
        let Document::Tree(mut d) = s.document().clone() else {
            unreachable!()
        };
        d.species.leaf_normals = sashiko_vegetation_cook::tree::LeafNormals::Face;
        assert!(s.change(Document::Tree(d.clone()), false)?);
        settle(&mut s)?;
        let next = s.current()?.tree().unwrap();
        let Skeleton::Simulated(growth) = &next.tree else {
            unreachable!()
        };
        assert_eq!(growth.species(), &d.species);
        assert!(std::ptr::eq(original.tree.segments(), next.tree.segments()));
        assert!(Arc::ptr_eq(
            &original.asset.lods[0].wood,
            &next.asset.lods[0].wood
        ));
        assert!(Arc::ptr_eq(&original.maps, &next.maps));
        assert_ne!(original.asset.lods[0].foliage, next.asset.lods[0].foliage);
        s.step(false)?;
        settle(&mut s)?;
        assert_eq!(s.current()?.tree().unwrap().asset, original.asset);
        Ok(())
    }

    #[test]
    fn drags_coalesce_stale_previews_and_failures_keep_the_last_valid_tree() -> Result<()> {
        let mut s = fixture()?;
        let initial = s.document().clone();
        for age in 4..16 {
            let Document::Tree(mut d) = initial.clone() else {
                unreachable!()
            };
            d.growth.age = age;
            s.change(Document::Tree(d), age > 4)?;
        }
        assert!(s.current().is_err());
        settle(&mut s)?;
        let Skeleton::Simulated(growth) = &s.current()?.tree().unwrap().tree else {
            unreachable!()
        };
        assert_eq!(growth.config().age, 15);
        s.step(false)?;
        assert_eq!(s.document(), &initial);
        s.step(true)?;
        settle(&mut s)?;
        let last = s.current()?.clone();
        let mut broken = s.document().clone();
        let Document::Tree(t) = &mut broken else {
            unreachable!()
        };
        t.growth.max_segments = 1;
        s.change(broken, false)?;
        assert!(settle(&mut s).is_err());
        assert!(s.current().is_err());
        assert!(Arc::ptr_eq(&last, &s.preview));
        assert!(s.reference.matches(&initial));
        Ok(())
    }
}
