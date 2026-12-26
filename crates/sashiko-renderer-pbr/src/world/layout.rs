//! Layout of placement, view and indirect buffers shared with the shaders.
include!(concat!(env!("OUT_DIR"), "/world_layout.rs"));
pub(super) const BLOCKS: usize = CAPACITY / BLOCK_SIZE;
// Cross over to one contiguous transfer when more than half a page changes.
pub(super) const PATCH_LIMIT: usize = BLOCKS / 2;
pub(super) const HISTORY: u64 = (CAPACITY * size_of::<i32>()) as u64;
pub(super) const GROUPS: u32 = (CAPACITY / GROUP_SIZE) as u32;
// The managed shaders mask power-of-two indices and issue exact dispatches.
// The reset mask travels as an exactly representable integer in a float lane.
const _: () = {
    assert!(BLOCKS.is_power_of_two() && BLOCKS <= u16::BITS as usize);
    assert!(BINS == 4 && HEADER_WORDS >= BINS && HEADER_WORDS.is_multiple_of(64));
    assert!(CAPACITY == 1 << COVERAGE_SHIFT && CAPACITY.is_multiple_of(BLOCK_SIZE));
    assert!(BLOCK_SIZE.is_multiple_of(GROUP_SIZE) && HEADER_WORDS.is_multiple_of(GROUP_SIZE));
    assert!(DETAIL_SHIFT == COVERAGE_SHIFT + 8 && DETAIL_SHIFT + 8 <= 32);
    assert!(RECORD == size_of::<[f32; 16]>());
};
pub(crate) const DATA: u64 = (CAPACITY * RECORD) as u64;
pub(super) const BLOCK: u64 = (BLOCK_SIZE * RECORD) as u64;
pub(super) const LIST: u64 = (HEADER_WORDS + BINS * CAPACITY) as u64 * 4;
pub(crate) const CAMERA: u64 = size_of::<Camera>() as u64;
pub(super) const PASS: &str = "world cover";
pub(super) const VERTICES: u64 = 6 * 4 * 12;
pub(super) const INDICES: u64 = 6 * 6 * 4;
pub(super) type Packed = [u8; RECORD];
pub(super) const WIND_ROWS: usize = sashiko_environment::WindField::LANES;
pub(super) type Camera = [[f32; 4]; 8 + 2 * WIND_ROWS];
const _: () = assert!(CAMERA == 352);

use crate::core::graph::{Binding, BindingResource, BufferDesc, BufferHandle, Graph, GraphError};
pub(super) fn upload(g: &mut Graph, bytes: &[u8]) -> Result<BufferHandle, GraphError> {
    let b = g.buffer(
        PASS,
        BufferDesc {
            size: bytes.len() as u64,
        },
    )?;
    g.upload_buffer(PASS, b, 0, bytes)?;
    Ok(b)
}
pub(super) fn buffer(binding: u32, buffer: BufferHandle, size: u64) -> Binding {
    Binding {
        group: 0,
        binding,
        resource: BindingResource::Buffer {
            buffer,
            offset: 0,
            size,
        },
    }
}
