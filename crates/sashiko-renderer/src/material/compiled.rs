//! Renderer ABI for a lowered surface. Group 1 contains exactly the input maps
//! of the projection. Group 0, slot 1 is a 16-byte tag vector followed by the
//! float lanes of the template. The tag vector stores six 5-bit VT tags per word.
use super::GraphError;
use sashiko_material::MaterialTemplate;

/// Twelve color/linear/normal pairs leave space for scene, local and shadow inputs.
pub const MAX_MATERIAL_MAPS: usize = 12;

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
        if maps > MAX_MATERIAL_MAPS {
            return Err(GraphError::invalid_input(format!(
                "surface needs {maps} unique samples, native layout supports {MAX_MATERIAL_MAPS}"
            )));
        }
        let bytes = 16 * (1 + floats.div_ceil(4));
        if bytes > 65536 {
            return Err(GraphError::invalid_input(
                "material arguments exceed the 64 KiB constant buffer range",
            ));
        }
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
                || projection == MaterialProjection::Surface
                    && !template
                        .maps()
                        .iter()
                        .any(|m| m.kind == ir::SampleKind::Normal),
        })
    }

    pub const fn sampler_slot(index: usize) -> u32 {
        MAX_MATERIAL_MAPS as u32 + index as u32
    }

    pub fn omit_parity(name: &str, double_sided: bool) -> bool {
        double_sided
            && (name.starts_with("shadow_transformed") || name.starts_with("virtual_shadow/"))
    }

    /// Vertex programs are shared by all surfaces with this projection.
    /// Only transformed shadow casters can omit parity. Camera depth needs
    /// the complementary geometry LOD mask in the same varying.
    pub fn vertex_module(&self, name: &str, double_sided: bool) -> Option<String> {
        let omit_parity = Self::omit_parity(name, double_sided);
        // A projected motion stage always has a separate material block.
        if name.starts_with("object_motion") {
            return Some(format!(
                "materials/motion-{}{}/{name}",
                u8::from(self.uv0),
                u8::from(self.uv1)
            ));
        }
        if self.uv0 && !self.uv1 && !omit_parity && !self.omit_tangent {
            return None;
        }
        let flags = u8::from(self.uv0)
            | u8::from(self.uv1) << 1
            | u8::from(omit_parity) << 2
            | u8::from(self.omit_tangent) << 3
            | u8::from(self.projection == MaterialProjection::Receiver) << 4;
        Some(format!("materials/vertex-{flags}/{name}"))
    }
}

use super::{
    GraphMaterial, MaterialHandle, MaterialInstance, MaterialMode, MaterialTexture,
    MaterialUniform, Materials, PbrMaterial, PbrSource, TextureImage,
};
use sashiko_material::{self as ir, MapBinding, Scope, ShaderKey};
use sashiko_renderer_core::{
    graph::{Graph, SampledImages},
    program::{AddressMode, FilterMode, MipFilter, SamplerDescriptor},
};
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
    coverage_maps: usize,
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
    bytes: Vec<u8>,
    coverage_revision: u64,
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

impl Compiled {
    fn encode(&mut self, range: std::ops::Range<usize>) {
        let lanes = self.bytes[16..].as_chunks_mut::<4>().0;
        for (value, dst) in self.instance.values()[range.clone()]
            .iter()
            .zip(&mut lanes[range])
        {
            dst.copy_from_slice(&value.to_le_bytes());
        }
    }
    pub(super) fn resolve(
        &self,
        graph: &mut Graph,
        name: &str,
        mode: MaterialMode,
    ) -> Result<GraphMaterial, GraphError> {
        let factors = MaterialUniform::append_arguments(graph, name, &self.bytes, mode)?;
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
    pub(crate) fn requires_uv1_layout(&self) -> bool {
        match &self.source {
            PbrSource::Pending(t) => t.requires_uv1_layout(),
            PbrSource::Compiled(c) => c.instance.template().requires_uv1_layout(),
            _ => false,
        }
    }
    pub(crate) fn coverage_revision(&self) -> u64 {
        match &self.source {
            PbrSource::Compiled(c) => c.coverage_revision,
            _ => 0,
        }
    }
    /// Resolve each unique sampled resource exactly once at an asset boundary.
    /// Keep registrations alive until their last submitted consumer retires.
    pub fn from_graph(
        instance: ir::MaterialInstance,
        mut resolve: impl FnMut(&MapBinding) -> Result<MaterialTexture, GraphError>,
    ) -> Result<Self, GraphError> {
        let template = instance.template();
        let layout = ArgumentLayout::for_template(template, MaterialProjection::Surface)?;
        let mode = MaterialMode::Standard(template.coverage().mode);
        let mut tags = [0u32; 4];
        let mut maps = Vec::with_capacity(layout.maps);
        for (i, binding) in template.maps().iter().enumerate() {
            let image = resolve(binding)?;
            image.validate()?;
            image.check_binding(binding)?;
            if let TextureImage::Atlas(_, tag) = &image.image {
                tags[i / 6] |= u32::from(*tag) << (i % 6 * 5);
            }
            maps.push((image, graph_sampler(binding.texture.sampler)));
        }
        let mut bytes = vec![0u8; layout.bytes];
        bytes[..16].copy_from_slice(tags.map(u32::to_le_bytes).as_flattened());
        let mut compiled = Compiled {
            instance,
            maps,
            bytes,
            coverage_revision: 0,
        };
        compiled.encode(0..compiled.instance.values().len());
        Ok(Self {
            character: false,
            source: PbrSource::Compiled(Box::new(compiled)),
            textures: Default::default(),
            samplers: Default::default(),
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

    /// Update the initialized mip range of one ordinary graph texture. The
    /// caller retains the previous registration while earlier frames retire.
    pub fn rebind_graph_mips(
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
        old.check_replacement(&replacement)?;
        *old = replacement;
        self.bump_revision(handle);
        Ok(())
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
    fn untextured_material_needs_no_image_or_sampler() {
        use sashiko_renderer_core::graph::{GraphCapacity, GraphPool};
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
        assert!(frame.standard_maps().is_err());
        assert!(frame.with_samplers(Default::default()).is_err());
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
