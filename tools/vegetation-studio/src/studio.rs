//! The document may advance while a slow preview is being built. Only the
//! newest request can replace the last successful (and exportable) snapshot.
use super::{Result, texture::Maps};
use sashiko_vegetation::{Design, TreeSkeleton, VegetationAsset, build_asset, grow_with_cancel};
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
};

pub struct Preview {
    pub design: Design,
    pub tree: TreeSkeleton,
    pub asset: VegetationAsset,
    pub maps: Arc<Maps>,
}

impl Preview {
    fn prepare(
        design: Design,
        materials: &Path,
        cached: &mut Option<(String, Arc<Maps>)>,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self> {
        let tree = grow_with_cancel(&design, &cancelled)?;
        let key = &design.species.material;
        if cached.as_ref().is_none_or(|(k, _)| k != key) {
            *cached = Some((key.clone(), Arc::new(Maps::load(materials, key)?)));
        }
        if cancelled() {
            return Err(sashiko_vegetation::Error::Cancelled.into());
        }
        let asset = build_asset(&tree)?;
        Ok(Self {
            design,
            tree,
            asset,
            maps: cached.as_ref().unwrap().1.clone(),
        })
    }
}

#[derive(Default)]
struct History {
    past: VecDeque<Design>,
    future: Vec<Design>,
}

impl History {
    fn checkpoint(&mut self, previous: Design) {
        if self.past.len() == 64 {
            self.past.pop_front();
        }
        self.past.push_back(previous);
        self.future.clear();
    }
}

type Completed = (u64, std::result::Result<Arc<Preview>, String>);

struct Worker {
    generation: Arc<AtomicU64>,
    requests: Option<mpsc::Sender<(u64, Design)>>,
    results: mpsc::Receiver<Completed>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Worker {
    fn new(materials: PathBuf, initial: &Preview) -> Result<Self> {
        let mut cache = Some((initial.asset.material.clone(), initial.maps.clone()));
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
                    let result = Preview::prepare(d, &materials, &mut cache, stale);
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

    fn submit(&self, d: Design) -> Result<()> {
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
    pub document: Design,
    pub preview: Arc<Preview>,
    pub reference: Arc<Preview>,
    pub busy: bool,
    history: History,
    worker: Worker,
}

impl Studio {
    pub fn new(document: Design, materials: PathBuf) -> Result<Self> {
        let preview = Arc::new(Preview::prepare(document, &materials, &mut None, || false)?);
        Self::start(preview, materials)
    }

    fn start(preview: Arc<Preview>, materials: PathBuf) -> Result<Self> {
        let document = preview.design.clone();
        let worker = Worker::new(materials, &preview)?;
        Ok(Self {
            document,
            reference: preview.clone(),
            preview,
            worker,
            history: History::default(),
            busy: false,
        })
    }

    pub fn change(&mut self, next: Design, continue_gesture: bool) -> Result<bool> {
        next.validate()?;
        if self.document == next {
            return Ok(false);
        }
        self.worker.submit(next.clone())?;
        let previous = std::mem::replace(&mut self.document, next);
        if !continue_gesture {
            self.history.checkpoint(previous);
        }
        self.busy = true;
        Ok(true)
    }

    pub fn step(&mut self, redo: bool) -> Result<()> {
        let next = if redo {
            self.history.future.pop()
        } else {
            self.history.past.pop_back()
        };
        if let Some(next) = next {
            self.worker.submit(next.clone())?;
            let last = std::mem::replace(&mut self.document, next);
            if redo {
                self.history.past.push_back(last);
            } else {
                self.history.future.push(last);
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
        let design = &self.current()?.design;
        let bytes = serde_json::to_vec_pretty(design)?;
        fs::create_dir_all(folder)?;
        let temp = folder.join(format!("design-{}.json.tmp", std::process::id()));
        fs::write(&temp, bytes)?;
        fs::rename(temp, folder.join("design.json"))?;
        Ok(())
    }

    pub fn export(&self, folder: &Path) -> Result<()> {
        let p = self.current()?;
        crate::export::gltf(&folder.join("gltf"), &p.design, &p.asset, &p.maps)
    }

    pub fn current(&self) -> Result<&Arc<Preview>> {
        if self.busy || self.document != self.preview.design {
            return Err("最新の生成結果がありません".into());
        }
        Ok(&self.preview)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // UI state tests run on hosts without the Git LFS originals or a GPU.
    pub(crate) fn fixture() -> Result<Studio> {
        let image = || crate::texture::Image::build(4, |_, _| [255; 4]);
        let maps = Arc::new(Maps {
            bark: image(),
            twigs: image(),
            detail: crate::texture::Image::build(2, |_, _| [128, 128, 255, 0]),
            normal: image(),
            orm: image(),
        });
        let initial = crate::read_design("sugi")?;
        let mut cache = Some((initial.species.material.clone(), maps));
        let preview = Preview::prepare(initial, Path::new(""), &mut cache, || false)?;
        Studio::start(Arc::new(preview), PathBuf::new())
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
    fn drags_coalesce_stale_previews_and_failures_keep_the_last_valid_tree() -> Result<()> {
        let mut s = fixture()?;
        let initial = s.document.clone();
        for age in 4..16 {
            let mut d = initial.clone();
            d.growth.age = age;
            s.change(d, age > 4)?;
        }
        assert!(s.current().is_err());
        settle(&mut s)?;
        assert_eq!(s.current()?.tree.config().age, 15);
        s.step(false)?;
        assert_eq!(s.document, initial);
        s.step(true)?;
        settle(&mut s)?;
        let last = s.current()?.clone();
        let mut broken = s.document.clone();
        broken.growth.max_segments = 1;
        s.change(broken, false)?;
        assert!(settle(&mut s).is_err());
        assert!(s.current().is_err());
        assert!(Arc::ptr_eq(&last, &s.preview));
        assert_eq!(s.reference.design, initial);
        Ok(())
    }
}
