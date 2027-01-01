//! Renderer ABI for a lowered surface. Group 1 contains exactly the input maps
//! of the projection. Group 0, slot 1 is a 16-byte tag vector followed by the
//! float lanes of the template. The tag vector stores six 5-bit VT tags per word.
use super::GraphError;
use sashiko_material::MaterialTemplate;

pub use sashiko_material::MAX_MATERIAL_MAPS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialProjection {
    Surface,
    Coverage,
    /// Half-resolution geometric normal, position, lightmap slot and coverage.
    Receiver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArgumentLayout {
    pub projection: MaterialProjection,
    pub maps: usize,
    pub bytes: usize,
    pub uv0: bool,
    pub uv1: bool,
    pub omit_tangent: bool,
}

impl ArgumentLayout {
    pub fn for_template(
        template: &MaterialTemplate,
        projection: MaterialProjection,
    ) -> Result<Self, GraphError> {
        let coverage = template.coverage();
        let (maps, floats) = if projection != MaterialProjection::Surface {
            (coverage.maps, coverage.floats)
        } else {
            (template.maps().len(), template.defaults().len())
        };
        let bytes = sashiko_material::argument_bytes(maps, floats)
            .map_err(|e| GraphError::invalid_input(e.0))?;
        Ok(Self {
            projection,
            maps,
            bytes,
            uv0: template.maps()[..maps]
                .iter()
                .any(|m| m.texture.uv.set == 0),
            uv1: template.maps()[..maps]
                .iter()
                .any(|m| m.texture.uv.set == 1),
            omit_tangent: projection == MaterialProjection::Receiver
                || projection == MaterialProjection::Surface && template.normal_uv_set().is_none(),
        })
    }

    /// Check the entire fragment interface before compiling or registering the
    /// stage. A driver may strip unused bindings, but its layout still counts.
    pub fn check_webgpu(
        self,
        module: &str,
        base: &[BindingLayout],
        fog: bool,
    ) -> Result<(), GraphError> {
        use BindingType::*;
        let mut textures = [0usize; 4];
        let mut samplers = 0;
        let mut uniforms = usize::from(fog);
        let mut storage = 0;
        for binding in base {
            if !binding.stages.contains(ShaderStages::FRAGMENT)
                || binding.group == 1
                || (self.projection == MaterialProjection::Receiver && binding.group >= 2)
            {
                continue;
            }
            match binding.kind.descriptor_class() {
                SampledImage => {
                    let count = textures.get_mut(binding.group as usize).ok_or_else(|| {
                        GraphError::invalid_input("WebGPU texture group exceeds layout")
                    })?;
                    *count += 1;
                }
                Sampler => samplers += 1,
                Uniform => uniforms += 1,
                StorageRead | StorageWrite | StorageReadWrite => storage += 1,
                _ => {}
            }
        }
        textures[1] = self.maps;
        textures[2] += usize::from(fog);
        let total = textures.iter().sum::<usize>();
        if total > 16 {
            return Err(GraphError::invalid_input(format!(
                "{module}: WebGPU sampled textures: material {}, lighting/lightmaps/fog {}, shadows and lookup tables {}, light tiles {}; total {total}, limit 16. Reduce the material to {} or fewer sampled textures.",
                self.maps,
                textures[2],
                textures[3],
                textures[0],
                16usize.saturating_sub(total - self.maps)
            )));
        }
        if samplers + self.maps > 16 || uniforms > 12 || storage > 8 {
            return Err(GraphError::invalid_input(format!(
                "{module}: WebGPU fragment bindings: samplers {} (material {}, scene {}, limit 16), uniform buffers {uniforms}/12, storage buffers {storage}/8",
                samplers + self.maps,
                self.maps,
                samplers
            )));
        }
        Ok(())
    }

    pub const fn sampler_slot(index: usize) -> u32 {
        MAX_MATERIAL_MAPS as u32 + index as u32
    }

    /// Group zero contains one uniform, group one contains image/sampler
    /// pairs. Both raster and visibility compute use the same ordered ABI.
    pub(crate) fn bindings(self, stages: ShaderStages) -> impl Iterator<Item = BindingLayout> {
        let slot = move |group, binding, kind, min_size| BindingLayout {
            group,
            binding,
            kind,
            min_size,
            stages,
        };
        std::iter::once(slot(0, 1, BindingType::Uniform, self.bytes as u64)).chain(
            self.pairs().flat_map(move |p| {
                [
                    slot(p.image_group, p.image_binding, BindingType::SampledImage, 0),
                    slot(p.sampler_group, p.sampler_binding, BindingType::Sampler, 0),
                ]
            }),
        )
    }

    pub(crate) fn pairs(self) -> impl Iterator<Item = SampledImageSamplerPair> {
        (0..self.maps).map(|i| SampledImageSamplerPair {
            image_group: 1,
            image_binding: i as u32,
            sampler_group: 1,
            sampler_binding: Self::sampler_slot(i),
        })
    }
}

use super::{
    GraphMaterial, MaterialHandle, MaterialInstance, MaterialMode, MaterialTexture,
    MaterialUniform, Materials, PbrMaterial, PbrSource, TextureImage,
};
use crate::core::{
    graph::{Graph, SampledImages},
    program::{
        AddressMode, BindingLayout, BindingType, FilterMode, MipFilter, SampledImageSamplerPair,
        SamplerDescriptor, ShaderStages,
    },
};
use sashiko_material::{self as ir, MapBinding, Scope, ShaderKey};
use std::sync::Arc;

/// The same sampled surface can be the distant level of a mesh with
/// interleaved UV1 and a standalone program on a narrower vertex stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct RasterMaterialKey {
    pub shader: ShaderKey,
    pub vertex_uv1: bool,
}
impl From<&MaterialTemplate> for RasterMaterialKey {
    fn from(template: &MaterialTemplate) -> Self {
        Self {
            shader: template.shader_key(),
            vertex_uv1: template.requires_uv1_layout(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Resolved {
    pub key: RasterMaterialKey,
    pub maps: SampledImages,
    pub(super) coverage_maps: usize,
}
impl Resolved {
    pub fn map_count(self, coverage_only: bool) -> usize {
        if coverage_only {
            self.coverage_maps
        } else {
            self.maps.len()
        }
    }
}
#[derive(Debug, Clone)]
pub(super) struct Compiled {
    pub instance: ir::MaterialInstance,
    pub maps: Vec<(MaterialTexture, SamplerDescriptor)>,
    pub(super) arguments: Arguments,
    coverage_revision: u64,
}

#[derive(Debug, Clone)]
pub(super) enum Arguments {
    Inline(Vec<u8>),
    Resident(super::ResidentArguments),
}

pub fn graph_sampler(v: ir::Sampler) -> SamplerDescriptor {
    let address = |mode| match mode {
        ir::Address::Clamp => AddressMode::ClampToEdge,
        ir::Address::Repeat => AddressMode::Repeat,
        ir::Address::Mirror => AddressMode::MirroredRepeat,
    };
    let filter = |mode| match mode {
        ir::Filter::Linear => FilterMode::Linear,
        ir::Filter::Nearest => FilterMode::Nearest,
    };
    SamplerDescriptor {
        wrap_u: address(v.u),
        wrap_v: address(v.v),
        mag_filter: filter(v.mag),
        min_filter: filter(v.min),
        mip_filter: match v.mip {
            Some(ir::Filter::Linear) => MipFilter::Linear,
            Some(ir::Filter::Nearest) => MipFilter::Nearest,
            None => MipFilter::None,
        },
        compare_depth: false,
    }
}

fn encode_lanes(bytes: &mut [u8], instance: &ir::MaterialInstance, range: std::ops::Range<usize>) {
    let lanes = bytes[16..].as_chunks_mut::<4>().0;
    for (value, dst) in instance.values()[range.clone()]
        .iter()
        .zip(&mut lanes[range])
    {
        dst.copy_from_slice(&value.to_le_bytes());
    }
}

fn encode(instance: &ir::MaterialInstance, layout: ArgumentLayout, tags: [u32; 4]) -> Vec<u8> {
    let mut bytes = vec![0; layout.bytes];
    bytes[..16].copy_from_slice(tags.map(u32::to_le_bytes).as_flattened());
    encode_lanes(&mut bytes, instance, 0..instance.values().len());
    bytes
}

/// Prepared values for passes that provide their own graph-local image views.
/// Uses the same template, map order, samplers and argument ABI as a scene instance.
#[derive(Debug, Clone)]
pub struct MaterialArguments {
    template: MaterialTemplate,
    bytes: Vec<u8>,
}

impl MaterialArguments {
    pub fn new(instance: &ir::MaterialInstance) -> Result<Self, GraphError> {
        let t = instance.template();
        // Ordinary graph-local views cannot express a multi-plane atlas.
        if t.operations()
            .iter()
            .any(|op| matches!(op, ir::Operation::GroundPages { .. }))
        {
            return Err(GraphError::invalid_input(
                "ground pages require a streamed material",
            ));
        }
        let layout = ArgumentLayout::for_template(t, MaterialProjection::Surface)?;
        Ok(Self {
            template: t.clone(),
            bytes: encode(instance, layout, [0; 4]),
        })
    }
    pub fn template(&self) -> &MaterialTemplate {
        &self.template
    }
    pub fn desc(&self) -> crate::core::graph::BufferDesc {
        crate::core::graph::BufferDesc {
            size: self.bytes.len() as u64,
        }
    }
    pub fn upload(&self, graph: &mut Graph, name: &str) -> Result<MaterialUniform, GraphError> {
        MaterialUniform::append_arguments(
            graph,
            name,
            &self.bytes,
            self.bytes.len(),
            MaterialMode::Graph(self.template.coverage().mode),
        )
    }
    pub fn resolve(
        &self,
        graph: &mut Graph,
        name: &str,
        views: &[crate::core::graph::ImageView],
    ) -> Result<GraphMaterial, GraphError> {
        let t = &self.template;
        if views.len() != t.maps().len() {
            return Err(GraphError::invalid_input(
                "material view count differs from template",
            ));
        }
        let maps = if let Some(first) = views.first() {
            let mut pairs = [(*first, SamplerDescriptor::LinearRepeat); MAX_MATERIAL_MAPS];
            for ((out, view), binding) in pairs.iter_mut().zip(views).zip(t.maps()) {
                MaterialTexture::check_format(graph.image_desc(view.image())?.format, binding)?;
                *out = (*view, graph_sampler(binding.texture.sampler));
            }
            graph.sampled_images(&pairs[..views.len()])?
        } else {
            graph.sampled_images(&[])?
        };
        Ok(GraphMaterial::from_graph(
            self.upload(graph, name)?,
            Resolved {
                key: t.into(),
                maps,
                coverage_maps: t.coverage().maps,
            },
        ))
    }
}

impl Arguments {
    pub(super) fn resolve(
        &self,
        graph: &mut Graph,
        name: &str,
        mode: MaterialMode,
        capacity: usize,
    ) -> Result<MaterialUniform, GraphError> {
        match self {
            Self::Resident(args) => {
                MaterialUniform::import_snapshot(graph, name, &args.buffer, mode)
            }
            Self::Inline(bytes) => {
                MaterialUniform::append_arguments(graph, name, bytes, capacity, mode)
            }
        }
    }
}

impl Compiled {
    pub(super) fn upload_bytes(&self) -> Option<&[u8]> {
        match &self.arguments {
            Arguments::Inline(bytes) if self.instance.template().parameters().is_empty() => {
                Some(bytes)
            }
            _ => None,
        }
    }

    fn encode(&mut self, range: std::ops::Range<usize>) {
        let Arguments::Inline(bytes) = &mut self.arguments else {
            unreachable!("only immutable templates can have resident arguments")
        };
        encode_lanes(bytes, &self.instance, range);
    }
    pub(super) fn resolve(
        &self,
        graph: &mut Graph,
        name: &str,
        mode: MaterialMode,
        capacity: usize,
    ) -> Result<GraphMaterial, GraphError> {
        let factors = self.arguments.resolve(graph, name, mode, capacity)?;
        let maps = if let Some(((first, sampler), rest)) = self.maps.split_first() {
            let mut views = [(first.view(graph)?, *sampler); MAX_MATERIAL_MAPS];
            for (dst, (image, sampler)) in views[1..].iter_mut().zip(rest) {
                *dst = (image.view(graph)?, *sampler);
            }
            graph.sampled_images(&views[..self.maps.len()])?
        } else {
            graph.sampled_images(&[])?
        };
        Ok(GraphMaterial::from_graph(
            factors,
            Resolved {
                key: self.instance.template().into(),
                maps,
                coverage_maps: self.instance.template().coverage().maps,
            },
        ))
    }
}

impl PbrMaterial {
    /// Exact persistent argument buffer. Parameterized instances live in the frame.
    pub fn resident_layout(
        template: &MaterialTemplate,
    ) -> Result<Option<crate::core::graph::BufferDesc>, GraphError> {
        let layout = ArgumentLayout::for_template(template, MaterialProjection::Surface)?;
        Ok(template
            .parameters()
            .is_empty()
            .then_some(crate::core::graph::BufferDesc {
                size: layout.bytes as u64,
            }))
    }

    pub(crate) fn reservation_size(&self) -> Option<usize> {
        match &self.source {
            PbrSource::PendingGraph { resident_bytes, .. } => *resident_bytes,
            _ => self.upload_size(),
        }
    }
    /// Reserve the final program and sampler layout before textures are resident.
    pub fn pending(template: &MaterialTemplate) -> Result<Self, GraphError> {
        Ok(Self {
            source: PbrSource::PendingGraph {
                template: template.clone(),
                resident_bytes: Self::resident_layout(template)?.map(|d| d.size as usize),
            },
            mode: MaterialMode::Graph(template.coverage().mode),
        })
    }
    /// Instantiate the default values with the ordered map table from the cook.
    pub fn from_template(
        template: &MaterialTemplate,
        maps: &[MaterialTexture],
    ) -> Result<Self, GraphError> {
        if template.maps().len() != maps.len() {
            return Err(GraphError::invalid_input(
                "material map count differs from template",
            ));
        }
        let mut iter = maps.iter().cloned();
        Self::from_graph(template.instantiate(), |_| Ok(iter.next().unwrap()))
    }
    /// Imported graph layout and coverage, including before image upload.
    pub fn template(&self) -> Option<&MaterialTemplate> {
        match &self.source {
            PbrSource::PendingGraph { template, .. } => Some(template),
            PbrSource::Compiled(c) => Some(c.instance.template()),
            _ => None,
        }
    }
    pub(crate) fn requires_uv1_layout(&self) -> bool {
        self.template()
            .is_some_and(MaterialTemplate::requires_uv1_layout)
    }
    pub(crate) fn coverage_revision(&self) -> u64 {
        match &self.source {
            PbrSource::Compiled(c) => c.coverage_revision,
            _ => 0,
        }
    }
    /// Bind a procedural graph by image name. Only the template and values
    /// are lowered here. Shader code is never generated by the renderer.
    pub fn bind(
        graph: impl Into<ir::MaterialGraph>,
        images: &[(&str, MaterialTexture)],
    ) -> Result<Self, GraphError> {
        let t = graph
            .into()
            .compile()
            .map_err(|e| GraphError::invalid_input(e.0))?;
        Self::bind_template(&t, images)
    }

    fn bind_template(
        t: &MaterialTemplate,
        images: &[(&str, MaterialTexture)],
    ) -> Result<Self, GraphError> {
        for (i, (name, _)) in images.iter().enumerate() {
            if !t.maps().iter().any(|b| b.texture.image == *name)
                || images[..i].iter().any(|(n, _)| n == name)
            {
                return Err(GraphError::invalid_input(format!(
                    "unknown or duplicate material image {name}"
                )));
            }
        }
        Self::from_graph(t.instantiate(), |binding| {
            images
                .iter()
                .find(|(name, _)| *name == binding.texture.image)
                .map(|(_, image)| image.clone())
                .ok_or_else(|| {
                    GraphError::invalid_input(format!(
                        "missing material image {}",
                        binding.texture.image
                    ))
                })
        })
    }
    /// Resolve each unique sampled resource exactly once at an asset boundary.
    /// Keep registrations alive until their last submitted consumer retires.
    pub fn from_graph(
        instance: ir::MaterialInstance,
        mut resolve: impl FnMut(&MapBinding) -> Result<MaterialTexture, GraphError>,
    ) -> Result<Self, GraphError> {
        let template = instance.template();
        let layout = ArgumentLayout::for_template(template, MaterialProjection::Surface)?;
        let mode = MaterialMode::Graph(template.coverage().mode);
        let mut tags = [0u32; 4];
        let mut maps = Vec::with_capacity(layout.maps);
        let mut ground = [false; MAX_MATERIAL_MAPS];
        for op in template.operations() {
            if let ir::Operation::GroundPages { pages, .. } = op {
                ground[*pages] = true;
            }
        }
        for (i, binding) in template.maps().iter().enumerate() {
            let image = resolve(binding)?;
            image.validate()?;
            MaterialTexture::check_format(image.desc().format, binding)?;
            if ground[i]
                && !matches!(
                    image.image,
                    TextureImage::Atlas(_, 1, crate::passes::ground::PLANES)
                )
            {
                return Err(GraphError::invalid_input(
                    "ground pages require a clamped four-plane linear RGBA8 virtual texture",
                ));
            }
            if matches!(image.image, TextureImage::Frame(..))
                && (i < template.coverage().maps
                    || template
                        .maps()
                        .iter()
                        .filter(|m| m.texture.image == binding.texture.image)
                        .count()
                        != 1)
            {
                return Err(GraphError::invalid_input(
                    "frame map requires one surface-only binding",
                ));
            }
            if let TextureImage::Atlas(_, tag, planes) = &image.image {
                if !ground[i] && *planes != 1 {
                    return Err(GraphError::invalid_input(
                        "ordinary maps require one virtual plane",
                    ));
                }
                tags[i / 6] |= u32::from(*tag) << (i % 6 * 5);
            }
            maps.push((image, graph_sampler(binding.texture.sampler)));
        }
        let bytes = encode(&instance, layout, tags);
        let compiled = Compiled {
            instance,
            maps,
            arguments: Arguments::Inline(bytes),
            coverage_revision: 0,
        };
        Ok(Self {
            source: PbrSource::Compiled(Box::new(compiled)),
            mode,
        })
    }

    pub fn graph_instance(&self) -> Option<&ir::MaterialInstance> {
        match &self.source {
            PbrSource::Compiled(p) => Some(&p.instance),
            _ => None,
        }
    }
}

impl Materials {
    /// Reserve a template before uploading the images named by a procedural material.
    pub fn reserve_pbr(
        &mut self,
        graph: impl Into<ir::MaterialGraph>,
    ) -> Result<MaterialHandle, GraphError> {
        let t = graph
            .into()
            .compile()
            .map_err(|e| GraphError::invalid_input(e.0))?;
        Ok(self.insert_pbr(PbrMaterial::pending(&t)?))
    }

    /// Complete a pending material without rebuilding its graph or changing its handle.
    pub fn bind_pbr(
        &mut self,
        handle: MaterialHandle,
        images: &[(&str, MaterialTexture)],
    ) -> Result<(), GraphError> {
        let MaterialInstance::Pbr(PbrMaterial {
            source: PbrSource::PendingGraph { template, .. },
            ..
        }) = self.get(handle)?
        else {
            return Err(GraphError::invalid_input("expected a pending material"));
        };
        let bound = PbrMaterial::bind_template(template, images)?;
        self.replace_pbr(handle, bound)
    }

    pub fn create_graph(
        &mut self,
        instance: ir::MaterialInstance,
        resolve: impl FnMut(&MapBinding) -> Result<MaterialTexture, GraphError>,
    ) -> Result<MaterialHandle, GraphError> {
        let material = PbrMaterial::from_graph(instance, resolve)?;
        Ok(self.insert(Arc::new(MaterialInstance::Pbr(material))))
    }

    fn graph_mut(&mut self, handle: MaterialHandle) -> Result<&mut Compiled, GraphError> {
        let entry = self
            .entries
            .get_mut(&handle)
            .ok_or_else(super::invalid_handle)?;
        let data = Arc::get_mut(entry)
            .ok_or_else(|| GraphError::invalid_input("material revision is still shared"))?;
        let MaterialInstance::Pbr(PbrMaterial {
            source: PbrSource::Compiled(c),
            ..
        }) = data
        else {
            return Err(GraphError::invalid_input("expected a graph material"));
        };
        Ok(c)
    }

    /// Replace every binding of a named, ordinary image in one operation.
    /// UV transforms, samplers, authored parameters and the prepared layout
    /// stay unchanged. Keep both images registered until prior frames retire.
    /// Streaming atlas addresses are part of the argument block and must be
    /// updated through the streaming API.
    pub fn set_image(
        &mut self,
        handle: MaterialHandle,
        name: &str,
        replacement: MaterialTexture,
    ) -> Result<(), GraphError> {
        let c = self.graph_mut(handle)?;
        let t = c.instance.template();
        // One image may use different samplers or UV sets. Check all matches
        // before publishing any. Bindings are ordered with coverage first.
        let mut matched = false;
        let mut changed = false;
        let mut coverage = false;
        for (index, (binding, (image, _))) in t.maps().iter().zip(&c.maps).enumerate() {
            if binding.texture.image == name {
                matched = true;
                if image.check_replacement(&replacement)? {
                    changed = true;
                    coverage |= index < t.coverage().maps;
                }
            }
        }
        if !matched {
            return Err(GraphError::invalid_input("unknown material image name"));
        }
        if changed {
            for (binding, (image, _)) in t.maps().iter().zip(&mut c.maps) {
                if binding.texture.image == name {
                    *image = replacement.clone();
                }
            }
        }
        if coverage {
            c.coverage_revision += 1;
            self.detach_caster(handle);
        }
        Ok(())
    }

    // A compatible image view does not change mesh registration, argument
    // layout or sampler state. Only a coverage edit can split a shared LOD pair.
    fn detach_caster(&mut self, handle: MaterialHandle) {
        self.revisions
            .get_mut(&handle)
            .expect("registered material")
            .lod_caster = None;
    }

    /// Update the initialized mip range of one ordinary graph texture. The
    /// caller retains the previous registration while earlier frames retire.
    pub fn rebind_mips(
        &mut self,
        handle: MaterialHandle,
        slot: usize,
        replacement: MaterialTexture,
    ) -> Result<(), GraphError> {
        let c = self.graph_mut(handle)?;
        let (old, _) = c
            .maps
            .get_mut(slot)
            .ok_or_else(|| GraphError::invalid_input("missing material map"))?;
        if old.check_replacement(&replacement)? {
            *old = replacement;
            if slot < c.instance.template().coverage().maps {
                c.coverage_revision += 1;
                self.detach_caster(handle);
            }
        }
        Ok(())
    }

    /// The extent and format are fixed at preparation. No GPU handles or
    /// previously recorded frame data are exposed to the caller.
    pub fn frame_pixels_mut(
        &mut self,
        handle: MaterialHandle,
        name: &str,
    ) -> Result<&mut [[u8; 4]], GraphError> {
        let c = self.graph_mut(handle)?;
        let map = c
            .instance
            .template()
            .maps()
            .iter()
            .zip(&mut c.maps)
            .find(|(binding, _)| binding.texture.image == name);
        if let Some((
            _,
            (
                MaterialTexture {
                    image: TextureImage::Frame(_, pixels),
                    ..
                },
                _,
            ),
        )) = map
        {
            return Ok(pixels);
        }
        Err(GraphError::invalid_input("missing material frame map"))
    }

    /// Changing a value neither allocates nor changes the shader selection.
    /// An explicitly shared snapshot must be released before the edit.
    pub fn set_parameter(
        &mut self,
        handle: MaterialHandle,
        scope: Scope,
        name: &str,
        values: &[f32],
    ) -> Result<(), GraphError> {
        let c = self.graph_mut(handle)?;
        let range = c
            .instance
            .set(scope, name, values)
            .map_err(|e| GraphError::invalid_input(e.0))?;
        // The mesh pair and resource bindings remain valid. Only changes to
        // the projected coverage prefix can invalidate cached shadow tiles.
        if !range.is_empty() {
            if range.start < c.instance.template().coverage().floats {
                c.coverage_revision += 1;
            }
            c.encode(range);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ir::{Coverage, Material, MaterialGraph, Scalar};

    #[test]
    fn ground_pages_require_typed_atlas() {
        let t = MaterialGraph::from(Material::dielectric())
            .layer(ir::Layer::GroundPages {
                compact_site: false,
                pages: "atlas".into(),
                linear_bed_normals: false,
                near: None,
                weights: "weights".into(),
                extra: "extra".into(),
                water: "water".into(),
            })
            .compile()
            .unwrap();
        assert!(MaterialArguments::new(&t.instantiate()).is_err());
        let result =
            PbrMaterial::from_graph(t.instantiate(), |_| MaterialTexture::frame_rgba8([64, 17]));
        assert!(matches!(result,Err(e) if e.to_string().contains("four-plane")));
    }

    #[test]
    fn frame_maps_are_exclusive_surface_inputs_with_fixed_storage() {
        use crate::core::graph::{GraphCapacity, GraphPool};
        let binding = || MaterialTexture::frame_rgba8([7, 3]).unwrap();
        assert!(MaterialTexture::frame_rgba8([0, 1]).is_err());
        assert!(MaterialTexture::frame_rgba8([u32::MAX; 2]).is_err());
        let mask = |texture| Scalar::Map {
            texture,
            channel: ir::Channel::R,
            factor: ir::Factor::Fixed { fixed: 1. },
        };
        let surface = Material::dielectric().roughness(mask(ir::texture("depth")));
        let cutout = surface.clone().with_coverage(Coverage {
            mode: ir::AlphaMode::Mask,
            opacity: mask(ir::texture("depth")),
            ..Default::default()
        });
        assert!(PbrMaterial::bind(cutout, &[("depth", binding())]).is_err());
        let mut other = ir::texture("depth");
        other.sampler.u = ir::Address::Clamp;
        let repeated = surface.clone().metallic(mask(other));
        assert!(PbrMaterial::bind(repeated, &[("depth", binding())]).is_err());

        let mut materials = Materials::default();
        let h = materials
            .create_pbr(surface, &[("depth", binding())])
            .unwrap();
        let revision = materials.revision(h).unwrap();
        assert!(materials.frame_pixels_mut(h, "absent").is_err());
        assert!(materials.set_image(h, "depth", binding()).is_err());
        let snapshot = materials.snapshot(h).unwrap();
        assert!(materials.frame_pixels_mut(h, "depth").is_err());
        drop(snapshot);
        let pixels = materials.frame_pixels_mut(h, "depth").unwrap();
        assert_eq!(pixels, &[[0; 4]; 21]);
        pixels.fill([255, 0, 0, 255]);
        let independent = materials.duplicate(h).unwrap();
        let mut pool = GraphPool::new(
            GraphCapacity {
                upload_bytes: 4096,
                ..Default::default()
            },
            1,
        )
        .unwrap();
        let mut graph = pool.begin().unwrap();
        let MaterialInstance::Pbr(pbr) = materials.get(h).unwrap() else {
            panic!()
        };
        let frame = pbr.resolve(&mut graph, "frame", None).unwrap();
        assert_eq!(frame.compiled().unwrap().maps.len(), 1);
        materials.frame_pixels_mut(h, "depth").unwrap().fill([0; 4]);
        assert_eq!(
            materials.frame_pixels_mut(independent, "depth").unwrap(),
            &[[255, 0, 0, 255]; 21]
        );
        assert_eq!(materials.revision(h).unwrap(), revision);
        graph.compile().unwrap();
        materials.remove(h).unwrap();
        assert!(materials.frame_pixels_mut(h, "depth").is_err());
    }

    #[test]
    fn untextured_material_needs_no_image_or_sampler() {
        use crate::core::graph::{GraphCapacity, GraphPool};
        let t = MaterialGraph::from(Material::dielectric())
            .compile()
            .unwrap();
        let mut pool = GraphPool::new(
            GraphCapacity {
                bindings: 1,
                ..GraphCapacity::default()
            },
            1,
        )
        .unwrap();
        let mut graph = pool.begin().unwrap();
        let material = PbrMaterial::from_graph(t.instantiate(), |_| unreachable!()).unwrap();
        let frame = material.resolve(&mut graph, "solid", None).unwrap();
        assert!(frame.compiled().unwrap().maps.is_empty());
        assert_eq!(frame.alpha_mode(), ir::AlphaMode::Opaque);
    }

    #[test]
    fn argument_lifetime_is_independent_of_the_shader_key() {
        use crate::core::graph::{Binding, BindingResource, GraphCapacity, GraphPool};
        let coat = |weight| {
            Material::dielectric()
                .coat(ir::Coat::new().weight(weight))
                .compile()
                .unwrap()
        };
        let fixed = coat(Scalar::from(0.4));
        let dynamic = coat(Scalar::parameter("wet", Scope::Instance, 0.4));
        assert_eq!(fixed.shader_key(), dynamic.shader_key());
        let bytes = ArgumentLayout::for_template(&fixed, MaterialProjection::Surface)
            .unwrap()
            .bytes;
        assert_ne!(bytes, super::super::SPECIAL_ARGUMENT_BYTES);
        let pending = PbrMaterial::pending(&fixed).unwrap();
        assert_eq!(pending.reservation_size(), Some(bytes));
        assert!(pending.upload_size().is_none());
        let immutable = PbrMaterial::from_template(&fixed, &[]).unwrap();
        assert_eq!(immutable.upload_size(), Some(bytes));
        let mutable = PbrMaterial::from_template(&dynamic, &[]).unwrap();
        assert_eq!(mutable.reservation_size(), None);
        assert_eq!(mutable.upload_size(), None);

        // The physical allocation can serve a larger graph, but this one
        // only uploads and exposes its own initialized argument range.
        let mut pool = GraphPool::new(
            GraphCapacity {
                upload_bytes: bytes,
                ..GraphCapacity::default()
            },
            1,
        )
        .unwrap();
        let mut graph = pool.begin().unwrap();
        let frame = mutable
            .resolve_for_draw(&mut graph, "coat", None, 512)
            .unwrap();
        let mut slots = [Binding {
            group: 0,
            binding: 0,
            resource: BindingResource::Sampler(SamplerDescriptor::LinearRepeat),
        }];
        assert_eq!(
            frame
                .write_bindings(
                    &graph,
                    MaterialProjection::Surface,
                    bytes as u64,
                    &mut slots
                )
                .unwrap(),
            1
        );
        let BindingResource::Buffer { buffer, size, .. } = slots[0].resource else {
            panic!()
        };
        assert_eq!(size, bytes as u64);
        assert_eq!(graph.buffer_desc(buffer).unwrap().size, 512);
        graph.readback_buffer("check", buffer, 0, size).unwrap();
        graph.compile().unwrap();
    }

    #[test]
    fn updates_preserve_registration_and_shadow_cache_until_coverage_changes() {
        let mut graph = MaterialGraph::from(Material::metal().roughness(Scalar::parameter(
            "wear",
            Scope::Instance,
            0.4,
        )));
        graph.coverage = Coverage {
            mode: ir::AlphaMode::Mask,
            opacity: Scalar::parameter("fade", Scope::Frame, 0.9),
            ..Coverage::default()
        };
        let t = graph.compile().unwrap();
        let mut materials = Materials::default();
        let h = materials
            .create_graph(t.instantiate(), |_| unreachable!())
            .unwrap();
        let other = materials.duplicate(h).unwrap();
        let revision = materials.revision(h).unwrap();
        let snapshot = materials.snapshot(h).unwrap();
        assert!(
            materials
                .set_parameter(h, Scope::Instance, "wear", &[0.2])
                .is_err()
        );
        drop(snapshot);
        let caster = |materials: &Materials, handle| {
            let MaterialInstance::Pbr(p) = materials.get(handle).unwrap() else {
                panic!()
            };
            p.coverage_revision()
        };
        materials
            .set_parameter(h, Scope::Instance, "wear", &[0.2])
            .unwrap();
        materials
            .set_parameter(h, Scope::Frame, "fade", &[0.9])
            .unwrap();
        assert_eq!(caster(&materials, h), 0);
        materials
            .set_parameter(h, Scope::Frame, "fade", &[0.2])
            .unwrap();
        assert_eq!(caster(&materials, h), 1);
        assert_eq!(caster(&materials, other), 0);
        assert_eq!(materials.revision(h).unwrap(), revision);
        let MaterialInstance::Pbr(copy) = materials.get(other).unwrap() else {
            panic!()
        };
        assert_eq!(copy.graph_instance().unwrap().values(), t.defaults());
    }
}
