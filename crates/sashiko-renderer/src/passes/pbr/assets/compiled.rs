//! Specialize a reviewed raster template with the application-approved material
//! fragment. Runtime assets can supply bytes, never the trust anchor.
use super::*;
use crate::material::{ArgumentLayout, MAX_MATERIAL_MAPS, MaterialProjection};
use sashiko_material::{MaterialTemplate, ShaderKey};
use sashiko_renderer_core::program::{
    BindingLayout, BindingType, MAX_RASTER_BINDINGS, SampledImageSamplerPair, SamplerDescriptor,
    ShaderStages,
};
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

type VariantKey = (ShaderKey, usize, usize, bool, bool);
pub(super) struct Registry {
    templates: Vec<MaterialTemplate>,
    samplers: Vec<SamplerDescriptor>,
    digests: HashMap<Box<str>, [u8; 32]>,
    variants: Mutex<HashMap<VariantKey, ManagedRasterProgram>>,
}

fn invalid() -> GraphError {
    GraphError::invalid_input("invalid material shader inventory")
}

impl PbrShaderAssets {
    /// Install the reachable material templates before preparing the recipe.
    /// Multiple instances with the same code layout share all PSOs.
    pub fn with_materials(
        mut self,
        approved: ReviewedMaterials<'_>,
        templates: &[MaterialTemplate],
    ) -> Result<Self, GraphError> {
        let library = self.library.as_ref().ok_or_else(|| {
            GraphError::invalid_input("material shaders require a native shader source")
        })?;
        let format = library.stages.format();
        if format == ShaderFormat::Wgsl {
            return Err(GraphError::invalid_input(
                "WebGPU does not support generated native material stages",
            ));
        }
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
        let mut seen = BTreeSet::new();
        let mut unique = Vec::new();
        let mut samplers = Vec::new();
        for t in templates {
            ArgumentLayout::for_template(t, MaterialProjection::Surface)?;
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
        self.compiled = Some(Arc::new(Registry {
            templates: unique,
            samplers,
            digests,
            variants: Mutex::default(),
        }));
        Ok(self)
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
    ) -> Result<ManagedRasterProgram, GraphError> {
        let template = base.static_descriptor().ok_or_else(invalid)?;
        let stages = template.shaders.raster_assets().ok_or_else(invalid)?;
        let projection = if template.color_outputs.is_empty()
            || template.color_outputs == [ImageFormat::Rg32Uint]
        {
            MaterialProjection::Coverage
        } else if stages.fragment.starts_with("receiver_") {
            MaterialProjection::Receiver
        } else {
            MaterialProjection::Surface
        };
        self.specialize(t, template, stages, projection)
    }

    pub(super) fn specialize(
        &self,
        t: &MaterialTemplate,
        template: &'static RasterProgramDescriptor<'static>,
        stages: &sashiko_renderer_core::program::RasterStageAssets,
        projection: MaterialProjection,
    ) -> Result<ManagedRasterProgram, GraphError> {
        let registry = self.compiled.as_ref().ok_or_else(invalid)?;
        let library = self.library.as_ref().ok_or_else(invalid)?;
        let key = if projection != MaterialProjection::Surface {
            t.coverage_key()
        } else {
            t.shader_key()
        };
        let (extra, fog) = self.variant(template, stages.fragment);
        let cache_key = (
            key,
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
        let format = library.stages.format();
        let layout = ArgumentLayout::for_template(t, projection)?;
        let read = |name: &str| (library.read)(name).map_err(GraphError::invalid_input);
        let reviewed = |name: &str| self.reviewed_material_stage(name);
        let vertex =
            if let Some(name) = layout.vertex_module(stages.vertex, t.coverage().double_sided) {
                reviewed(&name)?
            } else {
                let data = read(stages.vertex)?;
                crate::shader_assets::verify(format, stages.vertex, &data)
                    .map_err(|e| GraphError::invalid_input(format!("{}: {e}", stages.vertex)))?;
                data
            };
        let module = Self::fragment_name(stages.fragment, extra, fog);
        let fragment = reviewed(&format!("materials/{key}/{module}"))?;
        let shaders = crate::shader_assets::raster_binaries(
            format,
            &vertex,
            &fragment,
            stages.inline_constants,
            &[],
        )
        .map_err(|e| GraphError::invalid_input(e.to_string()))?;
        let mut bindings = Vec::new();
        let mut ranges = Vec::new();
        let mut pairs = Vec::new();
        for (&binding, &range) in template.bindings.iter().zip(template.binding_bytes) {
            match (binding.group, binding.binding) {
                (0, 1) => {
                    let size = layout.bytes as u64;
                    bindings.push(BindingLayout {
                        min_size: size,
                        ..binding
                    });
                    ranges.push(size);
                    for i in 0..layout.maps {
                        let image = i as u32;
                        let state = ArgumentLayout::sampler_slot(i);
                        for (slot, kind) in [
                            (image, BindingType::SampledImage),
                            (state, BindingType::Sampler),
                        ] {
                            bindings.push(BindingLayout {
                                group: 1,
                                binding: slot,
                                kind,
                                min_size: 0,
                                stages: ShaderStages::FRAGMENT,
                            });
                            ranges.push(0);
                        }
                        pairs.push(SampledImageSamplerPair {
                            image_group: 1,
                            image_binding: image,
                            sampler_group: 1,
                            sampler_binding: state,
                        });
                    }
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
        if bindings.len() + 2 * usize::from(fog) > MAX_RASTER_BINDINGS
            || layout.maps > MAX_MATERIAL_MAPS
        {
            return Err(GraphError::invalid_input(
                "material variant exceeds the raster descriptor budget",
            ));
        }
        let mut attributes = template.vertex_attributes.to_vec();
        if layout.omit_tangent {
            attributes.retain(|attr| attr.location != 2);
        }
        if !layout.uv0 && !stages.vertex.contains("transformed") {
            // Model programs still consume UV0 for terrain height morph.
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
            &[ImageFormat::Rgba16Float; 4][..=extra]
        };
        let desc = RasterProgramDescriptor {
            vertex_attributes: &attributes,
            vertex_stride: stride,
            secondary_vertex_stride: if stages.vertex == "object_motion.vert" {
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
            fog_blend(desc)
        } else {
            // SAFETY: Both stages were matched by name, projection, backend and
            // pinned digest above. The only replaced resources are the bounded
            // constant lanes and statically addressed image/sampler pairs generated
            // by the reviewed compiler. UV1 is read from the checked extended stride.
            unsafe { ManagedRasterProgram::from_trusted_owned_descriptor(desc) }
        }
        .map_err(|e| GraphError::invalid_input(format!("material {module}: {e}")))?;
        Ok(cache()?.entry(cache_key).or_insert(program).clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn unsupported_target_and_corrupt_or_absent_modules_fail_closed() {
        let t = sashiko_material::MaterialGraph::from(sashiko_material::Material::metal())
            .compile()
            .unwrap();
        let templates = std::slice::from_ref(&t);
        let no_read = |_: &str| -> Result<Vec<u8>, String> { panic!("no shader reads expected") };
        let empty = ReviewedMaterials("SASHIKO_MATERIAL_SHADERS_1\n");
        assert!(
            PbrShaderAssets::new(ShaderFormat::Wgsl, no_read)
                .with_materials(empty, templates)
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
                .material_program(&t, crate::passes::pbr::opaque_program())
                .is_err()
        );
    }
}
