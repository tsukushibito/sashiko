//! Specialize a reviewed raster template with the application-approved material
//! fragment. Runtime assets can supply bytes, never the trust anchor.
use super::*;
use crate::material::{
    ArgumentLayout, GraphMaterial, MaterialPass, MaterialProjection, PbrMaterial,
};
use sashiko_material::{MaterialTemplate, ShaderKey};
use sashiko_renderer_core::graph::Graph;
use sashiko_renderer_core::program::{MAX_RASTER_BINDINGS, SamplerDescriptor, ShaderStages};
use sha2::{Digest, Sha256};

/// Approved module list compiled into an application after offline shader review.
#[derive(Clone, Copy)]
pub struct ReviewedMaterials<'a>(&'a str);
impl ReviewedMaterials<'static> {
    /// # Safety
    /// Each SHA-256 must identify a module built by the matching version of
    /// the reviewed HLSL compiler for precisely the named key, projection,
    /// stage and backend. Review the generated source, reflected ABI and
    /// safety requirements of `ManagedRasterProgram::from_trusted_descriptor`.
    /// Never use a manifest supplied alongside untrusted runtime assets.
    pub const unsafe fn new(allowlist: &'static str) -> Self {
        Self(allowlist)
    }
}

impl<'a> ReviewedMaterials<'a> {
    /// Check the complete inventory against an application-pinned digest.
    ///
    /// # Safety
    /// The application must compile in the SHA-256 of an inventory reviewed
    /// under the same contract as [Self::new]. A digest read from the runtime
    /// package cannot authorize that package.
    pub unsafe fn pinned(expected: &'static str, inventory: &'a str) -> Result<Self, GraphError> {
        if format!("{:x}", Sha256::digest(inventory.as_bytes())) != expected {
            return Err(GraphError::invalid_input(
                "material inventory digest mismatch",
            ));
        }
        Ok(Self(inventory))
    }
}

type VariantKey = (ShaderKey, MaterialPass, usize, usize, bool, bool);
pub(super) struct Registry {
    templates: Vec<MaterialTemplate>,
    keys: BTreeSet<crate::material::RasterMaterialKey>,
    argument_sizes: Vec<usize>,
    samplers: Vec<SamplerDescriptor>,
    digests: Arc<HashMap<Box<str>, [u8; 32]>>,
    variants: Mutex<HashMap<VariantKey, ManagedRasterProgram>>,
}

fn invalid() -> GraphError {
    GraphError::invalid_input("invalid material shader inventory")
}

#[cfg(feature = "frame-profiling")]
fn diagnostic_pin(
    pins: &'static str,
    mode: &str,
    backend: &str,
) -> Result<&'static str, GraphError> {
    if mode.is_empty() || !mode.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') {
        return Err(invalid());
    }
    let mut matches = pins.lines().filter_map(|line| {
        let mut fields = line.split_whitespace();
        if fields.next()? != mode || fields.next()? != backend {
            return None;
        }
        let digest = fields.next()?;
        fields.next().is_none().then_some(digest)
    });
    let pin = matches.next().ok_or_else(|| {
        GraphError::invalid_input(format!("unapproved {backend} material diagnostic {mode}"))
    })?;
    if matches.next().is_some() {
        return Err(invalid());
    }
    Ok(pin)
}

impl PbrShaderAssets {
    #[cfg(all(test, any(feature = "vulkan", all(windows, feature = "d3d12"))))]
    pub(crate) fn fixture(format: ShaderFormat) -> Result<Self, GraphError> {
        // SAFETY: Only the output of the reviewed procedural fixture is authorized.
        unsafe {
            Self::from_reviewed_directory(
                format,
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("standard-shaders"),
                include_str!("../../../../tests/material_graph/procedural.sha256"),
            )
        }
    }
    /// Open a local shader package with an application-owned pin file.
    /// Each entry is a backend name and the SHA-256 of its full review.
    /// Scene setup registers the templates of the supplied materials. For
    /// later spawns, register additional structures before creating the pipeline.
    ///
    /// # Safety
    /// The pins must be compiled into the application independently of the
    /// runtime package, under the same contract as [ReviewedMaterials::new].
    pub unsafe fn from_reviewed_directory(
        format: ShaderFormat,
        root: impl AsRef<std::path::Path>,
        pins: &'static str,
    ) -> Result<Self, GraphError> {
        let backend = format.asset_directory();
        let expected = pins
            .lines()
            .filter_map(|line| line.split_once(' '))
            .find_map(|(key, pin)| (key == backend).then_some(pin.trim()))
            .ok_or_else(|| {
                GraphError::invalid_input(format!("no material review pin for {backend}"))
            })?;
        let path = root.as_ref().join(format!("materials-{backend}.review"));
        let inventory = std::fs::read_to_string(&path).map_err(|e| {
            GraphError::invalid_input(format!(
                "{}: {e}. Cook the project's materials before running.",
                path.display()
            ))
        })?;
        // SAFETY: The caller supplies the reviewed pin separately. Neither
        // the inventory nor the stages can authorize their own contents.
        let approved = unsafe { ReviewedMaterials::pinned(expected, &inventory) }?;
        Self::from_directory(format, root).with_materials(approved, &[])
    }

    /// Select a named offline comparison at setup. Only the material modules
    /// come from diagnostics/<mode>, the rest use the ordinary shader root.
    /// Pins have one "mode backend sha256" line per approved comparison.
    ///
    /// # Safety
    /// All diagnostic pins must be reviewed and compiled into the application
    /// independently of runtime input, as for [Self::from_reviewed_directory].
    #[cfg(feature = "frame-profiling")]
    pub unsafe fn from_reviewed_diagnostic(
        format: ShaderFormat,
        root: impl AsRef<std::path::Path>,
        mode: &str,
        pins: &'static str,
    ) -> Result<Self, GraphError> {
        let backend = format.asset_directory();
        let expected = diagnostic_pin(pins, mode, backend)?;
        let root = root.as_ref();
        let directory = root.join("diagnostics").join(mode);
        let inventory =
            std::fs::read_to_string(directory.join(format!("materials-{backend}.review")))
                .map_err(|e| {
                    GraphError::invalid_input(format!("material diagnostic {mode}: {e}"))
                })?;
        // SAFETY: The caller vouches for every entry. The requested mode only
        // selects an existing pin and cannot provide its own digest.
        let approved = unsafe { ReviewedMaterials::pinned(expected, &inventory) }?;
        let standard = root.join(backend);
        let diagnostic = directory.join(backend);
        Self::new(format, move |name| {
            let source = if name.starts_with("materials/") {
                &diagnostic
            } else {
                &standard
            };
            let path = source.join(format!("{name}.{}", format.extension()));
            std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
        })
        .with_materials(approved, &[])
    }

    /// Include procedural structures that are not in the initial object set.
    /// Lower only their CPU material layouts, including all authored LODs.
    pub fn register_graphs(
        &mut self,
        graphs: impl IntoIterator<Item = sashiko_material::MaterialGraph>,
    ) -> Result<(), GraphError> {
        let mut templates = Vec::new();
        for graph in graphs {
            let levels = sashiko_material::LodPlan::authored(graph)
                .and_then(|p| p.compile())
                .map_err(|e| GraphError::invalid_input(e.0))?;
            templates.extend(levels.templates().cloned());
        }
        self.register_templates(&templates)
    }

    /// Install the reachable material templates before preparing the recipe.
    /// Multiple instances with the same code layout share all PSOs.
    pub fn with_materials(
        mut self,
        approved: ReviewedMaterials<'_>,
        templates: &[MaterialTemplate],
    ) -> Result<Self, GraphError> {
        let library = self
            .library
            .as_ref()
            .ok_or_else(|| GraphError::invalid_input("material shaders require a shader source"))?;
        let format = library.stages.format();
        let mut lines = approved.0.lines();
        if lines.next() != Some("SASHIKO_MATERIAL_SHADERS_1") {
            return Err(invalid());
        }
        let mut digests = HashMap::new();
        for line in lines {
            let mut fields = line.split_ascii_whitespace();
            let backend = fields.next().ok_or_else(invalid)?;
            let name = fields.next().ok_or_else(invalid)?;
            let hash = fields.next().ok_or_else(invalid)?;
            if fields.next().is_some()
                || backend != format.asset_directory()
                || !name.starts_with("materials/")
                || hash.len() != 64
                || !hash.is_ascii()
            {
                return Err(invalid());
            }
            let mut digest = [0; 32];
            for (i, byte) in digest.iter_mut().enumerate() {
                *byte = u8::from_str_radix(&hash[2 * i..2 * i + 2], 16).map_err(|_| invalid())?;
            }
            if digests.insert(Box::<str>::from(name), digest).is_some() {
                return Err(invalid());
            }
        }
        self.compiled = Some(Arc::new(Self::registry(
            Arc::new(digests),
            templates.iter(),
        )?));
        Ok(self)
    }

    /// Include scene materials in the cold plan. A source with no shader bytes
    /// supports metadata-only planning. Native modules always need independent approval.
    pub fn register_templates(&mut self, templates: &[MaterialTemplate]) -> Result<(), GraphError> {
        if templates.is_empty() {
            return Ok(());
        }
        if self.library.is_some() && self.compiled.is_none() {
            return Err(GraphError::invalid_input(
                "missing pre-cooked material inventory: install ReviewedMaterials before preparing the scene",
            ));
        }
        if let Some(registered) = &self.compiled
            && templates.iter().all(|t| {
                registered.keys.contains(&t.into())
                    && t.maps().iter().all(|map| {
                        registered
                            .samplers
                            .contains(&crate::material::graph_sampler(map.texture.sampler))
                    })
            })
        {
            return Ok(());
        }
        let digests = self
            .compiled
            .as_ref()
            .map(|r| r.digests.clone())
            .unwrap_or_default();
        let all = self.material_templates().iter().chain(templates);
        self.compiled = Some(Arc::new(Self::registry(digests, all)?));
        Ok(())
    }

    pub(crate) fn has_template(&self, t: &MaterialTemplate) -> bool {
        self.compiled
            .as_ref()
            .is_some_and(|r| r.keys.contains(&t.into()))
    }

    fn registry<'a>(
        digests: Arc<HashMap<Box<str>, [u8; 32]>>,
        templates: impl Iterator<Item = &'a MaterialTemplate>,
    ) -> Result<Registry, GraphError> {
        let mut seen = BTreeSet::new();
        let mut unique = Vec::new();
        let mut argument_sizes = BTreeSet::new();
        let mut samplers = Vec::new();
        for t in templates {
            argument_sizes
                .insert(ArgumentLayout::for_template(t, MaterialProjection::Surface)?.bytes);
            for binding in t.maps() {
                let descriptor = crate::material::graph_sampler(binding.texture.sampler);
                if !samplers.contains(&descriptor) {
                    samplers.push(descriptor);
                }
            }
            if seen.insert(crate::material::RasterMaterialKey::from(t)) {
                unique.push(t.clone());
            }
        }
        Ok(Registry {
            templates: unique,
            keys: seen,
            argument_sizes: argument_sizes.into_iter().collect(),
            samplers,
            digests,
            variants: Mutex::default(),
        })
    }
    /// Unique buffer sizes for manual reservation of resident material instances.
    pub fn material_argument_sizes(&self) -> &[usize] {
        self.compiled
            .as_ref()
            .map_or(&[], |r| r.argument_sizes.as_slice())
    }

    /// Parameter names and update scopes do not affect the shader key. Any
    /// installed shader layout can therefore have a mutable instance.
    pub(crate) fn material_argument_capacity(&self) -> usize {
        self.material_argument_sizes()
            .last()
            .copied()
            .unwrap_or_default()
    }

    /// Import a material using the buffer class reserved by this recipe.
    /// Mutable instances share that class while binding only their own argument range.
    pub fn resolve_material(
        &self,
        graph: &mut Graph,
        name: &str,
        material: &PbrMaterial,
        defaults: Option<&crate::pbr::DefaultViews>,
    ) -> Result<GraphMaterial, GraphError> {
        material.resolve_for_draw(graph, name, defaults, self.material_argument_capacity())
    }

    pub(crate) fn material_samplers(&self) -> &[SamplerDescriptor] {
        self.compiled
            .as_ref()
            .map_or(&[], |r| r.samplers.as_slice())
    }
    pub(crate) fn material_templates(&self) -> &[MaterialTemplate] {
        self.compiled
            .as_ref()
            .map_or(&[], |r| r.templates.as_slice())
    }

    pub(super) fn reviewed_material_stage(&self, name: &str) -> Result<Vec<u8>, GraphError> {
        let registry = self.compiled.as_ref().ok_or_else(invalid)?;
        let library = self.library.as_ref().ok_or_else(invalid)?;
        let expected = registry.digests.get(name).ok_or_else(|| {
            GraphError::invalid_input(format!("material shader was not approved: {name}"))
        })?;
        let data = (library.read)(name).map_err(GraphError::invalid_input)?;
        if Sha256::digest(&data)[..] != expected[..] {
            return Err(GraphError::invalid_input(format!(
                "material shader digest mismatch: {name}"
            )));
        }
        Ok(data)
    }

    pub(crate) fn material_program(
        &self,
        t: &MaterialTemplate,
        base: ManagedRasterProgram,
        pass: MaterialPass,
    ) -> Result<ManagedRasterProgram, GraphError> {
        let template = base.static_descriptor().ok_or_else(invalid)?;
        let stages = template.shaders.raster_assets().ok_or_else(invalid)?;
        self.specialize(t, template, stages, pass)
    }

    pub(super) fn specialize(
        &self,
        t: &MaterialTemplate,
        template: &'static RasterProgramDescriptor<'static>,
        stages: &sashiko_renderer_core::program::RasterStageAssets,
        pass: MaterialPass,
    ) -> Result<ManagedRasterProgram, GraphError> {
        let registry = self.compiled.as_ref().ok_or_else(invalid)?;
        let variant = pass.variant(t)?;
        let layout = variant.layout;
        let projection = layout.projection;
        let (extra, fog) = self.variant(template, pass == MaterialPass::Surface);
        let cache_key = (
            variant.key,
            pass,
            std::ptr::from_ref(template).addr(),
            extra,
            fog,
            t.requires_uv1_layout(),
        );
        let cache = || {
            registry
                .variants
                .lock()
                .map_err(|_| GraphError::invalid_input("material cache poisoned"))
        };
        if let Some(program) = cache()?.get(&cache_key) {
            return Ok(program.clone());
        }
        let module = Self::fragment_name(stages.fragment, extra, fog);
        let (vertex, fragment);
        #[cfg(feature = "vulkan")]
        let mut clipped = None;
        let shaders = if let Some(library) = &self.library {
            let format = library.stages.format();
            let vertex_name = Self::vertex_name(stages.vertex, extra);
            let reviewed = |name: &str| self.reviewed_material_stage(name);
            vertex = if let Some(name) = variant.vertex_module(vertex_name) {
                reviewed(&name)?
            } else {
                let data = library
                    .raster_stage(vertex_name)
                    .map_err(GraphError::invalid_input)?;
                crate::shader_assets::verify(format, vertex_name, &data)
                    .map_err(|e| GraphError::invalid_input(format!("{vertex_name}: {e}")))?;
                data
            };
            // Only an approved inventory can opt a specialized projection
            // into clipping. A missing or altered approved stage is an error.
            #[cfg(feature = "vulkan")]
            if format == ShaderFormat::SpirV
                && let Some(name) =
                    crate::passes::virtual_shadow::VirtualShadowPrograms::clipped_vertex(
                        vertex_name,
                    )
                && let Some(path) = variant.vertex_module(name)
                && registry.digests.contains_key(path.as_str())
            {
                clipped = Some(reviewed(&path)?);
            }
            if format == ShaderFormat::Wgsl {
                layout.check_webgpu(&module, template.bindings, fog)?;
            }
            fragment = reviewed(&variant.module(&module))?;
            crate::shader_assets::raster_binaries(
                format,
                &vertex,
                &fragment,
                stages.inline_constants,
                &[],
            )
            .map_err(|e| GraphError::invalid_input(e.to_string()))?
        } else {
            crate::core::program::ShaderBinaries::metadata_only()
        };
        let mut bindings = Vec::new();
        let mut ranges = Vec::new();
        let mut pairs = Vec::new();
        for (&binding, &range) in template.bindings.iter().zip(template.binding_bytes) {
            match (binding.group, binding.binding) {
                (0, 1) => {
                    for b in layout.bindings(ShaderStages::FRAGMENT) {
                        ranges.push(b.min_size);
                        bindings.push(b);
                    }
                    pairs.extend(layout.pairs());
                }
                (1, _) => (),
                (2 | 3, _) if projection == MaterialProjection::Receiver => (),
                _ => {
                    bindings.push(binding);
                    ranges.push(range);
                }
            }
        }
        pairs.extend(
            template
                .sampling_pairs
                .iter()
                .copied()
                .filter(|p| p.image_group != 1 && projection != MaterialProjection::Receiver),
        );
        if bindings.len() + 2 * usize::from(fog) > MAX_RASTER_BINDINGS {
            return Err(GraphError::invalid_input(
                "material variant exceeds the raster descriptor budget",
            ));
        }
        let mut attributes = template.vertex_attributes.to_vec();
        if layout.omit_tangent {
            attributes.retain(|attr| attr.location != 2);
        }
        // Transform pages also supply the terrain morph. That vertex path
        // consumes UV0 independently of the material's sampling requirements.
        let transform_page = template.bindings.iter().any(|b| {
            (b.group, b.binding) == (0, crate::pbr::instances::TRANSFORM_BINDING)
                && b.stages == ShaderStages::VERTEX
        });
        // VSM's compact placement is the other terrain vertex path. It
        // reads the parent elevation even for an opaque coverage variant.
        if !layout.uv0 && !transform_page && pass != MaterialPass::Caster {
            attributes.retain(|attr| attr.location != 3);
        }
        let stride = if t.requires_uv1_layout() {
            crate::pbr::PbrVertex::UV1_STRIDE
        } else {
            template.vertex_stride
        };
        if layout.uv1 {
            attributes.push(crate::pbr::PbrVertex::UV1);
        }
        let colors = if extra == 0 {
            template.color_outputs
        } else {
            Self::surface_outputs(extra)
        };
        let desc = RasterProgramDescriptor {
            vertex_attributes: &attributes,
            vertex_stride: stride,
            secondary_vertex_stride: if pass == MaterialPass::Motion {
                stride
            } else {
                template.secondary_vertex_stride
            },
            bindings: &bindings,
            binding_bytes: &ranges,
            sampling_pairs: &pairs,
            color_outputs: colors,
            shaders,
            ..*template
        };
        let program = if fog {
            fog_blend(self.library.is_none(), desc)
        } else if self.library.is_none() {
            ManagedRasterProgram::for_planning(desc)
        } else {
            // SAFETY: Executable stages match name, projection, backend and
            // pinned digest above. The only replaced resources are the bounded
            // constant lanes and statically addressed image/sampler pairs generated
            // by the reviewed compiler. UV1 is read from the checked extended stride.
            // Both vertex digests match the same projection. The alternate
            // adds only the four tile-edge clip distances.
            unsafe {
                #[cfg(feature = "vulkan")]
                if let Some(vertex) = clipped {
                    ManagedRasterProgram::from_trusted_owned_clip_distance_descriptor(desc, &vertex)
                } else {
                    ManagedRasterProgram::from_trusted_owned_descriptor(desc)
                }
                #[cfg(not(feature = "vulkan"))]
                ManagedRasterProgram::from_trusted_owned_descriptor(desc)
            }
        }
        .map_err(|e| GraphError::invalid_input(format!("material {module}: {e}")))?;
        Ok(cache()?.entry(cache_key).or_insert(program).clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(feature = "frame-profiling")]
    fn diagnostic_selects_only_one_approved_mode_and_backend() {
        const PINS: &str = "flat vulkan a\nflat d3d12 b\nunlit vulkan c";
        assert_eq!(diagnostic_pin(PINS, "flat", "d3d12").unwrap(), "b");
        for mode in ["", "../flat", "unlit", "flat ", "other"] {
            assert!(diagnostic_pin(PINS, mode, "d3d12").is_err());
        }
        assert!(diagnostic_pin("flat vulkan a\nflat vulkan b", "flat", "vulkan").is_err());
    }
    #[test]
    fn inventory_pin_covers_the_entire_review() {
        let empty = "SASHIKO_MATERIAL_SHADERS_1\n";
        const PIN: &str = "4ab2ac76fa39498da6e6bae1a5ab97ca01c8b5949911c99868f618c15bfc4917";
        // SAFETY: The only approved input is an empty inventory with no modules.
        unsafe {
            assert!(ReviewedMaterials::pinned(PIN, empty).is_ok());
            assert!(
                ReviewedMaterials::pinned(PIN, &format!("{empty}vulkan materials/a forged\n"))
                    .is_err()
            );
        }
    }

    #[test]
    fn corrupt_or_absent_modules_fail_closed() {
        let t = sashiko_material::MaterialGraph::from(sashiko_material::Material::metal())
            .compile()
            .unwrap();
        let templates = std::slice::from_ref(&t);
        let no_read = |_: &str| -> Result<Vec<u8>, String> { panic!("no shader reads expected") };
        let empty = ReviewedMaterials("SASHIKO_MATERIAL_SHADERS_1\n");
        assert!(
            PbrShaderAssets::new(ShaderFormat::Wgsl, no_read)
                .with_materials(
                    ReviewedMaterials("SASHIKO_MATERIAL_SHADERS_1\nvulkan materials/a bad"),
                    templates
                )
                .is_err()
        );
        let assets = || PbrShaderAssets::new(ShaderFormat::SpirV, |_| Ok(vec![]));
        assert!(
            assets()
                .with_materials(ReviewedMaterials("bad"), templates)
                .is_err()
        );
        assert!(
            assets()
                .with_materials(
                    ReviewedMaterials("SASHIKO_MATERIAL_SHADERS_1\nd3d12 materials/x xyz"),
                    templates
                )
                .is_err()
        );
        let assets = assets().with_materials(empty, templates).unwrap();
        assert!(
            assets
                .material_program(
                    &t,
                    crate::passes::pbr::opaque_program(),
                    MaterialPass::Surface
                )
                .is_err()
        );
    }
}
