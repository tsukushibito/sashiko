use sashiko_renderer_core::capacity::{GraphRequirements, Preparation};
use sashiko_renderer_core::graph::{
    BufferDesc, BufferHandle, Graph, GraphCapacityKind, GraphError,
};

// The full shader reads one bounded page per draw.
pub(crate) const PAGE_RECORDS: u32 = 1_024;
pub(crate) use crate::geometry::TRANSFORM_BYTES;
use crate::geometry::Transform;
pub(crate) const TRANSFORM_BINDING: u32 = 4;
const SMALL_TABLE: usize = 64;

#[derive(Clone, Copy)]
pub(crate) enum InstanceTier {
    Small,
    Full,
}

impl InstanceTier {
    pub(crate) fn for_limit(limit: usize) -> Result<Option<Self>, GraphError> {
        match limit {
            0 => Ok(None),
            1..=SMALL_TABLE => Ok(Some(Self::Small)),
            n if u32::try_from(n).is_ok() => Ok(Some(Self::Full)),
            _ => Err(GraphError::invalid_input(
                "PBR transform indices must fit u32",
            )),
        }
    }

    pub(crate) const fn records(self) -> usize {
        match self {
            Self::Small => SMALL_TABLE,
            Self::Full => PAGE_RECORDS as usize,
        }
    }

    pub(crate) const fn bytes(self) -> usize {
        self.records() * TRANSFORM_BYTES
    }
}

#[derive(Clone, Copy)]
pub(crate) struct InstanceBuffer {
    pub(crate) handle: BufferHandle,
    pub(crate) page_bytes: u64,
}

impl InstanceBuffer {
    pub(crate) fn page_offset(self, page: u32) -> u64 {
        u64::from(page) * self.page_bytes
    }
}

pub(crate) struct PreparedInstances {
    bytes: Vec<u8>,
    previous_len: usize,
    page_bytes: usize,
}

impl PreparedInstances {
    pub(crate) fn reserve(
        preparation: &mut Preparation,
        tier: InstanceTier,
        max_transforms: usize,
    ) -> Result<Self, GraphError> {
        let page_bytes = tier.bytes();
        let byte_count = max_transforms
            .div_ceil(tier.records())
            .checked_mul(page_bytes)
            .ok_or_else(|| GraphError::invalid_input("transform buffer capacity overflow"))?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(byte_count).map_err(|_| {
            GraphError::capacity_error(GraphCapacityKind::UploadBytes, byte_count, None)
        })?;
        for _ in 0..byte_count / TRANSFORM_BYTES {
            bytes.extend_from_slice(&Transform::IDENTITY.encode());
        }
        preparation.add_requirements(
            GraphRequirements {
                resources: 1,
                passes: 1,
                accesses: 1,
                upload_bytes: byte_count,
                name_bytes: "pbr transforms".len() + "pbr transforms upload".len(),
                ..Default::default()
            },
            sashiko_renderer_core::capacity::WorkingSet {
                resources: &[sashiko_renderer_core::capacity::ResourceClass::Buffer {
                    desc: BufferDesc {
                        size: byte_count as u64,
                    },
                    count: preparation.frames_in_flight().get(),
                }],
                ..Default::default()
            },
        )?;
        Ok(Self {
            bytes,
            previous_len: 0,
            page_bytes,
        })
    }

    /// Keep the complete shader-visible prefix initialized. Reset entries
    /// removed since the preceding frame to identity in the reusable scratch.
    pub(crate) fn append(
        &mut self,
        graph: &mut Graph,
        transforms: &[Transform],
    ) -> Result<InstanceBuffer, GraphError> {
        if transforms.len() > self.bytes.len() / TRANSFORM_BYTES {
            return Err(GraphError::capacity_error(
                GraphCapacityKind::UploadBytes,
                self.bytes.len(),
                transforms.len().checked_mul(TRANSFORM_BYTES),
            ));
        }
        let rows = self.bytes.as_chunks_mut::<TRANSFORM_BYTES>().0;
        for (destination, transform) in rows.iter_mut().zip(transforms) {
            *destination = transform.encode();
        }
        if transforms.len() < self.previous_len {
            rows[transforms.len()..self.previous_len].fill(Transform::IDENTITY.encode());
        }
        self.previous_len = transforms.len();
        let size = self.bytes.len() as u64;
        let handle = graph.buffer("pbr transforms", BufferDesc { size })?;
        let used_bytes = (transforms.len() * TRANSFORM_BYTES).next_multiple_of(self.page_bytes);
        graph.upload_buffer(
            "pbr transforms upload",
            handle,
            0,
            &self.bytes[..used_bytes],
        )?;
        Ok(InstanceBuffer {
            handle,
            page_bytes: self.page_bytes as u64,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;

    use sashiko_renderer_core::graph::{GraphCapacity, GraphPool};

    use super::*;

    #[test]
    fn uploads_full_prepared_prefix_and_clears_reused_padding() {
        let mut preparation = Preparation::new(NonZeroUsize::MIN);
        let mut instances =
            PreparedInstances::reserve(&mut preparation, InstanceTier::Small, 2).unwrap();
        let cap = preparation
            .graph_capacity(GraphCapacity {
                upload_bytes: 0,
                ..GraphCapacity::default()
            })
            .unwrap();
        assert_eq!(cap.upload_bytes, InstanceTier::Small.bytes());
        let mut pool = GraphPool::new(cap, 1).unwrap();
        let shift =
            Transform::new([[1.0, 0.0, 0.0, 2.0], [0., 1., 0., 0.], [0., 0., 1., 0.]]).unwrap();
        for (transforms, expected) in [
            (&[Transform::IDENTITY, shift][..], shift),
            (&[Transform::IDENTITY][..], Transform::IDENTITY),
        ] {
            let mut graph = pool.begin().unwrap();
            let table = instances.append(&mut graph, transforms).unwrap();
            graph.export_buffer(table.handle).unwrap();
            assert!(graph.compile().is_ok());
            assert_eq!(
                instances.bytes.as_chunks::<TRANSFORM_BYTES>().0[1],
                expected.encode(),
            );
        }
    }
}
