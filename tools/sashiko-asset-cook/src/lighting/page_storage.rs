use super::Error;
use sashiko_renderer::pbr::SurfacePageRecord;
use std::ops::Range;

type Page = (SurfacePageRecord, Vec<u8>);

fn word(bytes: &[u8], i: usize) -> usize {
    f32::from_le_bytes(bytes[i * 4..][..4].try_into().unwrap()) as usize
}

fn write_table(bytes: &mut [u8], words: &[usize]) {
    for (dest, &word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        dest.copy_from_slice(&(word as f32).to_le_bytes());
    }
}

struct Rectangle {
    id: u32,
    sides: [[usize; 2]; 2], // [first interior texel relative to table end, row pitch]
    w: usize,
    h: usize,
}

impl Rectangle {
    fn rows(
        &self,
        [origin, pitch]: [usize; 2],
        header: usize,
    ) -> impl Iterator<Item = Range<usize>> {
        let first = header + origin - pitch - 1;
        (0..self.h + 2).map(move |y| {
            let start = (first + y * pitch) * 16;
            start..start + (self.w + 2) * 16
        })
    }

    fn distinct_sides(&self) -> &[[usize; 2]] {
        &self.sides[..if self.sides[0] == self.sides[1] { 1 } else { 2 }]
    }
}

// Called after terrain stitching for a validated, single-scenario directional page.
// Try page-wide HDR scaling first, then isolate bright receivers if the page still needs RGBA32F.
pub(super) fn encode(record: SurfacePageRecord, bytes: Vec<u8>) -> Result<Vec<Page>, Error> {
    let (record, bytes) = record.encode_compact(bytes)?;
    if record.is_compact()
        || record.placements().len() == 1
        || !record.extent()[0].is_multiple_of(4)
    {
        return Ok(vec![(record, bytes)]);
    }
    let header = word(&bytes, 2);
    let flags = word(&bytes, 3);
    let mut ordinary = Vec::new();
    let mut bright = Vec::new();
    for (slot, &id) in record.placements().iter().enumerate() {
        let i = 4 + 8 * slot;
        let rect = Rectangle {
            id,
            sides: [
                [word(&bytes, i), word(&bytes, i + 1)],
                [word(&bytes, i + 2), word(&bytes, i + 3)],
            ],
            w: word(&bytes, i + 4),
            h: word(&bytes, i + 5),
        };
        let hdr = rect.distinct_sides().iter().any(|&side| {
            rect.rows(side, header).any(|row| {
                bytes[row].as_chunks::<16>().0.iter().any(|texel| {
                    texel[..12]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|v| f32::from_le_bytes(*v) > half::f16::MAX.to_f32())
                })
            })
        });
        if hdr {
            bright.push(rect);
        } else {
            ordinary.push(rect);
        }
    }
    if ordinary.is_empty() || bright.is_empty() {
        return Ok(vec![(record, bytes)]);
    }
    // Preserve ordinary receivers' absolute texel coordinates (including BC6H
    // block alignment). Rebuild the smaller table and leave unused pixels black.
    let table = 1 + ordinary.len() * 2;
    let shift = header - table;
    let mut ldr = vec![0; bytes.len()];
    write_table(&mut ldr, &[ordinary.len(), 1, table, flags]);
    for (slot, r) in ordinary.iter().enumerate() {
        let [[front, fp], [back, bp]] = r.sides;
        write_table(
            &mut ldr[16 + slot * 32..],
            &[front + shift, fp, back + shift, bp, r.w, r.h, 0, 0],
        );
        for &side in r.distinct_sides() {
            for row in r.rows(side, header) {
                ldr[row.clone()].copy_from_slice(&bytes[row]);
            }
        }
    }
    let packed = SurfacePageRecord::from_texels(
        1,
        record.extent(),
        ordinary.iter().map(|r| r.id).collect(),
        &ldr,
    )?
    .encode_compact(ldr)?;
    if !packed.0.is_compact() {
        return Ok(vec![(record, bytes)]);
    }
    // Store the HDR rectangles densely. The shader uses the per-side pitch;
    // a single-sided receiver still aliases its front data in the back slot.
    let table = 1 + bright.len() * 2;
    let mut hdr = vec![0; table * 16];
    write_table(&mut hdr, &[bright.len(), 1, table, flags]);
    for (slot, r) in bright.iter().enumerate() {
        let pitch = r.w + 2;
        let mut origins = [0; 2];
        for (i, &side) in r.distinct_sides().iter().enumerate() {
            origins[i] = hdr.len() / 16 - table + pitch + 1;
            for row in r.rows(side, header) {
                hdr.extend_from_slice(&bytes[row]);
            }
        }
        if r.sides[0] == r.sides[1] {
            origins[1] = origins[0];
        }
        write_table(
            &mut hdr[16 + slot * 32..],
            &[origins[0], pitch, origins[1], pitch, r.w, r.h, 0, 0],
        );
    }
    let width = (record.extent()[0] as usize).min(hdr.len() / 16);
    let height = (hdr.len() / 16).div_ceil(width);
    hdr.resize(width * height * 16, 0);
    // Include the additional index record in the storage decision.
    if packed.1.len() + hdr.len() + 56 >= bytes.len() {
        return Ok(vec![(record, bytes)]);
    }
    let float = SurfacePageRecord::from_texels(
        1,
        [width as u32, height as u32],
        bright.iter().map(|r| r.id).collect(),
        &hdr,
    )?;
    Ok(vec![packed, (float, hdr)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_renderer::pbr::SurfaceLightmapIndex;

    #[test]
    fn scale_hdr_back_gutters_and_isolate_only_when_the_page_cannot_be_encoded() -> Result<(), Error>
    {
        let mut bytes = vec![0; 32 * 12 * 16];
        // A shared 6x6 front/back, then two distinct 4x4 sides.
        write_table(
            &mut bytes,
            &[
                2, 1, 5, 3, 9, 8, 9, 8, 6, 6, 0, 0, 71, 6, 107, 6, 4, 4, 0, 0,
            ],
        );
        for (i, pixel) in bytes[5 * 16..]
            .as_chunks_mut::<16>()
            .0
            .iter_mut()
            .enumerate()
        {
            write_table(pixel, &[16, 32, 64, i % 31]);
        }
        bytes[105 * 16..][..4].copy_from_slice(&70_000_f32.to_le_bytes());
        let record = SurfacePageRecord::from_texels(1, [32, 12], vec![7, 19], &bytes)?;
        let scaled = encode(record, bytes.clone())?;
        assert_eq!(scaled.len(), 1);
        assert!(scaled[0].0.is_compact());
        bytes[105 * 16..][..4].copy_from_slice(&f32::MAX.to_le_bytes());
        let record = SurfacePageRecord::from_texels(1, [32, 12], vec![7, 19], &bytes)?;
        let pages = encode(record, bytes.clone())?;
        assert_eq!(pages.len(), 2);
        assert!(pages[0].0.is_compact() && !pages[1].0.is_compact());
        let index =
            SurfaceLightmapIndex::new(1, pages.iter().map(|p| p.0.clone()).collect(), [0; 32])?;
        let loaded = index.load([0, 1], None, |hash| {
            Ok(pages
                .iter()
                .find(|p| p.0.sha256() == hash)
                .unwrap()
                .1
                .clone())
        })?;
        assert_eq!(loaded.placements()[&7].page, 0);
        assert_eq!(loaded.placements()[&19].page, 1);
        let compact = loaded.pages()[0].rgba32f();
        // Absolute BC6H coordinates and every ordinary border mask are preserved.
        assert_eq!(word(compact, 2) + word(compact, 4), 5 + 9);
        assert_eq!(word(compact, 4), word(compact, 6));
        for i in 5..69 {
            assert_eq!(
                &compact[i * 16 + 12..i * 16 + 16],
                &bytes[i * 16 + 12..i * 16 + 16]
            );
        }
        let hdr = loaded.pages()[1].rgba32f();
        assert_eq!(word(hdr, 3), 3);
        assert_eq!(&hdr[3 * 16..75 * 16], &bytes[69 * 16..141 * 16]);
        Ok(())
    }
}
