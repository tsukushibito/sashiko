//! Resolve the standard recipe's immutable raster programs at preparation time.
pub(super) mod compiled;
pub(super) mod coverage;
pub(crate) mod occlusion;
pub(crate) mod visibility;
use crate::shader_assets::{RasterStageCache, ShaderFormat};
use sashiko_renderer_core::{
    ImageFormat,
    capacity::Preparation,
    graph::GraphError,
    program::{ManagedRasterProgram, RasterProgramDescriptor, ShaderImportError},
};
use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex},
};

type ReadStage = dyn Fn(&str) -> Result<Vec<u8>, String> + Send + Sync;

/// Application-owned source for a selected backend. A default source produces CPU planning metadata.
#[derive(Clone, Default)]
pub struct PbrShaderAssets {
    library: Option<Arc<Library>>,
    compiled: Option<Arc<compiled::Registry>>,
    pub(crate) surfaces: usize,
    #[cfg(feature = "quality-capture")]
    pub(crate) quality_capture: bool,
    pub(crate) fog: bool,
    pub(crate) world: bool,
    pub(crate) two_pass_occlusion: bool,
}

struct Library {
    read: Box<ReadStage>,
    stages: RasterStageCache,
    programs: Mutex<HashMap<(usize, usize, bool), ManagedRasterProgram>>,
}

impl std::fmt::Debug for PbrShaderAssets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("PbrShaderAssets")
            .field(&self.library.as_ref().map(|library| library.stages.format()))
            .finish()
    }
}
impl PbrShaderAssets {
    pub(crate) fn check_character_support(&self) -> Result<(), GraphError> {
        if self
            .library
            .as_ref()
            .is_some_and(|lib| lib.stages.format() == ShaderFormat::Wgsl)
            || self.surfaces != 0
        {
            return Err(GraphError::invalid_input(
                "character materials require native HDR color without auxiliary surface outputs",
            ));
        }
        Ok(())
    }
    #[cfg(all(
        windows,
        feature = "quality-capture",
        any(feature = "vulkan", feature = "d3d12")
    ))]
    pub(crate) fn capture_format(&mut self) -> Result<ShaderFormat, GraphError> {
        let format = self
            .library
            .as_ref()
            .ok_or_else(|| {
                GraphError::invalid_input("quality capture requires a native PBR library")
            })?
            .stages
            .format();
        self.quality_capture = true;
        Ok(format)
    }
    pub(crate) fn set_surfaces(&mut self, count: usize) {
        self.surfaces = count;
    }
    pub fn new(
        format: ShaderFormat,
        read: impl Fn(&str) -> Result<Vec<u8>, String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            library: Some(Arc::new(Library {
                read: Box::new(read),
                stages: RasterStageCache::new(format),
                programs: Mutex::default(),
            })),
            ..Default::default()
        }
    }
    /// Open stages by their standard relative names in an application's backend directories.
    pub fn from_directory(format: ShaderFormat, root: impl AsRef<std::path::Path>) -> Self {
        let directory = root.as_ref().join(format.asset_directory());
        Self::new(format, move |name| {
            let path = directory.join(format!("{name}.{}", format.extension()));
            std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
        })
    }

    /// Select raster modules for a metadata-only recipe. Opaque and BLEND templates
    /// can share a base fragment, so choose variants before deduplication.
    pub fn raster_modules(&self, plan: &Preparation) -> BTreeSet<String> {
        let mut modules = BTreeSet::new();
        self.visit_raster_modules(plan, |vertex, fragment, _, _| {
            modules.insert(vertex.to_owned());
            modules.insert(fragment);
        });
        modules
    }

    pub(crate) fn visit_raster_modules(
        &self,
        plan: &Preparation,
        mut visit: impl FnMut(&str, String, &[sashiko_renderer_core::program::BindingLayout], bool),
    ) {
        for request in plan.working_set().raster {
            let template = request.program.descriptor();
            if let Some(assets) = template.shaders.raster_assets() {
                let (extra, fog) = self.variant(&template, Self::surface_fragment(assets.fragment));
                visit(
                    assets.vertex,
                    Self::fragment_name(assets.fragment, extra, fog),
                    template.bindings,
                    fog,
                );
            }
        }
    }

    // Only standard descriptors enter through a logical stage name. Generated
    // materials carry the typed pass all the way from recipe selection.
    fn surface_fragment(name: &str) -> bool {
        name.split('_')
            .any(|part| part == "pbr" || part == "pbr.frag")
            && !name.starts_with("receiver_")
    }

    fn variant(&self, template: &RasterProgramDescriptor<'_>, surface: bool) -> (usize, bool) {
        // The prepassed opaque program still emits the same auxiliary
        // surfaces even though its color pass no longer writes depth.
        let extra = if template.blend == sashiko_renderer_core::program::BlendState::Replace
            && surface
            && template.color_outputs.len() == 1
        {
            self.surfaces
        } else {
            0
        };
        let fog = self.fog
            && template.blend == sashiko_renderer_core::program::BlendState::Alpha
            && surface;
        (extra, fog)
    }

    pub(super) fn fragment_name(fragment: &str, extra: usize, fog: bool) -> String {
        match extra {
            2 => format!("ao_{fragment}"),
            3 => format!("reflect_{fragment}"),
            _ if fog => format!("froxel_{fragment}"),
            _ => fragment.to_owned(),
        }
    }

    pub(crate) fn geometry_programs(
        &self,
        technique: crate::techniques::Technique,
        lights: bool,
    ) -> Result<crate::techniques::GeometryPrograms, GraphError> {
        use crate::techniques::GeometryPrograms;
        let Some(library) = &self.library else {
            return Ok(GeometryPrograms::metadata(technique, lights));
        };
        GeometryPrograms::import(technique, library.stages.format(), lights, |name| {
            (library.read)(name).map_err(Into::into)
        })
        .map_err(|e| GraphError::invalid_input(e.to_string()))
    }

    pub(crate) fn tile_culling(&self) -> Result<super::forward_plus::TileCulling, GraphError> {
        use super::forward_plus::TileCulling;
        if self.library.is_none() {
            return Ok(TileCulling::metadata());
        }
        let (format, bytes) = self.lighting_stage(TileCulling::MODULE)?;
        TileCulling::import(format, &bytes)
            .map_err(|e| GraphError::invalid_input(format!("{}: {e}", TileCulling::MODULE)))
    }

    pub(crate) fn lighting_stage(&self, name: &str) -> Result<(ShaderFormat, Vec<u8>), GraphError> {
        let library = self
            .library
            .as_ref()
            .ok_or_else(|| GraphError::invalid_input("missing PBR stage library"))?;
        Ok((
            library.stages.format(),
            (library.read)(name).map_err(GraphError::invalid_input)?,
        ))
    }
    // Call only for this crate's own reviewed templates. User-supplied graphics programs
    // pass through the custom Forward route without named-stage resolution.
    pub(crate) fn resolve(
        &self,
        program: ManagedRasterProgram,
    ) -> Result<ManagedRasterProgram, GraphError> {
        let Some(library) = &self.library else {
            return Ok(program);
        };
        let Some(template) = program.static_descriptor() else {
            return Ok(program);
        };
        let Some(assets) = template.shaders.raster_assets() else {
            return Ok(program);
        };
        let (extra, fog) = self.variant(template, Self::surface_fragment(assets.fragment));
        #[cfg(feature = "quality-capture")]
        let diagnostic = self.quality_capture && extra == 2;
        #[cfg(not(feature = "quality-capture"))]
        let diagnostic = false;
        let key = (
            std::ptr::from_ref(template).addr(),
            if diagnostic { 4 } else { extra },
            fog,
        );
        let cache = || {
            library
                .programs
                .lock()
                .map_err(|_| GraphError::invalid_input("PBR shader cache poisoned"))
        };
        if let Some(program) = cache()?.get(&key) {
            return Ok(program.clone());
        }
        let name = Self::fragment_name(assets.fragment, extra, fog);
        #[cfg(feature = "quality-capture")]
        if diagnostic {
            use sashiko_renderer_core::program::RasterStageAssets;
            // Only these reviewed standard Forward AO recipes have matching
            // capture counterparts. A missing variant fails preparation.
            let vertex = match assets.vertex {
                "pbr_transformed.vert" => "qa_pbr_transformed.vert",
                "pbr_transformed_small.vert" => "qa_pbr_transformed_small.vert",
                vertex => vertex,
            };
            let stages = RasterStageAssets { vertex, ..*assets };
            let load = |module: &str| match crate::quality::shader(library.stages.format(), module)
            {
                Some(bytes) => Ok(bytes.to_vec()),
                None => (library.read)(module),
            };
            let resolved =
                library
                    .stages
                    .import(&load, &stages, &format!("qa_{name}"), |shaders| {
                        // SAFETY: Digest-checked QA variants retain the standard vertex,
                        // bindings, prepass and first three HDR outputs. Only targets
                        // 3 (RGBA8 UNORM token) and 4 (FP16 sun sample) are appended.
                        unsafe {
                            ManagedRasterProgram::from_trusted_owned_descriptor(
                                RasterProgramDescriptor {
                                    color_outputs: &[
                                        ImageFormat::Rgba16Float,
                                        ImageFormat::Rgba16Float,
                                        ImageFormat::Rgba16Float,
                                        ImageFormat::Rgba8Unorm,
                                        ImageFormat::Rgba16Float,
                                    ],
                                    shaders,
                                    ..*template
                                },
                            )
                        }
                    })?;
            return Ok(cache()?.entry(key).or_insert(resolved).clone());
        }
        let resolved = library
            .stages
            .import(library.read.as_ref(), assets, &name, |shaders| {
                if fog {
                    fog_blend(
                        false,
                        RasterProgramDescriptor {
                            shaders,
                            ..*template
                        },
                    )
                } else if extra == 0 {
                    // SAFETY: the reviewed stages match the unmodified standard template.
                    unsafe { ManagedRasterProgram::from_trusted_template(template, shaders) }
                } else {
                    // SAFETY: the AO/reflect variants only add the selected HDR outputs.
                    unsafe {
                        ManagedRasterProgram::from_trusted_owned_descriptor(
                            RasterProgramDescriptor {
                                color_outputs: &[ImageFormat::Rgba16Float; 4][..=extra],
                                shaders,
                                ..*template
                            },
                        )
                    }
                }
            })?;
        Ok(cache()?.entry(key).or_insert(resolved).clone())
    }
}

// Only called after verifying the corresponding froxel_pbr* fragment.
// Append the two resources in the order used by the scene binding builder.
fn fog_blend(
    planning: bool,
    template: RasterProgramDescriptor<'_>,
) -> Result<ManagedRasterProgram, ShaderImportError> {
    use sashiko_renderer_core::program::{
        BindingLayout, BindingType, SampledImageSamplerPair, ShaderStages,
    };
    let size = crate::passes::froxel::PARAM_BYTES;
    let mut bindings = template.bindings.to_vec();
    let mut bytes = template.binding_bytes.to_vec();
    let mut pairs = template.sampling_pairs.to_vec();
    bindings.extend([
        BindingLayout {
            group: 2,
            binding: 6,
            kind: BindingType::Uniform,
            stages: ShaderStages::FRAGMENT,
            min_size: size,
        },
        BindingLayout {
            group: 2,
            binding: 7,
            kind: BindingType::SampledImage,
            stages: ShaderStages::FRAGMENT,
            min_size: 0,
        },
    ]);
    bytes.extend([size, 0]);
    pairs.push(SampledImageSamplerPair {
        image_group: 2,
        image_binding: 7,
        sampler_group: 2,
        sampler_binding: 3,
    });
    let desc = RasterProgramDescriptor {
        bindings: &bindings,
        binding_bytes: &bytes,
        sampling_pairs: &pairs,
        ..template
    };
    if planning {
        return ManagedRasterProgram::for_planning(desc);
    }
    // SAFETY: The reviewed fragment extends the original BLEND layout
    // with a fixed-size view uniform and a linearly sampled 2D integral.
    // UVs address texel centres inside a single slice, using the existing
    // environment sampler. All vertex, blend and depth state is unchanged.
    unsafe { ManagedRasterProgram::from_trusted_owned_descriptor(desc) }
}
