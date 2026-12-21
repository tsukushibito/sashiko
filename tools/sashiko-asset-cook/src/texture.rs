use crate::{
    Error,
    image::{self, ImageRole},
};
use sashiko_asset::{ImageBlobFormat, MaterialSlot};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

#[cfg(not(target_arch = "wasm32"))]
mod gpu;

#[derive(Clone, Copy)]
pub(crate) struct BatchLimits {
    pub working_bytes: u64,
    pub max_images: usize,
}

impl Default for BatchLimits {
    fn default() -> Self {
        Self {
            working_bytes: 128 * 1024 * 1024,
            max_images: usize::MAX,
        }
    }
}

#[derive(Default, Serialize)]
pub(crate) struct GpuTimings {
    pub submissions: usize,
    pub peak_working_bytes: u64,
    pub images_per_submission: BTreeMap<usize, usize>,
    pub readback_wait_s: f64,
}

pub(crate) struct Encoder {
    #[cfg(not(target_arch = "wasm32"))]
    gpu: Option<gpu::Gpu>,
    required: bool,
    pub fallback_reason: Option<String>,
    failed: std::sync::atomic::AtomicBool,
}

impl Encoder {
    pub fn cpu() -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            gpu: None,
            required: false,
            fallback_reason: None,
            failed: false.into(),
        }
    }

    pub fn select(batch: BatchLimits) -> Result<Self, Error> {
        let mode = std::env::var("SASHIKO_TEXTURE_ENCODER").unwrap_or_else(|_| "auto".into());
        Self::for_mode(&mode, batch)
    }

    fn for_mode(mode: &str, batch: BatchLimits) -> Result<Self, Error> {
        match mode {
            "cpu" => return Ok(Self::cpu()),
            "auto" | "gpu" => (),
            _ => return Err(format!("unknown SASHIKO_TEXTURE_ENCODER {mode}").into()),
        }
        #[cfg(not(target_arch = "wasm32"))]
        let reason = match gpu::Gpu::open(batch) {
            Ok(gpu) => {
                return Ok(Self {
                    gpu: Some(gpu),
                    required: mode == "gpu",
                    fallback_reason: None,
                    failed: false.into(),
                });
            }
            Err(reason) => reason,
        };
        #[cfg(target_arch = "wasm32")]
        let reason = "native GPU encoder unavailable";
        if mode == "gpu" {
            return Err(reason.into());
        }
        Ok(Self {
            fallback_reason: Some(reason.to_string()),
            ..Self::cpu()
        })
    }

    pub fn identity(&self) -> &str {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(gpu) = &self.gpu {
            return &gpu.identity;
        }
        "cpu-texpresso"
    }

    pub fn finish_gpu(&mut self) -> Result<Option<GpuTimings>, String> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(gpu) = &mut self.gpu {
            return gpu.finish().map(Some).inspect_err(|_| {
                self.failed
                    .store(true, std::sync::atomic::Ordering::Relaxed)
            });
        }
        Ok(None)
    }

    pub fn retry_on_cpu(&self) -> bool {
        !self.required && self.failed.load(std::sync::atomic::Ordering::Relaxed)
    }
}

pub(crate) const POLICY_FILE: &str = "texture-policy.json";

/// Reuse the same color transfer, normal normalization, mip generation and BC
/// encoder as scene import. Keep the index hash outside the replaceable pack.
pub(crate) fn cook_virtual(args: &[std::ffi::OsString]) -> Result<(), Error> {
    use sashiko_asset::vt::{ImageTiles, TilePack};
    let [input, output, role, codec, address, options @ ..] = args else {
        return Err(
            "vt INPUT OUTPUT (color|normal|orm) (auto|rgba8|bc1|bc3|bc5) (repeat|clamp) [--page-side 128|256]".into(),
        );
    };
    let side = match options {
        [] => 128,
        [flag, value] if flag == "--page-side" && value == "128" => 128,
        [flag, value] if flag == "--page-side" && value == "256" => 256,
        _ => return Err("expected --page-side 128 or --page-side 256".into()),
    };
    let role = match role.to_str() {
        Some("color") => ImageRole::Color,
        Some("normal") => ImageRole::Normal,
        Some("orm") => ImageRole::Orm,
        _ => return Err("invalid virtual image role".into()),
    };
    let codec: Codec = serde_json::from_value(serde_json::Value::String(
        codec.to_string_lossy().into_owned(),
    ))?;
    let recipe = ImageRecipe::for_role(role, codec).ok_or("invalid role for VT codec")?;
    let wrap = match address.to_str() {
        Some("repeat") => true,
        Some("clamp") => false,
        _ => return Err("invalid VT address mode".into()),
    };
    let blob = recipe.pixels(&fs::read(input)?, &Encoder::cpu(), |_, _| {})?;
    let source = ImageTiles::with_side(&blob, [wrap; 2], side)?;
    let digest = TilePack::cook(Path::new(output), &source)?;
    println!("{digest}");
    Ok(())
}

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

    /// Authored graphs specify normal orientation and reconstruction. Do not
    /// silently discard Z when the author requests a full XYZ normal.
    pub fn authored(
        &self,
        name: &str,
        kind: sashiko_material::SampleKind,
        needs_z: bool,
    ) -> Result<ImageRecipe, Error> {
        use sashiko_material::SampleKind;
        let (slot, role) = match kind {
            SampleKind::Srgb => (MaterialSlot::BaseColor, ImageRole::Color),
            SampleKind::Linear => (MaterialSlot::Orm, ImageRole::Orm),
            SampleKind::Normal => (MaterialSlot::Normal, ImageRole::Normal),
        };
        let codec = self
            .images
            .get(name)
            .or_else(|| self.roles.get(&slot))
            .copied()
            .unwrap_or(self.default);
        let codec = match (needs_z, codec) {
            (true, Codec::Auto) => Codec::Rgba8,
            (true, Codec::Bc5) => {
                return Err(format!("XYZ normal {name} requires three channels").into());
            }
            _ => codec,
        };
        ImageRecipe::for_role(role, codec)
            .ok_or_else(|| format!("incompatible codec for {name}").into())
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
        ImageRecipe::for_role(role, codec).ok_or_else(|| {
            format!(
                "incompatible {codec:?} encoding for {slot:?} in {}",
                model.display()
            )
            .into()
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub(crate) struct ImageRecipe {
    role: ImageRole,
    pub codec: Codec,
}

impl ImageRecipe {
    fn for_role(role: ImageRole, codec: Codec) -> Option<Self> {
        let codec = match (role, codec) {
            (ImageRole::Normal, Codec::Auto) => Codec::Bc5,
            (ImageRole::Normal, Codec::Bc1 | Codec::Bc3)
            | (ImageRole::Color | ImageRole::Orm, Codec::Bc5) => return None,
            _ => codec,
        };
        Some(Self { role, codec })
    }

    pub fn key(self) -> String {
        format!("{}-{:?}", self.role.name(), self.codec)
    }

    pub fn cook(self, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        self.cook_timed(bytes, &Encoder::cpu(), |_, _| {})
    }

    pub fn cook_timed(
        self,
        bytes: &[u8],
        backend: &Encoder,
        record: impl FnMut(&'static str, f64),
    ) -> Result<Vec<u8>, Error> {
        Ok(self.pixels(bytes, backend, record)?.encode()?)
    }

    // Keep virtual cooks in native mip form, without a temporary encoded
    // RIMAG file, a second payload allocation, and a decoder pass.
    fn pixels(
        self,
        bytes: &[u8],
        backend: &Encoder,
        mut record: impl FnMut(&'static str, f64),
    ) -> Result<sashiko_asset::ImageBlob, Error> {
        use std::time::Instant;
        let start = Instant::now();
        let image = image::decode(bytes)?;
        record("decode", start.elapsed().as_secs_f64());
        let start = Instant::now();
        let mut blob = image::pyramid(image.width, image.height, image.rgba, self.role, false);
        record("mips", start.elapsed().as_secs_f64());
        if self.codec == Codec::Rgba8 {
            return Ok(blob);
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
        if self.codec == Codec::Bc5 {
            // Match XYZ normalization before discarding the positive Z component.
            for p in blob.pixels.as_chunks_mut::<4>().0 {
                let n = glam::Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32) / 127.5 - 1.;
                let unit = n.normalize_or(glam::Vec3::Z);
                p[0] = ((unit.x + 1.) * 127.5).round() as u8;
                p[1] = ((unit.y + 1.) * 127.5).round() as u8;
            }
        }
        let cpu = || {
            let mut encoded = Vec::new();
            let mut pixels = blob.pixels.as_slice();
            for level in 0..blob.mip_levels {
                let w = (blob.width >> level).max(1) as usize;
                let h = (blob.height >> level).max(1) as usize;
                let (mip, rest) = pixels.split_at(w * h * 4);
                pixels = rest;
                let offset = encoded.len();
                encoded.resize(offset + encoder.compressed_size(w, h), 0);
                encoder.compress(mip, w, h, params, &mut encoded[offset..]);
            }
            encoded
        };
        #[cfg(not(target_arch = "wasm32"))]
        let encoded = if let Some(gpu) = &backend.gpu {
            gpu.encode(&mut blob, encoder).inspect_err(|_| {
                backend
                    .failed
                    .store(true, std::sync::atomic::Ordering::Relaxed)
            })?
        } else {
            cpu()
        };
        #[cfg(target_arch = "wasm32")]
        let encoded = cpu();
        record("bc_compress", start.elapsed().as_secs_f64());
        blob.pixels = encoded;
        blob.format = format;
        Ok(blob)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_selection_rejects_incompatible_virtual_and_conventional_encodings() {
        assert_eq!(
            ImageRecipe::for_role(ImageRole::Normal, Codec::Auto)
                .unwrap()
                .codec,
            Codec::Bc5
        );
        assert!(ImageRecipe::for_role(ImageRole::Normal, Codec::Bc1).is_none());
        assert!(ImageRecipe::for_role(ImageRole::Color, Codec::Bc5).is_none());
        assert!(ImageRecipe::for_role(ImageRole::Orm, Codec::Bc5).is_none());
    }

    #[test]
    fn partial_blocks_preserve_alpha_and_normal_channels_through_the_mip_tail() -> Result<(), Error>
    {
        check_partial_blocks(&Encoder::cpu())
    }

    #[test]
    #[ignore = "requires a hardware GPU BC encoder"]
    fn gpu_partial_blocks_preserve_alpha_and_normals() -> Result<(), Error> {
        check_partial_blocks(&Encoder::for_mode("gpu", BatchLimits::default())?)
    }

    fn check_partial_blocks(backend: &Encoder) -> Result<(), Error> {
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
            let image = sashiko_asset::ImageBlob::decode(
                &ImageRecipe { role, codec }.cook_timed(&png, backend, |_, _| {})?,
            )?;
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
