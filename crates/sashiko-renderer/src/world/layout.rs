//! Layout of placement, view and indirect buffers shared with the shaders.
pub const CAPACITY: usize = 4096;
pub const BLOCK_SIZE: usize = 256;
pub(super) const BLOCKS: usize = CAPACITY / BLOCK_SIZE;
// Cross over to one contiguous transfer when more than half a page changes.
pub(super) const PATCH_LIMIT: usize = BLOCKS / 2;
pub(super) const BINS: usize = 4;
pub(super) const RECORD: usize = 64;
pub(super) const DATA: u64 = (CAPACITY * RECORD) as u64;
pub(super) const BLOCK: u64 = (BLOCK_SIZE * RECORD) as u64;
pub(super) const LIST: u64 = (64 + BINS as u64 * CAPACITY as u64) * 4;
pub(super) const CAMERA: u64 = 128;
pub(super) const PASS: &str = "world cover";
pub(super) const VERTICES: u64 = 6 * 4 * 12;
pub(super) const INDICES: u64 = 6 * 6 * 4;
pub(super) type Packed = [u8; RECORD];
pub(super) type Camera = [[f32; 4]; 8];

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
