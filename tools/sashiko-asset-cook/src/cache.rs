use crate::{Error, PROFILE, store, timing::Meter};
use sashiko_asset::{AssetId, BlobRef, Digest};
use serde::Serialize;
use sha2::{Digest as _, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Serialize)]
pub(super) struct Event {
    asset_id: AssetId,
    stage: &'static str,
    pub action: &'static str,
    reason: &'static str,
    input_sha256: Digest,
    recipe_sha256: Digest,
    bytes: u64,
    hash: Digest,
}

#[derive(Serialize)]
pub(super) struct Report {
    pub generation: Digest,
    pub converter_sha256: Digest,
    pub events: Vec<Event>,
    pub published_bytes: u64,
    pub generated_bytes: u64,
}

pub(super) struct Conversion {
    pub object: BlobRef,
    action: &'static str,
    reason: &'static str,
    input_sha256: Digest,
    key: Digest,
}

pub(super) struct Cache<'a> {
    converter: Digest,
    directory: &'a Path,
    output: &'a Path,
    recipes: BTreeMap<Digest, BlobRef>,
    published_bytes: u64,
    events: Vec<Event>,
}

impl<'a> Cache<'a> {
    pub fn converter() -> Result<Digest, Error> {
        // The executable includes the selected Rust and native converter code and build flags.
        let mut digest = Sha256::new();
        let mut executable = std::fs::File::open(std::env::current_exe()?)?;
        std::io::copy(&mut executable, &mut digest)?;
        Ok(format!("{:x}", digest.finalize()).parse()?)
    }

    pub fn new(directory: &'a Path, output: &'a Path) -> Result<Self, Error> {
        Ok(Self::with_converter(directory, output, Self::converter()?))
    }

    pub fn with_converter(directory: &'a Path, output: &'a Path, converter: Digest) -> Self {
        Self {
            converter,
            directory,
            output,
            recipes: BTreeMap::new(),
            published_bytes: 0,
            events: Vec::new(),
        }
    }

    pub fn convert(
        &mut self,
        asset: AssetId,
        stage: &'static str,
        variant: &str,
        inputs: &[u8],
        convert: impl FnOnce() -> Result<Vec<u8>, Error>,
    ) -> Result<BlobRef, Error> {
        let result = self.resolve(stage, variant, inputs, &mut Meter::default(), convert)?;
        self.events.push(Event {
            asset_id: asset,
            stage,
            action: result.action,
            reason: result.reason,
            input_sha256: result.input_sha256,
            recipe_sha256: result.key,
            bytes: result.object.size,
            hash: result.object.hash,
        });
        Ok(result.object)
    }

    pub fn resolve(
        &mut self,
        stage: &'static str,
        variant: &str,
        inputs: &[u8],
        meter: &mut Meter<'_>,
        convert: impl FnOnce() -> Result<Vec<u8>, Error>,
    ) -> Result<Conversion, Error> {
        // The recipe digest locates a candidate. Its output digest separately verifies bytes.
        let input_sha256 = meter.time("input_hash", |_| Digest::of(inputs));
        let key = meter.time("recipe_key", |_| {
            serde_json::to_vec(&(self.converter, PROFILE, stage, variant, input_sha256))
                .map(|serialized| Digest::of(&serialized))
        })?;
        let (object, action, reason) = if let Some(existing) = self.recipes.get(&key) {
            (*existing, "reused", "shared recipe")
        } else {
            let recipe_path = self.directory.join("recipes").join(key.to_string());
            let _lock = meter.time("recipe_lock", |_| {
                store::lock(
                    &self
                        .directory
                        .join("recipe-locks")
                        .join(&key.to_string()[..2]),
                )
            })?;
            let record = meter.time("recipe_read", |_| store::read_if_present(&recipe_path))?;
            let mut bytes = None;
            if let Some(reference) = record
                .as_deref()
                .and_then(|v| serde_json::from_slice::<BlobRef>(v).ok())
            {
                let path = self
                    .directory
                    .join("objects")
                    .join(reference.hash.to_string());
                if let Some(cached) =
                    meter.time("cache_object_read", |_| store::read_if_present(&path))?
                    && meter.time("object_hash", |_| BlobRef::of(&cached)) == reference
                {
                    bytes = Some((reference, cached));
                }
            }
            let (reference, data, action, reason) = if let Some((reference, data)) = bytes {
                (reference, data, "reused", "verified cache hit")
            } else {
                let data = convert()?;
                let reference = meter.time("object_hash", |_| BlobRef::of(&data));
                let object_path = self
                    .directory
                    .join("objects")
                    .join(reference.hash.to_string());
                // Distinct recipes can produce the same bytes.
                let _object_lock = meter.time("object_lock", |_| {
                    store::lock(
                        &self
                            .directory
                            .join("object-locks")
                            .join(&reference.hash.to_string()[..2]),
                    )
                })?;
                if meter
                    .time("cache_object_read", |_| {
                        store::read_if_present(&object_path)
                    })?
                    .is_none_or(|v| meter.time("object_hash", |_| BlobRef::of(&v)) != reference)
                {
                    meter.time("cache_object_publish", |m| {
                        store::publish_timed(&object_path, &data, m)
                    })?;
                    if self.directory == self.output {
                        self.published_bytes += reference.size;
                    }
                }
                meter.time("recipe_publish", |m| -> Result<(), Error> {
                    Ok(store::publish_timed(
                        &recipe_path,
                        &serde_json::to_vec(&reference)?,
                        m,
                    )?)
                })?;
                let reason = if record.is_some() {
                    "invalid cache entry"
                } else {
                    "new recipe inputs or converter"
                };
                (reference, data, "built", reason)
            };
            let path = self.output.join("objects").join(reference.hash.to_string());
            if self.directory != self.output
                && meter
                    .time("output_object_read", |_| store::read_if_present(&path))?
                    .is_none_or(|old| meter.time("object_hash", |_| BlobRef::of(&old)) != reference)
            {
                meter.time("output_object_publish", |m| {
                    store::publish_timed(&path, &data, m)
                })?;
                self.published_bytes += reference.size;
            }
            self.recipes.insert(key, reference);
            (reference, action, reason)
        };
        Ok(Conversion {
            object,
            action,
            reason,
            input_sha256,
            key,
        })
    }

    pub fn report(self, generation: Digest) -> Report {
        let generated_bytes = self
            .events
            .iter()
            .filter(|e| e.action == "built")
            .map(|e| e.bytes)
            .sum();
        Report {
            generation,
            converter_sha256: self.converter,
            published_bytes: self.published_bytes,
            generated_bytes,
            events: self.events,
        }
    }
}
