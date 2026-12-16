//! Immutable reviewed stages for one backend. The cache owns its keys and bytes.
use super::{RasterBinaries, ShaderFormat, raster_binaries, verify};
use sashiko_renderer_core::{
    graph::GraphError,
    program::{ManagedRasterProgram, RasterStageAssets, ShaderImportError},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

pub(crate) struct RasterStageCache {
    format: ShaderFormat,
    stages: Mutex<HashMap<String, Arc<[u8]>>>,
}

impl RasterStageCache {
    pub(crate) fn new(format: ShaderFormat) -> Self {
        Self {
            format,
            stages: Mutex::default(),
        }
    }

    pub(crate) fn format(&self) -> ShaderFormat {
        self.format
    }

    pub(crate) fn import(
        &self,
        read: &dyn Fn(&str) -> Result<Vec<u8>, String>,
        assets: &RasterStageAssets,
        fragment: &str,
        build: impl FnOnce(RasterBinaries<'_>) -> Result<ManagedRasterProgram, ShaderImportError>,
    ) -> Result<ManagedRasterProgram, GraphError> {
        let cache = || {
            self.stages
                .lock()
                .map_err(|_| GraphError::invalid_input("shader stage cache poisoned"))
        };
        let load = |name: &str| -> Result<Arc<[u8]>, GraphError> {
            if let Some(bytes) = cache()?.get(name) {
                return Ok(bytes.clone());
            }
            // Keep application I/O and hashing outside the lock. Concurrent misses
            // can publish only verified bytes for the same backend and stage name.
            let bytes = read(name).map_err(GraphError::invalid_input)?;
            verify(self.format, name, &bytes)
                .map_err(|e| GraphError::invalid_input(format!("{name}: {e}")))?;
            let bytes: Arc<[u8]> = bytes.into();
            Ok(cache()?.entry(name.to_owned()).or_insert(bytes).clone())
        };
        let vertex = load(assets.vertex)?;
        let fragment = load(fragment)?;
        let shaders = raster_binaries(
            self.format,
            &vertex,
            &fragment,
            assets.inline_constants,
            assets.nonfiltering,
        )
        .map_err(|e| {
            GraphError::invalid_input(format!("{} + {}: {e}", assets.vertex, assets.fragment))
        })?;
        build(shaders).map_err(|e| GraphError::invalid_input(e.to_string()))
    }
}
