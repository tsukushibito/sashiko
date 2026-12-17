//! Standard renderer conversions for cooked equipment.
use crate::{ImageBlob, MaterialSlot, MeshBlob, invalid};
use sashiko_renderer::{
    PipelineResult,
    core::graph::ImageDesc,
    material::{
        ArgumentLayout, MaterialProjection, MaterialTextures,
        graph::{LodPlan, MaterialGraph, MaterialLods, MaterialTemplate},
    },
    mesh::MeshData,
    pbr::PbrVertex,
};
use std::io;

const MATERIAL: &[u8] = b"RMATL003";

impl MaterialSlot {
    /// Select the renderer texture or sampler for this distribution channel.
    pub fn texture<T>(self, material: &MaterialTextures<T>) -> &T {
        match self {
            Self::BaseColor => &material.base_color,
            Self::Normal => &material.normal,
            Self::Orm => &material.orm,
            Self::Emissive => &material.emissive,
        }
    }
}

impl MeshBlob {
    pub(crate) fn local_bounds(&self) -> PipelineResult<sashiko_renderer::pbr::Bounds> {
        let mut min = glam::Vec3::splat(f32::INFINITY);
        let mut max = -min;
        for vertex in &self.vertices {
            let position = glam::Vec3::from(vertex.position);
            min = min.min(position);
            max = max.max(position);
        }
        Ok(sashiko_renderer::pbr::Bounds::new(min.into(), max.into())?)
    }

    pub fn mesh_data(&self) -> PipelineResult<MeshData> {
        let vertices = self
            .vertices
            .iter()
            .map(|v| PbrVertex::new(v.position, v.normal, v.tangent, v.uv))
            .collect::<Result<Vec<_>, _>>()?;
        if self.vertices.iter().any(|v| v.uv1.is_some()) {
            let uv1 = self
                .vertices
                .iter()
                .map(|v| v.uv1)
                .collect::<Option<Vec<_>>>()
                .ok_or("incomplete UV1")?;
            Ok(MeshData::pbr_uv1(&vertices, &uv1, &self.indices)?)
        } else {
            Ok(MeshData::pbr(&vertices, &self.indices)?)
        }
    }
}

impl crate::ImageBlobFormat {
    pub(crate) fn descriptor(self, width: u32, height: u32, levels: u32) -> ImageDesc {
        let mut desc = ImageDesc::rgba8(width, height);
        use sashiko_renderer::core::ImageFormat;
        desc.format = match self {
            Self::Bc1 => ImageFormat::Bc1RgbaUnorm,
            Self::Bc1Srgb => ImageFormat::Bc1RgbaSrgb,
            Self::Bc3 => ImageFormat::Bc3RgbaUnorm,
            Self::Bc3Srgb => ImageFormat::Bc3RgbaSrgb,
            Self::Rgba8 => ImageFormat::Rgba8Unorm,
            Self::Rgba8Srgb => ImageFormat::Rgba8Srgb,
            Self::Bc5 => ImageFormat::Bc5RgUnorm,
        };
        desc.mip_levels = levels;
        desc
    }
}

impl ImageBlob {
    /// The map's color interpretation is part of its compiled sampling plan.
    pub fn map_desc(
        &self,
        binding: &sashiko_renderer::material::graph::MapBinding,
    ) -> io::Result<ImageDesc> {
        use sashiko_renderer::material::graph::SampleKind;
        if self.format == crate::ImageBlobFormat::Bc5 && binding.needs_normal_z {
            return Err(invalid("XYZ normal map requires a blue channel"));
        }
        self.texture_desc(match binding.kind {
            SampleKind::Srgb => MaterialSlot::BaseColor,
            SampleKind::Normal => MaterialSlot::Normal,
            SampleKind::Linear => MaterialSlot::Orm,
        })
    }
    /// Check the stored transfer function against the material channel at load time.
    pub fn texture_desc(&self, slot: MaterialSlot) -> io::Result<ImageDesc> {
        if self.format.is_srgb() != slot.is_srgb()
            || (self.format == crate::ImageBlobFormat::Bc5 && slot != MaterialSlot::Normal)
        {
            return Err(invalid("image format does not match material slot"));
        }
        Ok(self
            .format
            .descriptor(self.width, self.height, self.mip_levels))
    }
}

/// Versioned authoring graph. The loader always derives operations, layouts and
/// shader keys locally. A distribution object cannot supply executable code.
#[derive(Clone, Debug)]
pub struct MaterialBlob {
    plan: LodPlan,
    lods: MaterialLods,
}
impl MaterialBlob {
    pub fn new(graph: MaterialGraph) -> io::Result<Self> {
        let plan = graph.plan_lods().map_err(invalid)?;
        Self::from_plan(plan)
    }
    pub fn from_plan(plan: LodPlan) -> io::Result<Self> {
        let lods = plan.compile().map_err(invalid)?;
        for t in lods.templates() {
            ArgumentLayout::for_template(t, MaterialProjection::Surface).map_err(invalid)?;
        }
        Ok(Self { plan, lods })
    }
    pub fn graph(&self) -> &MaterialGraph {
        self.plan.graph()
    }
    /// Drop the editable sources after lowering a runtime asset.
    pub fn into_lods(self) -> MaterialLods {
        self.lods
    }
    pub fn lods(&self) -> &MaterialLods {
        &self.lods
    }
    pub fn template(&self) -> &MaterialTemplate {
        self.lods.full()
    }
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        let mut out = MATERIAL.to_vec();
        serde_json::to_writer(&mut out, &self.plan).map_err(invalid)?;
        Ok(out)
    }
    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        let data = bytes
            .strip_prefix(MATERIAL)
            .ok_or_else(|| invalid("unknown material format, recook the asset"))?;
        Self::from_plan(serde_json::from_slice(data).map_err(invalid)?)
    }
}
