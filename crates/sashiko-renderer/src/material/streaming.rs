//! A material pins its image registration, but uses the current scheduled
//! contents of that same registration when it is imported into a new Graph.
//! Only the owner of the publisher may advance the revision between graphs.
use super::{GraphError, ImportImage, MaterialTexture, definition};
use sashiko_renderer_core::ImageFormat;
use std::sync::{Arc, RwLock};

#[derive(Clone, Debug)]
pub struct StreamingImage(Arc<RwLock<ImportImage>>);

impl StreamingImage {
    pub fn new(image: &ImportImage) -> Result<Self, GraphError> {
        definition::check_texture(image)?;
        if image.desc().mip_levels != 1 || !image.is_mip_initialized(0) {
            return Err(GraphError::invalid_input(
                "streaming atlas must be initialized",
            ));
        }
        Ok(Self(Arc::new(RwLock::new(image.clone()))))
    }

    pub(crate) fn shares_registration(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub fn snapshot(&self) -> ImportImage {
        self.0.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Call on the submission thread after an accepted write, before building
    /// another view. This never changes the token in an already-built Graph.
    pub fn publish(&mut self, image: &ImportImage) -> Result<(), GraphError> {
        let mut old = self.0.write().unwrap_or_else(|e| e.into_inner());
        if old.key() != image.key()
            || old.desc() != image.desc()
            || image.revision() < old.revision()
            || !image.is_mip_initialized(0)
        {
            return Err(GraphError::invalid_input(
                "invalid streaming image revision",
            ));
        }
        *old = image.clone();
        Ok(())
    }
}

// The low three bits select the format in virtual_texture.hlsli.
const BC5: u8 = 5;
impl MaterialTexture {
    pub(super) fn is_virtual_bc5(&self) -> bool {
        matches!(&self.image, super::TextureImage::Atlas(_, tag) if tag & 7 == BC5)
    }

    /// Software atlas with 128² slots, a four-texel border and an embedded
    /// page directory. Addressing occurs before translation into the atlas.
    pub fn virtual_image(atlas: StreamingImage, repeat: [bool; 2]) -> Result<Self, GraphError> {
        use ImageFormat::*;
        let d = atlas.snapshot().desc();
        let kind = match d.format {
            Rgba8Unorm => 1,
            Rgba8Srgb => 2,
            Bc1RgbaUnorm | Bc3RgbaUnorm => 3,
            Bc1RgbaSrgb | Bc3RgbaSrgb => 4,
            Bc5RgUnorm => BC5,
            _ => {
                return Err(GraphError::invalid_input(
                    "unsupported virtual material format",
                ));
            }
        };
        if !d.width.is_multiple_of(128) || d.height <= 128 {
            return Err(GraphError::invalid_input("invalid virtual image extent"));
        }
        let tag = kind | (u8::from(repeat[0]) << 3) | (u8::from(repeat[1]) << 4);
        Ok(Self {
            image: super::TextureImage::Atlas(atlas, tag),
            mips: 0..1,
        })
    }
}
