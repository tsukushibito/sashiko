//! Resolve the standard recipe's immutable raster programs at preparation time.
use crate::shader_assets::{self, ShaderFormat};
use sashiko_renderer_core::{
    capacity::Preparation, graph::GraphError, program::ManagedRasterProgram,
};
use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex},
};

type ReadStage = dyn Fn(&str) -> Result<Vec<u8>, String> + Send + Sync;

/// Application-owned source for a selected backend. A default source produces CPU planning metadata.
#[derive(Clone, Default)]
pub struct PbrShaderAssets(Option<Arc<Library>>);

struct Library {
    format: ShaderFormat,
    read: Box<ReadStage>,
    cache: Mutex<Cache>,
}

#[derive(Default)]
struct Cache {
    bytes: HashMap<&'static str, Arc<[u8]>>,
    programs: HashMap<usize, ManagedRasterProgram>,
}

impl std::fmt::Debug for PbrShaderAssets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("PbrShaderAssets")
            .field(&self.0.as_ref().map(|library| library.format))
            .finish()
    }
}
impl PbrShaderAssets {
    pub fn new(
        format: ShaderFormat,
        read: impl Fn(&str) -> Result<Vec<u8>, String> + Send + Sync + 'static,
    ) -> Self {
        Self(Some(Arc::new(Library {
            format,
            read: Box::new(read),
            cache: Default::default(),
        })))
    }
    /// Open stages by their standard relative names in an application's backend directories.
    pub fn from_directory(format: ShaderFormat, root: impl AsRef<std::path::Path>) -> Self {
        let directory = root.as_ref().join(format.asset_directory());
        Self::new(format, move |name| {
            let path = directory.join(format!("{name}.{}", format.extension()));
            std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
        })
    }
}

/// Distinct application raster modules reachable in a metadata-only recipe's working set.
pub fn raster_modules(plan: &Preparation) -> BTreeSet<&'static str> {
    plan.working_set()
        .raster
        .iter()
        .filter_map(|request| request.program.descriptor().shaders.raster_assets())
        .flat_map(|assets| [assets.vertex, assets.fragment])
        .collect()
}

impl PbrShaderAssets {
    // Call only for this crate's own reviewed templates. User-supplied graphics programs
    // pass through the custom Forward route without named-stage resolution.
    pub(crate) fn resolve(
        &self,
        program: ManagedRasterProgram,
    ) -> Result<ManagedRasterProgram, GraphError> {
        let Some(library) = &self.0 else {
            return Ok(program);
        };
        let Some(template) = program.static_descriptor() else {
            return Ok(program);
        };
        let Some(assets) = template.shaders.raster_assets() else {
            return Ok(program);
        };
        let key = std::ptr::from_ref(template).addr();
        let cache = || {
            library
                .cache
                .lock()
                .map_err(|_| GraphError::invalid_input("PBR shader cache poisoned"))
        };
        if let Some(program) = cache()?.programs.get(&key) {
            return Ok(program.clone());
        }
        let load = |name: &'static str| -> Result<Arc<[u8]>, GraphError> {
            if let Some(bytes) = cache()?.bytes.get(name) {
                return Ok(bytes.clone());
            }
            let bytes = (library.read)(name).map_err(GraphError::invalid_input)?;
            shader_assets::verify(library.format, name, &bytes)
                .map_err(|e| GraphError::invalid_input(format!("{name}: {e}")))?;
            Ok(cache()?
                .bytes
                .entry(name)
                .or_insert_with(|| bytes.into())
                .clone())
        };
        let vertex = load(assets.vertex)?;
        let fragment = load(assets.fragment)?;
        let shaders = shader_assets::raster(
            library.format,
            (assets.vertex, assets.fragment),
            &vertex,
            &fragment,
            assets.inline_constants,
            assets.nonfiltering,
        )
        .map_err(|e| {
            GraphError::invalid_input(format!("{} + {}: {e}", assets.vertex, assets.fragment))
        })?;
        // SAFETY: Only our reviewed descriptor constructors reach this point. Both
        // stage hashes are tied to their names, format, ABI and fixed states.
        let resolved = unsafe { ManagedRasterProgram::from_trusted_template(template, shaders) }
            .map_err(|e| GraphError::invalid_input(e.to_string()))?;
        Ok(cache()?.programs.entry(key).or_insert(resolved).clone())
    }
}
