use super::LightmapPage;
use sashiko_renderer_core::{
    ImageFormat,
    graph::{GraphError, ImageDesc},
};
use std::borrow::Cow;

/// Device upload views of one validated surface page. Each auxiliary texel carries one
/// little-endian word; only the tail of its final row may need zero padding.
pub struct LightmapUpload<'a> {
    pub irradiance: (ImageDesc, Cow<'a, [u8]>),
    pub auxiliary: Option<(ImageDesc, Cow<'a, [u8]>)>,
}

pub fn compact_auxiliary_desc(bytes: usize) -> Result<ImageDesc, GraphError> {
    let words = bytes / 4;
    if !bytes.is_multiple_of(4) || !(1..=16384 * 16384).contains(&words) {
        return Err(GraphError::invalid_input(
            "invalid compact surface word count",
        ));
    }
    let words = words as u32;
    // Near-square dimensions use the portable 2D extent efficiently; only the final
    // row may be partial. The power-of-two width also simplifies addressing on the GPU.
    let width = words.isqrt().next_power_of_two();
    Ok(ImageDesc::rgba8(width, words.div_ceil(width)))
}

impl LightmapPage {
    pub fn compact_image_descs(&self) -> Result<Option<(ImageDesc, ImageDesc)>, GraphError> {
        let Some(page) = self.compact() else {
            return Ok(None);
        };
        let [width, height] = self.extent();
        Ok(Some((
            ImageDesc::texture_2d(width, height, ImageFormat::Bc6hRgbUfloat),
            compact_auxiliary_desc(page.auxiliary.len())?,
        )))
    }

    pub fn upload_images(&self, compact_supported: bool) -> Result<LightmapUpload<'_>, GraphError> {
        if compact_supported
            && let Some(page) = self.compact()
            && let Some((rgb, aux)) = self.compact_image_descs()?
        {
            let len = aux
                .byte_len()
                .ok_or_else(|| GraphError::invalid_input("compact surface image size overflow"))?;
            let data = if len == page.auxiliary.len() as u64 {
                Cow::Borrowed(page.auxiliary)
            } else {
                let mut padded = Vec::with_capacity(len as usize);
                padded.extend_from_slice(page.auxiliary);
                padded.resize(len as usize, 0);
                Cow::Owned(padded)
            };
            return Ok(LightmapUpload {
                irradiance: (rgb, Cow::Borrowed(page.bc6h)),
                auxiliary: Some((aux, data)),
            });
        }
        Ok(LightmapUpload {
            irradiance: (self.image_desc(), self.rgba32f_for_upload()),
            auxiliary: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auxiliary_rows_preserve_words_and_device_extent_limits() {
        for words in [1, 45, 1024, 1025, 16777217, 16384 * 16384] {
            let image = compact_auxiliary_desc(words * 4).unwrap();
            assert!(image.width <= 16384 && image.height <= 16384);
            assert!((image.width * image.height) as usize >= words);
            assert!(((image.width * (image.height - 1)) as usize) < words);
        }
        assert!(compact_auxiliary_desc(0).is_err());
        assert!(compact_auxiliary_desc(7).is_err());
    }
}
