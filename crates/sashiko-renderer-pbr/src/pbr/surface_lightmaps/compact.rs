use super::{GraphError, SurfacePageRecord, invalid};
use crate::pbr::bc6h;
use half::f16;

const CONSTANT: u32 = 0xf000_0000;
const ADDRESS_MASK: u32 = 0x0fff_ffff;
// Even the largest decoded BC6H value must remain finite after scaling.
pub(super) const MAX_SCALE_EXPONENT: u32 = 112;

/// Borrowed native BC6H_UF16 irradiance and its little-endian u32 lookup buffer.
/// The image is tightly packed in row-major 4x4 blocks with one mip level.
#[derive(Clone, Copy)]
pub struct CompactSurfacePage<'a> {
    pub bc6h: &'a [u8],
    pub auxiliary: &'a [u8],
}

fn word(bytes: &[u8], index: usize) -> u32 {
    u32::from_le_bytes(bytes[index * 4..][..4].try_into().unwrap())
}

fn raw_float(bytes: &[u8], index: usize) -> f32 {
    f32::from_bits(word(bytes, index))
}

fn encode_tile(tile: &[u32; 64], aux: &mut Vec<u32>) -> u32 {
    if tile.iter().all(|m| *m == tile[0]) {
        return CONSTANT | tile[0];
    }
    let base = aux.len() as u32;
    let mut colors = [0; 16];
    let mut count = 0;
    let mut indices = [0u32; 64];
    for (&mask, index) in tile.iter().zip(&mut indices) {
        if let Some(i) = colors[..count].iter().position(|m| *m == mask) {
            *index = i as u32;
        } else if count < colors.len() {
            colors[count] = mask;
            *index = count as u32;
            count += 1;
        } else {
            // Four 24-bit masks occupy exactly three words, even at tile ends.
            for m in tile.as_chunks::<4>().0 {
                aux.extend([
                    m[0] | m[1] << 24,
                    m[1] >> 8 | m[2] << 16,
                    m[2] >> 16 | m[3] << 8,
                ]);
            }
            return base;
        }
    }
    let bits = match count {
        2 => 1,
        3..=4 => 2,
        _ => 4,
    };
    aux.extend_from_slice(&colors[..1 << bits]);
    for group in indices.chunks_exact(32 / bits) {
        aux.push(
            group
                .iter()
                .enumerate()
                .fold(0, |packed, (i, channel)| packed | channel << (i * bits)),
        );
    }
    base | (bits as u32) << 28
}

impl SurfacePageRecord {
    /// Convert a baked, validated interleaved image into its storage/GPU format.
    /// Scale RGB by a shared power of two. Preserve RGBA32F when the compact
    /// representation cannot safely encode the page or would increase its size.
    pub fn encode_compact(mut self, bytes: Vec<u8>) -> Result<(Self, Vec<u8>), GraphError> {
        if self.compact
            || bytes.len() as u64 != self.byte_len
            || self.sha256 != sha2::Sha256::digest(&bytes).as_slice()
        {
            return Err(invalid());
        }
        self.check_payload(&bytes)?;
        let start = 1 + self.placements.len() * 2;
        let width = self.extent[0] as usize;
        let height = self.extent[1] as usize;
        if !width.is_multiple_of(4) {
            return Ok((self, bytes));
        }
        let peak = bytes[start * 16..]
            .as_chunks::<16>()
            .0
            .iter()
            .map(|p| raw_float(p, 0).max(raw_float(p, 1)).max(raw_float(p, 2)))
            .fold(0., f32::max);
        let mut exponent = 0;
        let mut scale = 1.;
        while peak > f16::MAX.to_f32() * scale {
            if exponent == MAX_SCALE_EXPONENT {
                return Ok((self, bytes));
            }
            exponent += 1;
            scale *= 2.;
        }
        let inverse_scale = 1. / scale;
        let padded = height.next_multiple_of(4);
        let mut output = Vec::with_capacity(width * padded);
        for by in (0..padded).step_by(4) {
            for bx in (0..width).step_by(4) {
                let mut samples = [[0; 3]; 16];
                for (i, rgb) in samples.iter_mut().enumerate() {
                    let pixel = (by + i / 4) * width + bx + i % 4;
                    if (start..width * height).contains(&pixel) {
                        let alpha = raw_float(&bytes, pixel * 4 + 3);
                        if alpha > 16_777_215. || alpha.fract() != 0. {
                            return Ok((self, bytes));
                        }
                        for (c, bits) in rgb.iter_mut().enumerate() {
                            let f = raw_float(&bytes, pixel * 4 + c);
                            *bits = f16::from_f32(f.abs() * inverse_scale).to_bits();
                        }
                    }
                }
                output.extend_from_slice(&bc6h::encode(&samples));
            }
        }
        let tile_width = width.div_ceil(8);
        let tile_height = padded.div_ceil(8);
        let mut aux: Vec<u32> = (0..start * 4)
            .map(|i| raw_float(&bytes, i) as u32)
            .collect();
        // Bits 0..1 retain the reflection and directional-visibility flags.
        aux[3] |= exponent << 2;
        aux.resize(start * 4 + tile_width * tile_height, 0);
        for y in 0..tile_height {
            for x in 0..tile_width {
                let masks = std::array::from_fn(|i| {
                    let px = x * 8 + i % 8;
                    let py = y * 8 + i / 8;
                    let at = py * width + px;
                    if px < width && py < height && at >= start {
                        raw_float(&bytes, at * 4 + 3) as u32
                    } else {
                        0
                    }
                });
                if aux.len() > ADDRESS_MASK as usize {
                    return Ok((self, bytes));
                }
                let desc = encode_tile(&masks, &mut aux);
                aux[start * 4 + y * tile_width + x] = desc;
            }
        }
        if output.len() + aux.len() * 4 >= bytes.len() {
            return Ok((self, bytes));
        }
        output.extend(aux.into_iter().flat_map(u32::to_le_bytes));
        self.extent[1] = padded as u32;
        self.compact = true;
        self.byte_len = output.len() as u64;
        self.sha256 = sha2::Sha256::digest(&output).into();
        Ok((self, output))
    }
}

use sha2::Digest as _;

impl<'a> CompactSurfacePage<'a> {
    pub(super) fn split(extent: [u32; 2], bytes: &'a [u8]) -> Option<Self> {
        let [w, h] = extent;
        if !w.is_multiple_of(4) || !h.is_multiple_of(4) {
            return None;
        }
        let (bc6h, auxiliary) = bytes.split_at_checked((w * h) as usize)?;
        Some(Self { bc6h, auxiliary })
    }
    /// Establish all GPU fetch bounds before the immutable page can be uploaded.
    pub(super) fn validate(self, record: &SurfacePageRecord) -> Result<(), GraphError> {
        let aux = self.auxiliary;
        let [w, h] = record.extent;
        let header_words = (1 + 2 * record.placements.len()) * 4;
        let tile_count = (w.div_ceil(8) * h.div_ceil(8)) as usize;
        let mut next = header_words + tile_count;
        if !aux.len().is_multiple_of(4)
            || next > aux.len() / 4
            || self.bc6h.as_chunks::<16>().0.iter().any(|b| b[0] & 31 != 3)
        {
            return Err(invalid());
        }
        record.check_metadata(|at| Ok(word(aux, at) as usize))?;
        for n in 0..tile_count {
            let desc = word(aux, header_words + n);
            let mode = desc >> 28;
            if mode == 15 && desc & 0x0f00_0000 == 0 {
                continue;
            }
            if (desc & ADDRESS_MASK) as usize != next {
                return Err(invalid());
            }
            let size = match mode {
                0 => 48,
                1 | 2 | 4 => (1 << mode) + mode as usize * 2,
                _ => return Err(invalid()),
            };
            if size > aux.len() / 4 - next {
                return Err(invalid());
            }
            if mode != 0 && (next..next + (1 << mode)).any(|i| word(aux, i) > 0x00ff_ffff) {
                return Err(invalid());
            }
            next += size;
        }
        if next != aux.len() / 4 {
            return Err(invalid());
        }
        Ok(())
    }

    fn mask(self, descriptor: u32, i: usize) -> u32 {
        let mode = descriptor >> 28;
        let base = (descriptor & ADDRESS_MASK) as usize;
        let words = self.auxiliary;
        match mode {
            15 => descriptor & 0x00ff_ffff,
            0 => {
                let bit = 24 * i;
                let at = base + bit / 32;
                let shift = bit % 32;
                let mut value = word(words, at) >> shift;
                if shift > 8 {
                    value |= word(words, at + 1) << (32 - shift);
                }
                value & 0x00ff_ffff
            }
            bits => {
                let bit = i * bits as usize;
                let packed = word(words, base + (1 << bits) + bit / 32);
                let entry = (packed >> (bit % 32)) & ((1 << bits) - 1);
                word(words, base + entry as usize)
            }
        }
    }

    pub(super) fn expand(self, extent: [u32; 2]) -> Vec<u8> {
        let [width, height] = extent.map(|v| v as usize);
        let start = word(self.auxiliary, 2) as usize;
        let flags = word(self.auxiliary, 3);
        let scale = 2f32.powi((flags >> 2) as i32);
        let mut bytes = vec![0; width * height * 16];
        for (i, target) in bytes[..start * 16]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            let value = if i == 3 {
                flags & 3
            } else {
                word(self.auxiliary, i)
            };
            target.copy_from_slice(&(value as f32).to_le_bytes());
        }
        for (block_index, block) in self.bc6h.as_chunks::<16>().0.iter().enumerate() {
            let bx = block_index % (width / 4) * 4;
            let by = block_index / (width / 4) * 4;
            let descriptor = word(
                self.auxiliary,
                start * 4 + by / 8 * width.div_ceil(8) + bx / 8,
            );
            for (i, rgb) in bc6h::decode(*block).into_iter().enumerate() {
                let x = bx + i % 4;
                let y = by + i / 4;
                let pixel = y * width + x;
                if pixel < start {
                    continue;
                }
                let mask = self.mask(descriptor, y % 8 * 8 + x % 8);
                for (c, v) in rgb
                    .map(|v| v * scale)
                    .into_iter()
                    .chain([mask as f32])
                    .enumerate()
                {
                    let offset = pixel * 16 + c * 4;
                    bytes[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
                }
            }
        }
        bytes
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::pbr::SurfaceLightmapIndex;

    fn page() -> (SurfacePageRecord, Vec<u8>) {
        let [w, h] = [40usize, 13];
        let mut pixels = vec![[0.25, 0.5, 2., 0.]; w * h];
        pixels[0] = [1., 2., 3., 3.];
        pixels[1] = [9., 8., 9., 8.];
        pixels[2] = [4., 4., 0., 0.];
        for (i, pixel) in pixels.iter_mut().enumerate().skip(3) {
            let x = i % w;
            let palette_sizes = [1, 2, 4, 16, 64];
            let k = (i / w * 8 + x % 8) % palette_sizes[x / 8];
            pixel[3] = (k * 123457) as f32;
        }
        let bytes: Vec<_> = pixels
            .into_iter()
            .flatten()
            .flat_map(f32::to_le_bytes)
            .collect();
        let record =
            SurfacePageRecord::from_texels(2, [w as u32, h as u32], vec![13], &bytes).unwrap();
        (record, bytes)
    }

    #[test]
    fn compact_native_and_fallback_preserve_metadata_and_every_visibility_bit() {
        let (raw, input) = page();
        let (record, bytes) = raw.clone().encode_compact(input.clone()).unwrap();
        assert!(record.is_compact());
        assert_eq!(record.extent(), [40, 16]);
        assert!(bytes.len() < input.len() / 4);
        let (repeat, repeated) = raw.encode_compact(input.clone()).unwrap();
        assert_eq!(repeat.sha256(), record.sha256());
        assert_eq!(repeated, bytes);
        let index = SurfaceLightmapIndex::new(2, vec![record], [0; 32]).unwrap();
        let index = SurfaceLightmapIndex::from_bytes(&index.to_bytes()).unwrap();
        let mut bytes = Some(bytes);
        let lightmaps = index
            .load([0], None, |_| Ok(bytes.take().unwrap()))
            .unwrap();
        let page = &lightmaps.pages()[0];
        let compact = page.compact().unwrap();
        let descriptors: Vec<_> = (12..17).map(|i| word(compact.auxiliary, i) >> 28).collect();
        assert_eq!(descriptors, [15, 1, 2, 4, 0]);
        assert_eq!(
            Some(compact.auxiliary.len()),
            index.pages()[0].compact_auxiliary_bytes()
        );
        let fallback = page.rgba32f();
        assert_eq!(&fallback[..48], &input[..48]);
        for (before, after) in input[48..]
            .as_chunks::<16>()
            .0
            .iter()
            .zip(fallback[48..].as_chunks::<16>().0.iter())
        {
            assert_eq!(raw_float(before, 3), raw_float(after, 3));
            for c in 0..3 {
                assert!(
                    (raw_float(before, c) - raw_float(after, c)).abs()
                        < 0.02 * raw_float(before, c)
                );
            }
        }
    }

    #[test]
    fn scalar_visibility_keeps_its_flag_and_fractional_values() {
        let (_, mut input) = page();
        input[12..16].copy_from_slice(&0f32.to_le_bytes());
        for alpha in [1f32, 0.5] {
            for pixel in input[48..].as_chunks_mut::<16>().0 {
                pixel[12..].copy_from_slice(&alpha.to_le_bytes());
            }
            let raw = SurfacePageRecord::from_texels(2, [40, 13], vec![13], &input).unwrap();
            let (record, bytes) = raw.encode_compact(input.clone()).unwrap();
            assert_eq!(record.is_compact(), alpha == 1.);
            let index = SurfaceLightmapIndex::new(2, vec![record], [0; 32]).unwrap();
            let pages = index.load([0], None, |_| Ok(bytes.clone())).unwrap();
            let expanded = pages.pages()[0].rgba32f();
            assert_eq!(raw_float(expanded, 3), 0.);
            assert!(
                expanded[48..input.len()]
                    .as_chunks::<16>()
                    .0
                    .iter()
                    .all(|p| raw_float(p, 3) == alpha)
            );
        }
    }

    #[test]
    fn reject_invalid_block_modes_lookup_offsets_and_lengths_at_import() {
        let (record, bytes) = page();
        let (record, bytes) = record.encode_compact(bytes).unwrap();
        let blocks = (record.extent[0] * record.extent[1]) as usize;
        for corrupt in [0, blocks + 12 * 4 + 3, blocks + 13 * 4] {
            let mut broken = bytes.clone();
            broken[corrupt] ^= 1;
            let mut bad = record.clone();
            bad.sha256 = sha2::Sha256::digest(&broken).into();
            let index = SurfaceLightmapIndex::new(2, vec![bad], [0; 32]).unwrap();
            assert!(index.load([0], None, |_| Ok(broken.clone())).is_err());
        }
        let mut invalid_scale = bytes.clone();
        invalid_scale[blocks + 12..blocks + 16]
            .copy_from_slice(&((MAX_SCALE_EXPONENT + 1) << 2).to_le_bytes());
        assert!(
            CompactSurfacePage::split(record.extent, &invalid_scale)
                .unwrap()
                .validate(&record)
                .is_err()
        );
        let mut truncated = record.clone();
        truncated.byte_len = truncated.extent.into_iter().map(u64::from).product();
        assert!(SurfaceLightmapIndex::new(2, vec![truncated], [0; 32]).is_err());
    }

    #[test]
    fn hdr_scale_round_trips_rgb_without_scaling_masks_or_flags() {
        for (peak, exponent) in [(65_504f32, 0), (81_132., 1), (131_009., 2)] {
            let (_, mut bytes) = page();
            for p in bytes[48..].as_chunks_mut::<16>().0 {
                p[..4].copy_from_slice(&peak.to_le_bytes());
            }
            let raw = SurfacePageRecord::from_texels(2, [40, 13], vec![13], &bytes).unwrap();
            let (record, saved) = raw.encode_compact(bytes.clone()).unwrap();
            let compact = CompactSurfacePage::split(record.extent, &saved).unwrap();
            compact.validate(&record).unwrap();
            assert_eq!(word(compact.auxiliary, 3), 3 | (exponent << 2));
            let expanded = compact.expand(record.extent);
            assert_eq!(&expanded[..48], &bytes[..48]);
            for (before, after) in bytes[48..]
                .as_chunks::<16>()
                .0
                .iter()
                .zip(expanded[48..].as_chunks::<16>().0.iter())
            {
                assert_eq!(before[12..], after[12..]);
                assert!((raw_float(after, 0) - peak).abs() < 0.03 * peak);
            }
        }
    }

    #[test]
    fn retain_raw_if_decoding_the_maximum_block_value_could_overflow() {
        let (_, mut bytes) = page();
        bytes[48..52].copy_from_slice(&f32::MAX.to_le_bytes());
        let raw = SurfacePageRecord::from_texels(2, [40, 13], vec![13], &bytes).unwrap();
        assert_eq!(raw.encode_compact(bytes.clone()).unwrap().1, bytes);
    }
}
