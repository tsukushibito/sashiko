use crate::{
    Cache, Error,
    cache::{Details, Recipe},
    gltf::Source,
    texture::{BatchLimits, Codec, Encoder, ImageRecipe},
    timing::{Meter, Seconds},
};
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
    pub image_wall_s: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub serial_cache_s: Option<BTreeMap<&'static str, Seconds>>,
    pub texture_encoder: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_batches: Option<crate::texture::GpuTimings>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<String>,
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
            serial_cache_s: None,
        }
    }
}

pub(super) struct Worker<'a> {
    output: &'a Path,
    cache: Option<Cache<'a>>,
    timings: Timings,
    pub(super) serial_cache_s: Option<BTreeMap<&'static str, Seconds>>,
}

impl Worker<'_> {
    fn convert<'a>(
        &mut self,
        stage: &'static str,
        variant: &str,
        inputs: impl FnOnce() -> Result<Cow<'a, [u8]>, Error>,
        convert: impl FnOnce(&mut Timings, &mut Details) -> Result<Vec<u8>, Error>,
    ) -> Result<Recipe, Error> {
        let start = Instant::now();
        let mut conversion_s = None;
        let build = |details: &mut Details| {
            let started = Instant::now();
            let bytes = convert(&mut self.timings, details)?;
            let seconds = started.elapsed().as_secs_f64();
            self.timings.add(stage, seconds);
            conversion_s = Some(seconds);
            Ok(bytes)
        };
        let recipe = match &mut self.cache {
            Some(cache) => {
                let mut meter = Meter(
                    self.serial_cache_s
                        .as_mut()
                        .map(|s| s.entry(stage).or_default()),
                );
                let inputs = meter.time("prepare_inputs", |_| inputs())?;
                cache
                    .resolve(stage, variant, &inputs, &mut meter, build)?
                    .recipe
            }
            None => {
                let mut details = Details::default();
                let object = super::object(self.output, &build(&mut details)?)?;
                Recipe { object, details }
            }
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
        Ok(recipe)
    }

    pub fn mesh(&mut self, src: &Source, index: usize) -> Result<BlobRef, Error> {
        let recipe = self.convert(
            "local_mesh",
            "",
            || Ok(src.local_mesh_inputs(index)?.into()),
            |_, details| src.cook_local_mesh(index, &mut details.notes),
        )?;
        src.print_mesh_notes(index, &recipe.details.notes);
        Ok(recipe.object)
    }

    pub fn material(
        &mut self,
        src: &Source,
        index: usize,
        images: &[BlobRef],
    ) -> Result<BlobRef, Error> {
        let output = self.output;
        self.convert(
            "material",
            "",
            || Ok(src.material_inputs(index, images)?.into()),
            |_, _| src.cook_material(index, output, images),
        )
        .map(|r| r.object)
    }

    pub fn finish(self, timings: &mut Timings) {
        timings.serial_cache_s = self.serial_cache_s;
        timings.merge(self.timings);
    }
}

type Texture = (usize, ImageRecipe);

pub(super) fn textures(
    src: &Source,
    dest: Destination<'_>,
    workers: usize,
    batch: BatchLimits,
    timings: &mut Timings,
) -> Result<HashMap<Texture, BlobRef>, Error> {
    let keys: BTreeSet<_> = (0..src.len())
        .flat_map(|i| src.images(i).iter().copied())
        .collect();
    let jobs = keys
        .into_iter()
        .map(|key| Ok((key, src.image_inputs(key.0)?)))
        .collect::<Result<Vec<_>, Error>>()?;
    let mut encoder = if jobs
        .iter()
        .any(|((_, recipe), _)| recipe.codec != Codec::Rgba8)
    {
        Encoder::select(batch)?
    } else {
        Encoder::cpu()
    };
    if let Some(reason) = &encoder.fallback_reason {
        eprintln!("scene textures: CPU fallback ({reason})");
        timings.fallback_reason = Some(reason.clone());
    }
    loop {
        timings.texture_encoder = encoder.identity().into();
        let mut attempt = Timings::default();
        let start = Instant::now();
        let mut result = encode_jobs(&jobs, dest, workers, &encoder, &mut attempt);
        match encoder.finish_gpu() {
            Ok(Some(stats)) => timings.gpu_batches = Some(stats),
            Ok(None) => (),
            Err(error) => result = Err(error.into()),
        }
        match result {
            Ok(images) => {
                timings.image_workers = attempt.image_workers;
                timings.merge(attempt);
                if let Some(path) = std::env::var_os("SASHIKO_STEP_TOOLCHAIN_OUTPUT") {
                    let probe = std::fs::read(path)?;
                    let mismatch = String::from_utf8_lossy(&probe)
                        .lines()
                        .filter_map(|line| line.strip_prefix("scene-texture-encoder="))
                        .any(|expected| expected != encoder.identity());
                    if mismatch {
                        bypass_step_cache()?;
                    }
                }
                return Ok(images);
            }
            Err(error) if encoder.retry_on_cpu() => {
                eprintln!("GPU texture conversion failed, retrying on CPU: {error}");
                timings.fallback_reason = Some(error.to_string());
                timings.add("failed_gpu_attempt", start.elapsed().as_secs_f64());
            }
            Err(error) => return Err(error),
        }
        bypass_step_cache()?;
        encoder = Encoder::cpu();
    }
}

fn bypass_step_cache() -> Result<(), Error> {
    if let Some(marker) = std::env::var_os("SASHIKO_STEP_CACHE_BYPASS") {
        match std::fs::File::create_new(marker) {
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

fn encode_jobs(
    jobs: &[(Texture, &[u8])],
    dest: Destination<'_>,
    workers: usize,
    encoder: &Encoder,
    timings: &mut Timings,
) -> Result<HashMap<Texture, BlobRef>, Error> {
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
                        let mut variant = recipe.key();
                        if recipe.codec != Codec::Rgba8 {
                            variant.push('/');
                            variant.push_str(encoder.identity());
                        }
                        let result = worker.convert(
                            "image",
                            &variant,
                            || Ok(bytes.into()),
                            |timings, _| {
                                recipe.cook_timed(bytes, encoder, |name, seconds| {
                                    timings.add(name, seconds)
                                })
                            },
                        );
                        match result {
                            Ok(result) => results.push(((index, recipe), result.object)),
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
