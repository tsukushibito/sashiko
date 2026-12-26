//! TextureInfo is also used inside extension objects that gltf-json does not
//! type-check. Resolve those indices explicitly, including transforms on normal/AO.
use super::{ImageRecipe, ImageRole, Result, TexturePolicy};
use sashiko_asset::MaterialSlot;
use sashiko_material as ir;
use sashiko_renderer_pbr::core::program::{AddressMode, FilterMode, MipFilter, SamplerDescriptor};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Info {
    index: usize,
    #[serde(default)]
    tex_coord: u8,
    extensions: Option<TextureExtensions>,
    scale: Option<f32>,
}

#[derive(Deserialize)]
struct TextureExtensions {
    #[serde(rename = "KHR_texture_transform")]
    transform: Option<Transform>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Transform {
    offset: Option<[f32; 2]>,
    scale: Option<[f32; 2]>,
    rotation: Option<f32>,
    tex_coord: Option<u8>,
}

fn sampler(s: gltf::texture::Sampler<'_>) -> Result<ir::Sampler> {
    let s = SamplerDescriptor::from_gltf(
        Some(s.wrap_s().as_gl_enum()),
        Some(s.wrap_t().as_gl_enum()),
        s.mag_filter().map(|f| f.as_gl_enum()),
        s.min_filter().map(|f| f.as_gl_enum()),
    )?;
    let address = |v| match v {
        AddressMode::Repeat => ir::Address::Repeat,
        AddressMode::ClampToEdge => ir::Address::Clamp,
        AddressMode::MirroredRepeat => ir::Address::Mirror,
    };
    let filter = |v| match v {
        FilterMode::Nearest => ir::Filter::Nearest,
        FilterMode::Linear => ir::Filter::Linear,
    };
    Ok(ir::Sampler {
        u: address(s.wrap_u),
        v: address(s.wrap_v),
        min: filter(s.min_filter),
        mag: filter(s.mag_filter),
        mip: match s.mip_filter {
            MipFilter::Linear => Some(ir::Filter::Linear),
            MipFilter::Nearest => Some(ir::Filter::Nearest),
            MipFilter::None => None,
        },
    })
}

pub(super) struct Ports<'a> {
    pub document: &'a gltf::Document,
    pub policy: &'a TexturePolicy,
    pub model: &'a Path,
    pub images: Vec<(usize, ImageRecipe)>,
}
impl Ports<'_> {
    fn bind(&mut self, info: &Info, slot: MaterialSlot) -> Result<(ir::Texture, ImageRecipe)> {
        let texture = self
            .document
            .textures()
            .nth(info.index)
            .ok_or_else(|| format!("missing material texture {}", info.index))?;
        let mut uv = ir::Uv {
            set: info.tex_coord,
            ..Default::default()
        };
        if let Some(t) = info.extensions.as_ref().and_then(|e| e.transform.as_ref()) {
            uv.offset = t.offset.unwrap_or(uv.offset);
            uv.scale = t.scale.unwrap_or(uv.scale);
            uv.rotation = t.rotation.unwrap_or(0.);
            uv.set = t.tex_coord.unwrap_or(uv.set);
        }
        let role = match slot {
            MaterialSlot::BaseColor | MaterialSlot::Emissive => ImageRole::Color,
            MaterialSlot::Normal => ImageRole::Normal,
            MaterialSlot::Orm => ImageRole::Orm,
        };
        let recipe = self
            .policy
            .select(self.model, texture.source(), slot, role)?;
        let key = (texture.source().index(), recipe);
        let index = self
            .images
            .iter()
            .position(|v| *v == key)
            .unwrap_or_else(|| {
                self.images.push(key);
                self.images.len() - 1
            });
        Ok((
            ir::Texture {
                image: index.to_string(),
                uv,
                sampler: sampler(texture.sampler())?,
            },
            recipe,
        ))
    }

    pub fn map(&mut self, info: Option<Info>, slot: MaterialSlot) -> Result<Option<ir::Texture>> {
        info.map(|v| self.bind(&v, slot).map(|p| p.0)).transpose()
    }
    pub fn normal(&mut self, info: Option<Info>) -> Result<Option<ir::NormalMap>> {
        let Some(info) = info else { return Ok(None) };
        let (texture, recipe) = self.bind(&info, MaterialSlot::Normal)?;
        Ok(Some(ir::NormalMap {
            texture,
            scale: ir::Factor::Value(info.scale.unwrap_or(1.)),
            encoding: if recipe.codec == crate::texture::Codec::Bc5 {
                ir::NormalEncoding::Xy
            } else {
                ir::NormalEncoding::Xyz
            },
        }))
    }
}
