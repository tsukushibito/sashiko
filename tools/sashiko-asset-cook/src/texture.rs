use crate::{
    Error,
    image::{self, ImageRole},
};
use sashiko_asset::{ImageBlobFormat, MaterialSlot};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

pub(crate) const POLICY_FILE: &str = "texture-policy.json";

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Codec {
    #[default]
    Auto,
    Rgba8,
    Bc1,
    Bc3,
    Bc5,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct TexturePolicy {
    #[serde(skip)]
    pub diffuse: crate::diffuse::Policy,
    default: Codec,
    roles: BTreeMap<MaterialSlot, Codec>,
    images: BTreeMap<String, Codec>,
}

impl TexturePolicy {
    pub fn load(root: &Path) -> Result<Self, Error> {
        match fs::read(root.join(POLICY_FILE)) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn select(
        &self,
        model: &Path,
        image: gltf::Image<'_>,
        slot: MaterialSlot,
        role: ImageRole,
    ) -> Result<ImageRecipe, Error> {
        let by_role = self.roles.get(&slot).copied().unwrap_or(self.default);
        let codec = if self.images.is_empty() {
            by_role
        } else {
            let key = match image.source() {
                gltf::image::Source::Uri { uri, .. } => {
                    crate::inputs::normalized(model, &crate::gltf::decode_uri(uri)?)?
                        .to_string_lossy()
                        .replace('\\', "/")
                }
                gltf::image::Source::View { .. } => format!(
                    "{}#image:{}",
                    model.to_string_lossy().replace('\\', "/"),
                    image.index()
                ),
            };
            self.images.get(&key).copied().unwrap_or(by_role)
        };
        let codec = match (role, codec) {
            (ImageRole::Normal, Codec::Auto) => Codec::Bc5,
            (ImageRole::Normal, Codec::Bc1 | Codec::Bc3)
            | (ImageRole::Color | ImageRole::Orm, Codec::Bc5) => {
                return Err(format!(
                    "incompatible {codec:?} encoding for {slot:?} in {}",
                    model.display()
                )
                .into());
            }
            _ => codec,
        };
        Ok(ImageRecipe { role, codec })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub(crate) struct ImageRecipe {
    role: ImageRole,
    pub codec: Codec,
}

impl ImageRecipe {
    pub fn key(self) -> String {
        format!("{}-{:?}", self.role.name(), self.codec)
    }

    pub fn cook(self, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        self.cook_timed(bytes, |_, _| {})
    }

    pub fn cook_timed(
        self,
        bytes: &[u8],
        mut record: impl FnMut(&'static str, f64),
    ) -> Result<Vec<u8>, Error> {
        use std::time::Instant;
        let start = Instant::now();
        let image = image::decode(bytes)?;
        record("decode", start.elapsed().as_secs_f64());
        let start = Instant::now();
        let mut blob = image::pyramid(image.width, image.height, image.rgba, self.role, false);
        record("mips", start.elapsed().as_secs_f64());
        if self.codec == Codec::Rgba8 {
            return Ok(blob.encode()?);
        }
        let start = Instant::now();
        let has_alpha = || blob.pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 255);
        let codec = match self.codec {
            Codec::Auto if has_alpha() => Codec::Bc3,
            Codec::Auto => Codec::Bc1,
            Codec::Bc1 if has_alpha() => {
                return Err("BC1 requires opaque input; select auto, BC3 or RGBA8".into());
            }
            codec => codec,
        };
        let srgb = blob.format.is_srgb();
        use texpresso::Format;
        let (encoder, format) = match codec {
            Codec::Bc5 => (Format::Bc5, ImageBlobFormat::Bc5),
            Codec::Bc1 => (
                Format::Bc1,
                if srgb {
                    ImageBlobFormat::Bc1Srgb
                } else {
                    ImageBlobFormat::Bc1
                },
            ),
            Codec::Bc3 => (
                Format::Bc3,
                if srgb {
                    ImageBlobFormat::Bc3Srgb
                } else {
                    ImageBlobFormat::Bc3
                },
            ),
            Codec::Auto | Codec::Rgba8 => unreachable!(),
        };
        let params = texpresso::Params {
            weights: if srgb {
                texpresso::COLOUR_WEIGHTS_PERCEPTUAL
            } else {
                texpresso::COLOUR_WEIGHTS_UNIFORM
            },
            ..Default::default()
        };
        let mut encoded = Vec::new();
        let mut pixels = blob.pixels.as_mut_slice();
        for level in 0..blob.mip_levels {
            let w = (blob.width >> level).max(1) as usize;
            let h = (blob.height >> level).max(1) as usize;
            let (mip, rest) = pixels.split_at_mut(w * h * 4);
            pixels = rest;
            if self.codec == Codec::Bc5 {
                // Match XYZ normalization before discarding the positive Z component.
                for p in mip.as_chunks_mut::<4>().0 {
                    let n = glam::Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32) / 127.5 - 1.;
                    let unit = n.normalize_or(glam::Vec3::Z);
                    p[0] = ((unit.x + 1.) * 127.5).round() as u8;
                    p[1] = ((unit.y + 1.) * 127.5).round() as u8;
                }
            }
            let offset = encoded.len();
            encoded.resize(offset + encoder.compressed_size(w, h), 0);
            encoder.compress(mip, w, h, params, &mut encoded[offset..]);
        }
        record("bc_compress", start.elapsed().as_secs_f64());
        blob.pixels = encoded;
        blob.format = format;
        Ok(blob.encode()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_blocks_preserve_alpha_and_normal_channels_through_the_mip_tail() -> Result<(), Error>
    {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, 7, 3);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header()?;
        let pixels: Vec<u8> = (0..21)
            .flat_map(|i| [128, 204, 230, if i % 7 < 4 { 0 } else { 192 }])
            .collect();
        writer.write_image_data(&pixels)?;
        drop(writer);
        for (role, codec, decoder) in [
            (ImageRole::Color, Codec::Auto, texpresso::Format::Bc3),
            (ImageRole::Normal, Codec::Bc5, texpresso::Format::Bc5),
        ] {
            let image = sashiko_asset::ImageBlob::decode(&ImageRecipe { role, codec }.cook(&png)?)?;
            assert_eq!(
                (
                    image.width,
                    image.height,
                    image.mip_levels,
                    image.pixels.len()
                ),
                (7, 3, 3, 64)
            );
            let mut payload = image.pixels.as_slice();
            for (w, h) in [(7, 3), (3, 1), (1, 1)] {
                let (level, rest) = payload.split_at(decoder.compressed_size(w, h));
                payload = rest;
                let mut rgba = vec![0; w * h * 4];
                decoder.decompress(level, w, h, &mut rgba);
                for (index, p) in rgba.as_chunks::<4>().0.iter().enumerate() {
                    if codec == Codec::Bc5 {
                        assert!(p[0].abs_diff(128) <= 1 && p[1].abs_diff(204) <= 1);
                    } else if w == 7 {
                        assert_eq!(p[3], pixels[index * 4 + 3]);
                    }
                }
            }
            assert!(payload.is_empty());
        }
        Ok(())
    }
}
