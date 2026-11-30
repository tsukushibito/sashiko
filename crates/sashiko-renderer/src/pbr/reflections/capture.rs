//! Independently streamable capture: BC6H_UF16 radiance at all seven roughness
//! levels, followed by the original level-zero radial depths in metres.
use super::ReflectionProbes;
use crate::pbr::bc6h;
use half::f16;
use sashiko_renderer_core::{ImageFormat, graph::GraphError};
use std::borrow::Cow;

const MAGIC: &[u8; 8] = b"RSPCAP01";
const HEADER: usize = MAGIC.len() + 4;
const WIDTH: usize = ReflectionProbes::WIDTH;
const DEPTH_TEXELS: usize = WIDTH * ReflectionProbes::HEIGHT;
const RGB_BYTES: usize = WIDTH * ReflectionProbes::SCENARIO_ROWS;

fn invalid() -> GraphError {
    GraphError::invalid_input("invalid reflection radiance or radial depth")
}

fn positive_floats(bytes: &[u8]) -> bool {
    bytes.as_chunks::<4>().0.iter().all(|&b| {
        let x = f32::from_le_bytes(b);
        x.is_finite() && x >= 0.
    })
}

impl ReflectionProbes {
    pub const RAW_CAPTURE_BYTES: usize = RGB_BYTES * 16;
    pub const CAPTURE_BYTES: usize = HEADER + RGB_BYTES + DEPTH_TEXELS * 4;

    /// Encode a single validated linear radiance atlas and exact level-zero depths.
    pub fn encode_capture(&self, depths: &[f32]) -> Result<Vec<u8>, GraphError> {
        if self.probes.len() != 1
            || self.scenarios != 1
            || self.format != ImageFormat::Rgba32Float
            || depths.len() != DEPTH_TEXELS
            || depths.iter().any(|&d| !d.is_finite() || d < 0.)
        {
            return Err(invalid());
        }
        let pixels = self.pixels.as_chunks::<16>().0;
        let rgb = |p: &[u8; 16]| {
            let channels = p.as_chunks::<4>().0;
            [0, 1, 2].map(|c| f32::from_le_bytes(channels[c]))
        };
        let peak = pixels.iter().flat_map(rgb).fold(0., f32::max);
        // Keep ordinary captures at unit scale. A power of two also preserves
        // HDR sources brighter than the largest finite BC6H endpoint.
        let mut scale = 1.;
        while peak / scale > f16::MAX.to_f32() {
            scale *= 2.;
        }
        let mut out = Vec::with_capacity(Self::CAPTURE_BYTES);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&scale.to_le_bytes());
        for rows in pixels.as_chunks::<{ 4 * WIDTH }>().0 {
            for x in (0..WIDTH).step_by(4) {
                let block = std::array::from_fn(|i| {
                    rgb(&rows[(i / 4) * WIDTH + x + i % 4])
                        .map(|f| f16::from_f32(f.abs() / scale).to_bits())
                });
                out.extend_from_slice(&bc6h::encode(&block));
            }
        }
        for depth in depths {
            out.extend_from_slice(&depth.to_le_bytes());
        }
        Ok(out)
    }

    /// Pixels for the interleaved streaming atlas. Legacy RGBA32F is borrowed.
    pub fn decode_capture(bytes: &[u8]) -> Result<Cow<'_, [u8]>, GraphError> {
        if bytes.len() == Self::RAW_CAPTURE_BYTES {
            return positive_floats(bytes)
                .then_some(Cow::Borrowed(bytes))
                .ok_or_else(invalid);
        }
        if bytes.len() != Self::CAPTURE_BYTES || !bytes.starts_with(MAGIC) {
            return Err(invalid());
        }
        let scale = f32::from_le_bytes(bytes[8..HEADER].try_into().unwrap());
        // Largest scale needed to fit any finite f32 into a finite half.
        if !(1.0..=2f32.powi(113)).contains(&scale) || scale.to_bits() & 0x7fffff != 0 {
            return Err(invalid());
        }
        let (rgb, depths) = bytes[HEADER..].split_at(RGB_BYTES);
        if !positive_floats(depths) {
            return Err(invalid());
        }
        let mut out = vec![0; Self::RAW_CAPTURE_BYTES];
        for (by, rows) in rgb.as_chunks::<{ 4 * WIDTH }>().0.iter().enumerate() {
            for (bx, &block) in rows.as_chunks::<16>().0.iter().enumerate() {
                if block[0] & 31 != 3 {
                    return Err(invalid());
                }
                for (i, color) in bc6h::decode(block).into_iter().enumerate() {
                    let pixel = (by * 4 + i / 4) * WIDTH + bx * 4 + i % 4;
                    let dst = &mut out[pixel * 16..][..16];
                    for (c, f) in color.into_iter().enumerate() {
                        dst[c * 4..][..4].copy_from_slice(&(f * scale).min(f32::MAX).to_le_bytes());
                    }
                    let alpha = if pixel < DEPTH_TEXELS {
                        depths[pixel * 4..][..4].try_into().unwrap()
                    } else {
                        1f32.to_le_bytes()
                    };
                    dst[12..].copy_from_slice(&alpha);
                }
            }
        }
        Ok(Cow::Owned(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pbr::ReflectionProbeDesc;

    #[test]
    fn capture_preserves_radial_depth_and_hdr_range() {
        let desc = ReflectionProbeDesc {
            position: [0.; 3],
            min: [-1.; 3],
            max: [1.; 3],
            blend_distance: 0.5,
        };
        let mut pixels = Vec::new();
        for i in 0..RGB_BYTES {
            let value = if (i / WIDTH / 4 + i % WIDTH / 4).is_multiple_of(2) {
                120_000.0_f32
            } else {
                0.125
            };
            for c in [value, value * 0.5, value * 0.25, 1.] {
                pixels.extend_from_slice(&c.to_le_bytes());
            }
        }
        assert!(matches!(
            ReflectionProbes::decode_capture(&pixels).unwrap(),
            Cow::Borrowed(_)
        ));
        let atlas = ReflectionProbes::new(vec![desc], 1, ImageFormat::Rgba32Float, pixels).unwrap();
        let depths: Vec<_> = (0..DEPTH_TEXELS).map(|i| i as f32 * 1.1234567).collect();
        let mut encoded = atlas.encode_capture(&depths).unwrap();
        let decoded = ReflectionProbes::decode_capture(&encoded).unwrap();
        for (i, (actual, original)) in decoded
            .as_chunks::<16>()
            .0
            .iter()
            .zip(atlas.pixels().as_chunks::<16>().0)
            .enumerate()
        {
            for (a, b) in actual[..12]
                .as_chunks::<4>()
                .0
                .iter()
                .zip(original.as_chunks::<4>().0)
            {
                let expected = f32::from_le_bytes(*b);
                assert!((f32::from_le_bytes(*a) - expected).abs() < expected * 0.02);
            }
            assert_eq!(
                actual[12..],
                depths.get(i).copied().unwrap_or(1.).to_le_bytes()
            );
        }
        drop(decoded);
        assert!(ReflectionProbes::decode_capture(&encoded[1..]).is_err());
        encoded[HEADER] = 0;
        assert!(ReflectionProbes::decode_capture(&encoded).is_err());
    }
}
