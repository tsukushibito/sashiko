use crate::{Cache, Error, gltf::Source, texture::ImageRecipe};
use sashiko_asset::{BlobRef, Digest};
use serde::Serialize;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::Instant,
};

#[derive(Default, Serialize)]
pub(super) struct Timings {
    pub elapsed_s: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gltf_to_publish_s: Option<f64>,
    pub image_workers: usize,
    pub stages_s: BTreeMap<&'static str, f64>,
    pub conversions: BTreeMap<&'static str, Counts>,
}

#[derive(Default, Serialize)]
pub(super) struct Counts {
    built: usize,
    reused: usize,
}

impl Timings {
    pub fn add(&mut self, stage: &'static str, seconds: f64) {
        *self.stages_s.entry(stage).or_default() += seconds;
    }

    fn merge(&mut self, other: Self) {
        for (name, seconds) in other.stages_s {
            self.add(name, seconds);
        }
        for (name, counts) in other.conversions {
            let total = self.conversions.entry(name).or_default();
            total.built += counts.built;
            total.reused += counts.reused;
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Destination<'a> {
    pub output: &'a Path,
    cache: Option<(&'a Path, Digest)>,
}

impl<'a> Destination<'a> {
    pub fn new(output: &'a Path, cache: Option<&'a Path>) -> Result<Self, Error> {
        let cache = cache
            .map(|path| Cache::converter().map(|digest| (path, digest)))
            .transpose()?;
        Ok(Self { output, cache })
    }

    pub fn worker(self) -> Worker<'a> {
        Worker {
            output: self.output,
            cache: self
                .cache
                .map(|(path, digest)| Cache::with_converter(path, self.output, digest)),
            timings: Timings::default(),
        }
    }
}

pub(super) struct Worker<'a> {
    output: &'a Path,
    cache: Option<Cache<'a>>,
    timings: Timings,
}

impl Worker<'_> {
    fn convert<'a>(
        &mut self,
        stage: &'static str,
        variant: &str,
        inputs: impl FnOnce() -> Result<Cow<'a, [u8]>, Error>,
        convert: impl FnOnce(&mut Timings) -> Result<Vec<u8>, Error>,
    ) -> Result<BlobRef, Error> {
        let start = Instant::now();
        let mut conversion_s = None;
        let build = || {
            let started = Instant::now();
            let bytes = convert(&mut self.timings)?;
            let seconds = started.elapsed().as_secs_f64();
            self.timings.add(stage, seconds);
            conversion_s = Some(seconds);
            Ok(bytes)
        };
        let object = match &mut self.cache {
            Some(cache) => cache.resolve(stage, variant, &inputs()?, build)?.object,
            None => super::object(self.output, &build()?)?,
        };
        self.timings.add(
            "hash_cache_io",
            start.elapsed().as_secs_f64() - conversion_s.unwrap_or_default(),
        );
        let count = self.timings.conversions.entry(stage).or_default();
        if conversion_s.is_some() {
            count.built += 1
        } else {
            count.reused += 1
        }
        Ok(object)
    }

    pub fn mesh(&mut self, src: &Source, index: usize) -> Result<BlobRef, Error> {
        self.convert(
            "local_mesh",
            "",
            || Ok(src.local_mesh_inputs(index)?.into()),
            |_| src.cook_local_mesh(index),
        )
    }

    pub fn material(&mut self, src: &Source, index: usize) -> Result<BlobRef, Error> {
        self.convert(
            "material",
            "",
            || Ok(src.material_inputs(index)?.into()),
            |_| src.cook_material(index),
        )
    }

    pub fn finish(self, timings: &mut Timings) {
        timings.merge(self.timings);
    }
}

type Texture = (usize, ImageRecipe);

pub(super) fn textures(
    src: &Source,
    dest: Destination<'_>,
    workers: usize,
    timings: &mut Timings,
) -> Result<HashMap<Texture, BlobRef>, Error> {
    let keys: BTreeSet<_> = (0..src.len())
        .flat_map(|i| src.images(i).into_iter().flatten())
        .collect();
    let jobs = keys
        .into_iter()
        .map(|key| Ok((key, src.image_inputs(key.0)?)))
        .collect::<Result<Vec<_>, Error>>()?;
    let next = AtomicUsize::new(0);
    let mut images = HashMap::with_capacity(jobs.len());
    timings.image_workers = workers.min(jobs.len());
    thread::scope(|scope| -> Result<(), Error> {
        let mut threads = Vec::new();
        for _ in 0..timings.image_workers {
            threads.push(
                thread::Builder::new().spawn_scoped(scope, || -> Result<_, String> {
                    let mut worker = dest.worker();
                    let mut results = Vec::new();
                    while let Some(&((index, recipe), bytes)) =
                        jobs.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        let result = worker.convert(
                            "image",
                            &recipe.key(),
                            || Ok(bytes.into()),
                            |timings| {
                                recipe.cook_timed(bytes, |name, seconds| timings.add(name, seconds))
                            },
                        );
                        match result {
                            Ok(object) => results.push(((index, recipe), object)),
                            Err(e) => {
                                next.store(jobs.len(), Ordering::Relaxed);
                                return Err(format!("texture {index}: {e}"));
                            }
                        }
                    }
                    Ok((results, worker.timings))
                })?,
            );
        }
        for handle in threads {
            let (results, times) = handle.join().map_err(|_| "scene image worker panicked")??;
            timings.merge(times);
            images.extend(results);
        }
        Ok(())
    })?;
    Ok(images)
}
