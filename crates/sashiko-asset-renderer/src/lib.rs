//! Standard renderer conversions for cooked equipment.
use sashiko_asset::{
    BlobRef, Digest, ImageBlob, ImageBlobFormat, MaterialSlot, MeshBlob, ObjectBytes, ObjectStore,
    Primitive,
};
pub mod model;
pub mod scene;
pub mod vt;
use sashiko_renderer_pbr::{
    PipelineResult, core::graph::ImageDesc, mesh::MeshData, pbr::PbrVertex,
};
use std::io;

fn invalid(message: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub trait RenderMesh {
    fn local_bounds(&self) -> PipelineResult<sashiko_renderer_pbr::pbr::Bounds>;
    fn mesh_data(&self) -> PipelineResult<MeshData>;
}
impl RenderMesh for MeshBlob {
    fn local_bounds(&self) -> PipelineResult<sashiko_renderer_pbr::pbr::Bounds> {
        let mut min = glam::Vec3::splat(f32::INFINITY);
        let mut max = -min;
        for vertex in &self.vertices {
            let position = glam::Vec3::from(vertex.position);
            min = min.min(position);
            max = max.max(position);
        }
        Ok(sashiko_renderer_pbr::pbr::Bounds::new(
            min.into(),
            max.into(),
        )?)
    }

    fn mesh_data(&self) -> PipelineResult<MeshData> {
        surface(self, None, self.vertices.iter().any(|v| v.uv1.is_some()))
    }
}

fn surface(
    mesh: &MeshBlob,
    skin: Option<&sashiko_asset::SkinBlob>,
    wide: bool,
) -> PipelineResult<MeshData> {
    let vertices = mesh
        .vertices
        .iter()
        .map(|v| PbrVertex::new(v.position, v.normal, v.tangent, v.uv))
        .collect::<Result<Vec<_>, _>>()?;
    let weights: Vec<_> = skin
        .into_iter()
        .flat_map(|s| &s.influences)
        .map(|v| sashiko_renderer_pbr::mesh::JointWeights {
            joints: v.joints,
            weights: v.weights,
        })
        .collect();
    if wide {
        let uv1 = mesh
            .vertices
            .iter()
            .map(|v| v.uv1)
            .collect::<Option<Vec<_>>>()
            .ok_or("incomplete UV1")?;
        if let Some(skin) = skin {
            return Ok(MeshData::skinned_surface_uv1(
                &vertices,
                &uv1,
                &mesh.indices,
                skin.joints.len(),
                &weights,
            )?);
        }
        Ok(MeshData::surface_uv1(&vertices, &uv1, &mesh.indices)?)
    } else if let Some(skin) = skin {
        Ok(MeshData::skinned_surface(
            &vertices,
            &mesh.indices,
            skin.joints.len(),
            &weights,
        )?)
    } else {
        Ok(MeshData::surface(&vertices, &mesh.indices)?)
    }
}

pub(crate) trait TextureFormat {
    fn descriptor(self, width: u32, height: u32, levels: u32) -> ImageDesc;
}
impl TextureFormat for crate::ImageBlobFormat {
    fn descriptor(self, width: u32, height: u32, levels: u32) -> ImageDesc {
        let mut desc = ImageDesc::rgba8(width, height);
        use sashiko_renderer_pbr::core::ImageFormat;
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

pub trait RenderImage {
    /// The map's color interpretation is part of its compiled sampling plan.
    fn map_desc(&self, binding: &sashiko_material::MapBinding) -> io::Result<ImageDesc>;
    /// Check the stored transfer function against the material channel at load time.
    fn texture_desc(&self, slot: MaterialSlot) -> io::Result<ImageDesc>;
}
impl RenderImage for ImageBlob {
    fn map_desc(&self, binding: &sashiko_material::MapBinding) -> io::Result<ImageDesc> {
        use sashiko_material::SampleKind;
        if self.format == crate::ImageBlobFormat::Bc5 && binding.needs_normal_z {
            return Err(invalid("XYZ normal map requires a blue channel"));
        }
        self.texture_desc(match binding.kind {
            SampleKind::Srgb => MaterialSlot::BaseColor,
            SampleKind::Normal => MaterialSlot::Normal,
            SampleKind::Linear => MaterialSlot::Orm,
        })
    }
    fn texture_desc(&self, slot: MaterialSlot) -> io::Result<ImageDesc> {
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
