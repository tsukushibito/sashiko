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
pub struct PbrShaderAssets(Option<Arc<Library>>, pub(crate) usize);

struct Library {
    format: ShaderFormat,
    read: Box<ReadStage>,
    cache: Mutex<Cache>,
}

#[derive(Default)]
struct Cache {
    bytes: HashMap<String, Arc<[u8]>>,
    programs: HashMap<(usize, usize), ManagedRasterProgram>,
}

impl std::fmt::Debug for PbrShaderAssets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("PbrShaderAssets")
            .field(&self.0.as_ref().map(|library| library.format))
            .finish()
    }
}
impl PbrShaderAssets {
    pub(crate) fn check_character_support(&self) -> Result<(), GraphError> {
        if self
            .0
            .as_ref()
            .is_some_and(|lib| lib.format == ShaderFormat::Wgsl)
            || self.1 != 0
        {
            return Err(GraphError::invalid_input(
                "character materials require native HDR color without auxiliary surface outputs",
            ));
        }
        Ok(())
    }
    pub(crate) fn set_surfaces(&mut self, count: usize) {
        self.1 = count;
    }
    pub fn new(
        format: ShaderFormat,
        read: impl Fn(&str) -> Result<Vec<u8>, String> + Send + Sync + 'static,
    ) -> Self {
        Self(
            Some(Arc::new(Library {
                format,
                read: Box::new(read),
                cache: Default::default(),
            })),
            0,
        )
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
    pub(crate) fn tile_culling(&self) -> Result<super::forward_plus::TileCulling, GraphError> {
        use super::forward_plus::TileCulling;
        if self.0.is_none() {
            return Ok(TileCulling::metadata());
        }
        let (format, bytes) = self.lighting_stage(TileCulling::MODULE)?;
        TileCulling::import(format, &bytes)
            .map_err(|e| GraphError::invalid_input(format!("{}: {e}", TileCulling::MODULE)))
    }

    pub(crate) fn lighting_stage(&self, name: &str) -> Result<(ShaderFormat, Vec<u8>), GraphError> {
        let library = self
            .0
            .as_ref()
            .ok_or_else(|| GraphError::invalid_input("missing PBR stage library"))?;
        Ok((
            library.format,
            (library.read)(name).map_err(GraphError::invalid_input)?,
        ))
    }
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
        // The prepassed opaque program still emits the same auxiliary
        // surfaces even though its color pass no longer writes depth.
        let extra = if template.blend == sashiko_renderer_core::program::BlendState::Replace
            && assets.fragment.contains("pbr")
            && !assets.fragment.starts_with("receiver_")
            && template.color_outputs.len() == 1
        {
            self.1
        } else {
            0
        };
        let key = (std::ptr::from_ref(template).addr(), extra);
        let cache = || {
            library
                .cache
                .lock()
                .map_err(|_| GraphError::invalid_input("PBR shader cache poisoned"))
        };
        if let Some(program) = cache()?.programs.get(&key) {
            return Ok(program.clone());
        }
        let load = |name: &str| -> Result<Arc<[u8]>, GraphError> {
            if let Some(bytes) = cache()?.bytes.get(name) {
                return Ok(bytes.clone());
            }
            let bytes = (library.read)(name).map_err(GraphError::invalid_input)?;
            shader_assets::verify(library.format, name, &bytes)
                .map_err(|e| GraphError::invalid_input(format!("{name}: {e}")))?;
            Ok(cache()?
                .bytes
                .entry(name.to_owned())
                .or_insert_with(|| bytes.into())
                .clone())
        };
        let vertex = load(assets.vertex)?;
        let name = match extra {
            2 => format!("ao_{}", assets.fragment),
            3 => format!("reflect_{}", assets.fragment),
            _ => assets.fragment.to_owned(),
        };
        let fragment = load(&name)?;
        let shaders = shader_assets::raster(
            library.format,
            (assets.vertex, &name),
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
        let resolved = unsafe {
            if extra == 0 {
                ManagedRasterProgram::from_trusted_template(template, shaders)
            } else {
                ManagedRasterProgram::from_trusted_owned_descriptor(
                    sashiko_renderer_core::program::RasterProgramDescriptor {
                        color_outputs: &[sashiko_renderer_core::ImageFormat::Rgba16Float; 4]
                            [..=extra],
                        shaders,
                        ..*template
                    },
                )
            }
        }
        .map_err(|e| GraphError::invalid_input(e.to_string()))?;
        Ok(cache()?.programs.entry(key).or_insert(resolved).clone())
    }
}
