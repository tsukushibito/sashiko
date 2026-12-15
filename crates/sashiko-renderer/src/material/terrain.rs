//! Terrain specializes the opaque PBR material at creation. It keeps the
//! standard four sampled images and 64-byte inline material uniform.
use super::*;
use sashiko_renderer_core::ImageFormat;

/// Each atlas is a 4 x 2 grid with a wrapped 1/32 border per cell. Each
/// influence page is two square RGBA8 planes stacked vertically, one
/// channel per material. Transforms convert unwrapped detail UV to a
/// single physical plane (scale.xy, translation.xy).
pub struct TerrainParams {
    pub albedo: ImportImage,
    pub normal_roughness: ImportImage,
    pub page: ImportImage,
    pub root: ImportImage,
    pub page_uv: [f32; 4],
    pub root_uv: [f32; 4],
    pub gutter: u8,
    pub normal_strength: f32,
    /// Display the page's first three channels as a linear color overlay.
    pub visualize: bool,
}

impl Materials {
    pub fn create_terrain(&mut self, params: TerrainParams) -> Result<MaterialHandle, GraphError> {
        let TerrainParams {
            albedo,
            normal_roughness,
            page,
            root,
            page_uv,
            root_uv,
            gutter,
            normal_strength,
            visualize,
        } = params;
        let (a, n, p, r) = (
            albedo.desc(),
            normal_roughness.desc(),
            page.desc(),
            root.desc(),
        );
        if a.format != ImageFormat::Rgba8Srgb
            || n.format != ImageFormat::Rgba8Unorm
            || a.width != n.width
            || a.height != n.height
            || a.width != a.height.saturating_mul(2)
            || !a.width.is_multiple_of(4)
            || a.mip_levels != n.mip_levels
            || p.format != ImageFormat::Rgba8Unorm
            || p != r
            || p.height != p.width.saturating_mul(2)
            || p.mip_levels != 1
            || u32::from(gutter) * 2 >= p.width
            || gutter == 0
            || !normal_strength.is_finite()
            || normal_strength < 0.
            || [page_uv, root_uv]
                .iter()
                .any(|v| v[0] <= 0. || v[1] <= 0. || v.iter().any(|n| !n.is_finite()))
        {
            return Err(GraphError::invalid_input(
                "invalid terrain atlas or virtual page",
            ));
        }
        let mut bytes = [0; crate::passes::pbr::MATERIAL_BYTES];
        let side = p.width as f32;
        let constants = page_uv
            .into_iter()
            .chain(root_uv)
            .chain([f32::from(gutter) / side, normal_strength, side, 0.])
            .map(f32::to_bits)
            .chain([0, 1, if visualize { 4 } else { 3 }, 0]);
        for (dest, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(constants) {
            *dest = word.to_le_bytes();
        }
        let material = PbrMaterial::from_source(
            PbrSource::Inline(bytes),
            MaterialMode::Standard(AlphaMode::Opaque),
            MaterialTextures {
                base_color: Some(albedo.into()),
                normal: Some(normal_roughness.into()),
                orm: Some(page.into()),
                emissive: Some(root.into()),
            },
            MaterialSamplers::default(),
        )?;
        Ok(self.insert(Arc::new(MaterialInstance::Pbr(material))))
    }
}
