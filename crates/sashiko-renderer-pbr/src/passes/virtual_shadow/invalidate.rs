use super::VirtualShadowPrograms;
use super::{AssignedPages, CAMERA_BYTES, PageRequests, REQUEST_BYTES, SLOT_BYTES, layout};
use crate::core::{
    capacity::{GraphRequirements, Preparation},
    graph::{Binding, BindingResource, BufferDesc, Graph, GraphError},
    program::{BindingType, ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups},
};
use crate::pbr::Bounds;
const NAME: &str = "changed virtual shadow pages";
const PASS: &str = "invalidate changed caster depths";

type Rectangles = [Option<[u32; 4]>; super::LEVELS];

// Only foliage movement may defer work, and never on the six finest
// clip levels (up to 10.24 m at a +2 bias). Rows are world-aligned: a
// camera crossing a page must still refresh the complementary half.
fn animation_mask(phase: Option<bool>, level: usize, origin: [i32; 2], row: u32) -> u32 {
    let Some(phase) = phase.filter(|_| level >= 6) else {
        return u32::MAX;
    };
    let parity = (origin[0] as u32 ^ origin[1] as u32 ^ row ^ u32::from(phase)) & 1;
    0x5555_5555 << parity
}
// one guarded invocation per slot. Check the encoded level
// and both page coordinates before indexing the initialized change mask.
pub(super) fn invalidate_layout() -> &'static ComputeProgramDescriptor<'static> {
    static DESC: ComputeProgramDescriptor = ComputeProgramDescriptor {
        entry: "main",
        workgroup_size: [64, 1, 1],
        bindings: &[
            layout(0, BindingType::Uniform, CAMERA_BYTES),
            layout(1, BindingType::StorageRead, REQUEST_BYTES),
            layout(2, BindingType::StorageReadWrite, SLOT_BYTES),
        ],
        dispatch: DispatchContract {
            workgroups: DispatchWorkgroups::Fixed([16, 1, 1]),
            bytes: &[CAMERA_BYTES as u64, REQUEST_BYTES as u64, SLOT_BYTES as u64],
        },
        shaders: crate::core::program::ShaderBinaries::metadata_only(),
    };
    &DESC
}
impl VirtualShadowPrograms {
    /// Prepare GPU marking of resident tiles touched by changed caster bounds.
    pub fn reserve_invalidation(&self, prep: &mut Preparation) -> Result<(), GraphError> {
        prep.reserve_buffer(
            BufferDesc {
                size: REQUEST_BYTES as u64,
            },
            1,
        )?;
        prep.reserve_dispatch(PASS, &self.invalidate)?;
        prep.add_graph_requirements(GraphRequirements {
            resources: 1,
            passes: 1,
            accesses: 1,
            upload_bytes: REQUEST_BYTES,
            name_bytes: NAME.len() * 2,
            ..Default::default()
        })
    }
}
impl VirtualShadowPrograms {
    /// Invalidate pages whose interior or filter gutter intersects an old or new
    /// world-space caster bound. An unknown bound invalidates all resident pages.
    pub fn invalidate_casters(
        &self,
        graph: &mut Graph,
        requests: &PageRequests,
        pages: &AssignedPages,
        changed: &[Option<Bounds>],
    ) -> Result<(), GraphError> {
        self.invalidate_rects(
            graph,
            requests,
            pages,
            changed
                .iter()
                .map(|&world| (super::caster::rectangles(requests, world), None)),
        )
    }
    pub(super) fn invalidate_rects(
        &self,
        graph: &mut Graph,
        requests: &PageRequests,
        pages: &AssignedPages,
        changed: impl Iterator<Item = (Rectangles, Option<bool>)>,
    ) -> Result<(), GraphError> {
        let mut changed = changed.peekable();
        if changed.peek().is_none() {
            return Ok(());
        }
        let mut mask = [0u32; REQUEST_BYTES / 4];
        for (bounds, phase) in changed {
            for (level, rect) in bounds.into_iter().enumerate() {
                let Some([x, y, w, h]) = rect else {
                    continue;
                };
                let end = x + w - 1;
                for row in y..y + h {
                    let active = animation_mask(phase, level, requests.origins[level], row);
                    for word in x / 32..=end / 32 {
                        let left = x.saturating_sub(word * 32);
                        let right = (end - word * 32).min(31);
                        mask[(level * 128 + row as usize) * 4 + word as usize] |=
                            active & (u32::MAX << left) & (u32::MAX >> (31 - right));
                    }
                }
            }
        }
        let buffer = graph.buffer(
            NAME,
            BufferDesc {
                size: REQUEST_BYTES as u64,
            },
        )?;
        graph.upload_buffer(NAME, buffer, 0, mask.map(u32::to_le_bytes).as_flattened())?;
        let resources = [
            (requests.camera, CAMERA_BYTES),
            (buffer, REQUEST_BYTES),
            (pages.slots, SLOT_BYTES),
        ];
        graph.dispatch(
            PASS,
            &self.invalidate,
            &std::array::from_fn::<_, 3, _>(|i| Binding {
                group: 0,
                binding: i as u32,
                resource: BindingResource::Buffer {
                    buffer: resources[i].0,
                    offset: 0,
                    size: resources[i].1 as u64,
                },
            }),
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::animation_mask;
    #[test]
    fn complementary_pages_are_tied_to_world_coordinates() {
        for level in 0..8 {
            let [x, y] = [-57, -76];
            let eligible = |phase, ox, oy| {
                let bits = animation_mask(phase, level, [ox, oy], (y - oy) as u32);
                bits & (1 << ((x - ox) & 31)) != 0
            };
            let first = eligible(Some(false), -89, -110);
            for (u, v) in [(-90, -110), (-89, -109), (-90, -111), (-88, -108)] {
                assert!(eligible(None, u, v));
                assert_eq!(first, eligible(Some(false), u, v));
                if level < 6 {
                    assert!(first && eligible(Some(true), u, v));
                } else {
                    assert_ne!(first, eligible(Some(true), u, v));
                }
            }
        }
    }
}
