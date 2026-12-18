//! Prepared, single-queue hardware ray query resources. Native handles never
//! cross the public boundary. Each graph writes fresh, exclusively leased slots.
#[cfg(all(feature = "d3d12", windows))]
use crate::backends::d3d12::acceleration as dx;
#[cfg(feature = "vulkan")]
use crate::backends::vulkan::acceleration as vk;
use crate::{
    graph::{BufferDesc, BufferHandle, Graph, GraphCapacityKind, GraphError, PassHandle},
    program::StaticRayQueryScene,
    runtime::{ExecutionError, FrameCompletion, Runtime, RuntimeInner},
};
use std::{
    num::NonZeroU32,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// One indexed opaque triangle geometry. Positions are float3 at byte zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TriangleLayout {
    pub vertices: u32,
    pub triangles: u32,
    pub stride: u32,
    pub deformable: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct GeometryClass {
    pub layout: TriangleLayout,
    /// Include resident meshes, in-flight replacements and retained graphs.
    pub slots: usize,
}
#[derive(Clone, Copy, Debug)]
pub struct CompactionClass {
    pub bytes: u64,
    pub slots: usize,
}
#[derive(Clone, Copy, Debug)]
pub struct PoolConfig<'a> {
    pub geometries: &'a [GeometryClass],
    pub compact: &'a [CompactionClass],
    pub instances: u32,
    pub scenes: usize,
    pub hit_records: NonZeroU32,
    /// Bound on AS storage and reusable scratch, excluding graph working set buffers.
    pub max_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Layout {
    Mesh(TriangleLayout),
    Scene(u32),
}
#[derive(Clone, Copy)]
pub(crate) struct Sizes {
    pub result: u64,
    pub scratch: u64,
}

pub(crate) enum Native {
    #[cfg(feature = "vulkan")]
    Vulkan(vk::Storage),
    #[cfg(all(feature = "d3d12", windows))]
    Dxr(dx::Storage),
}
pub(crate) struct Slot {
    pub native: Native,
    bytes: u64,
    class: Option<Layout>,
    layout: Layout,
    owner: u64,
    index: usize,
    children: Vec<Arc<Slot>>,
    pub submitted: AtomicBool,
}
impl Slot {
    pub(crate) fn address(&self) -> u64 {
        match &self.native {
            #[cfg(feature = "vulkan")]
            Native::Vulkan(s) => s.address(),
            #[cfg(all(feature = "d3d12", windows))]
            Native::Dxr(s) => s.address(),
        }
    }
    fn accepted(&self) -> bool {
        self.submitted.load(Ordering::Acquire)
    }
}
#[derive(Clone)]
pub struct BottomLevel {
    pub(crate) slot: Arc<Slot>,
    producer: PassHandle,
}
impl BottomLevel {
    pub fn bytes(&self) -> u64 {
        self.slot.bytes
    }
    pub fn layout(&self) -> TriangleLayout {
        let Layout::Mesh(layout) = self.slot.layout else {
            unreachable!()
        };
        layout
    }
    pub fn submitted(&self) -> bool {
        self.slot.accepted()
    }
}
/// The size can only be obtained from the actual graph readback for this BLAS.
pub struct SizeQuery {
    slot: Arc<Slot>,
    pass: PassHandle,
}
pub struct CompactSize {
    slot: Arc<Slot>,
    bytes: u64,
}
impl CompactSize {
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}
impl SizeQuery {
    pub fn resolve(&self, completed: &mut FrameCompletion) -> Result<CompactSize, ExecutionError> {
        let mut bytes = [0; 8];
        completed.readback_into(self.pass, &mut bytes)?;
        let bytes = u64::from_le_bytes(bytes);
        if bytes == 0 {
            return Err(ExecutionError::invalid("zero compacted AS size"));
        }
        Ok(CompactSize {
            slot: self.slot.clone(),
            bytes,
        })
    }
}

/// One frame's immutable binding. Before acceptance it is usable only in the
/// producing graph. Retaining this value pins the complete BLAS hierarchy.
#[derive(Clone)]
pub struct RayTracingSceneView {
    pub(crate) slot: Arc<Slot>,
    instances: u32,
    producer: PassHandle,
    bound: NonZeroU32,
}
impl RayTracingSceneView {
    pub fn instance_count(&self) -> u32 {
        self.instances
    }
    pub fn submitted(&self) -> bool {
        self.slot.accepted()
    }
    pub fn binding(&self) -> StaticRayQueryScene {
        let mut binding = match &self.slot.native {
            #[cfg(feature = "vulkan")]
            Native::Vulkan(s) => s.scene(self.bound, self.slot.clone()),
            #[cfg(all(feature = "d3d12", windows))]
            Native::Dxr(s) => s.scene(self.bound, self.slot.clone()),
        };
        binding.producer = (!self.submitted()).then_some(self.producer);
        binding
    }
    pub fn bytes(&self) -> u64 {
        self.slot.bytes
    }
}
/// Borrowed only while encoding. The resulting TLAS pins each distinct BLAS.
#[derive(Clone, Copy)]
pub struct Instance<'a> {
    pub blas: &'a BottomLevel,
    pub transform: [[f32; 4]; 3],
    pub record_offset: u32,
    pub mask: u8,
}

impl Instance<'_> {
    fn encode(self) -> [u8; 64] {
        let mut record = [0; 64];
        for (dst, component) in record[..48]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.transform.into_iter().flatten())
        {
            *dst = component.to_le_bytes();
        }
        let packed = self.record_offset | (u32::from(self.mask) << 24);
        record[48..52].copy_from_slice(&packed.to_le_bytes());
        record[56..].copy_from_slice(&self.blas.slot.address().to_le_bytes());
        record
    }
}

// Scratch indices never own a BLAS, even on an aborted scene build.
struct ReferencedSlots {
    indices: Vec<usize>,
    seen: Vec<bool>,
}
impl ReferencedSlots {
    fn clear(&mut self) {
        for index in self.indices.drain(..) {
            self.seen[index] = false;
        }
    }
    fn insert(&mut self, index: usize) -> bool {
        if self.seen[index] {
            return false;
        }
        self.seen[index] = true;
        self.indices.push(index);
        true
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Inputs {
    Mesh {
        layout: TriangleLayout,
        vertices: usize,
        indices: usize,
    },
    Scene {
        instances: usize,
        count: u32,
    },
    Compact,
}

#[derive(Clone)]
pub(crate) struct Command {
    pub dst: Arc<Slot>,
    pub src: Option<Arc<Slot>>,
    pub inputs: Inputs,
    pub query: Option<usize>,
}
impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.inputs.fmt(f)
    }
}
impl Command {
    pub fn submitted(&self) -> bool {
        self.dst.accepted()
    }
    pub fn accept(&self) {
        self.dst.submitted.store(true, Ordering::Release);
    }
}

pub struct AccelerationPool {
    owner: u64,
    slots: Vec<Arc<Slot>>,
    records: Vec<u8>,
    referenced: ReferencedSlots,
    producers: Vec<PassHandle>,
    instances: u32,
    hit_records: NonZeroU32,
    reserved: u64,
    scratch: u64,
    query: bool,
}
impl Runtime {
    /// Returns None when this runtime was not opened with hardware ray queries.
    pub fn prepare_acceleration(
        &self,
        config: PoolConfig<'_>,
    ) -> Result<Option<AccelerationPool>, ExecutionError> {
        match &self.inner {
            #[cfg(feature = "vulkan")]
            RuntimeInner::Vulkan(rt) => rt.prepare_acceleration(config),
            #[cfg(all(feature = "d3d12", windows))]
            RuntimeInner::D3D12(rt) => rt.prepare_acceleration(config),
        }
    }
}

impl AccelerationPool {
    pub(crate) fn prepare<F>(
        c: PoolConfig<'_>,
        mut sizes: impl FnMut(Layout) -> Result<Sizes, ExecutionError>,
        allocate: impl FnOnce(u64) -> Result<F, ExecutionError>,
    ) -> Result<Self, ExecutionError>
    where
        F: FnMut(bool, u64, bool) -> Result<Native, ExecutionError>,
    {
        let invalid = || ExecutionError::invalid("invalid or over-budget acceleration working set");
        if c.geometries.is_empty()
            || c.instances == 0
            || c.instances > 1 << 24
            || c.scenes == 0
            || c.hit_records.get() > i32::MAX as u32
        {
            return Err(invalid());
        }
        let mut plan = Vec::new();
        let mut scratch = 0;
        for class in c.geometries {
            let m = class.layout;
            if m.vertices == 0
                || m.triangles == 0
                || m.triangles > u32::MAX / 3
                || m.stride < 12
                || !m.stride.is_multiple_of(4)
                || class.slots == 0
            {
                return Err(invalid());
            }
            let layout = Layout::Mesh(m);
            let s = sizes(layout)?;
            scratch = scratch.max(s.scratch);
            plan.push((Some(layout), s.result, class.slots));
        }
        let scene = Layout::Scene(c.instances);
        let s = sizes(scene)?;
        scratch = scratch.max(s.scratch);
        plan.push((Some(scene), s.result, c.scenes));
        for class in c.compact {
            if class.bytes == 0 || class.slots == 0 {
                return Err(invalid());
            }
            plan.push((None, class.bytes, class.slots));
        }
        let reserved = plan
            .iter()
            .try_fold(scratch, |sum, (_, bytes, n)| {
                sum.checked_add(bytes.checked_mul(*n as u64)?)
            })
            .filter(|v| *v <= c.max_bytes)
            .ok_or_else(invalid)?;
        let mut alloc = allocate(scratch)?;
        let mut slots = Vec::new();
        let owner = crate::graph::next_id();
        // Assign stable indices in class order. All compact and mesh slots
        // precede the TLAS slots, so a TLAS can pin any of them by index.
        plan.sort_unstable_by_key(|&(class, bytes, _)| (class, bytes));
        let mut blas_slots = 0;
        for (class, bytes, n) in plan {
            let top = class == Some(scene);
            if top {
                blas_slots = slots.len();
            }
            let query =
                !c.compact.is_empty() && matches!(class,Some(Layout::Mesh(m)) if !m.deformable);
            slots.try_reserve(n).map_err(|_| invalid())?;
            for _ in 0..n {
                slots.push(Arc::new(Slot {
                    index: slots.len(),
                    native: alloc(top, bytes, query)?,
                    bytes,
                    class,
                    layout: class.unwrap_or(scene),
                    owner,
                    children: Vec::with_capacity(if top {
                        blas_slots.min(c.instances as usize)
                    } else {
                        0
                    }),
                    submitted: AtomicBool::new(false),
                }));
            }
        }
        let max_references = blas_slots.min(c.instances as usize);
        Ok(Self {
            owner,
            slots,
            records: Vec::with_capacity(c.instances as usize * 64),
            referenced: ReferencedSlots {
                indices: Vec::with_capacity(max_references),
                seen: vec![false; blas_slots],
            },
            producers: Vec::with_capacity(max_references),
            instances: c.instances,
            hit_records: c.hit_records,
            reserved,
            scratch,
            query: !c.compact.is_empty(),
        })
    }
    pub fn reserved_bytes(&self) -> u64 {
        self.reserved
    }
    pub fn scratch_bytes(&self) -> u64 {
        self.scratch
    }
    pub fn occupied_bytes(&self) -> u64 {
        self.slots
            .iter()
            .filter(|s| Arc::strong_count(s) > 1)
            .map(|s| s.bytes)
            .sum()
    }
    pub fn collect(&mut self) {
        // Only TLAS slots own children. They form the tail of the sorted pool.
        for s in self
            .slots
            .iter_mut()
            .rev()
            .take_while(|s| matches!(s.class, Some(Layout::Scene(_))))
        {
            if let Some(slot) = Arc::get_mut(s) {
                slot.children.clear();
            }
        }
    }

    fn acquire(&mut self, layout: Layout) -> Result<&mut Arc<Slot>, GraphError> {
        self.find_slot(Some(layout), 0, u64::MAX, layout)
            .map_err(|limit| {
                GraphError::capacity_error(
                    match layout {
                        Layout::Mesh(_) => GraphCapacityKind::BlasSlots,
                        Layout::Scene(_) => GraphCapacityKind::TlasSlots,
                    },
                    limit,
                    limit.checked_add(1),
                )
            })
    }

    /// A miss reports the number of compatible slots. Optional copies can
    /// defer without constructing an error or allocating diagnostic context.
    fn find_slot(
        &mut self,
        class: Option<Layout>,
        min: u64,
        max: u64,
        layout: Layout,
    ) -> Result<&mut Arc<Slot>, usize> {
        let lo = self
            .slots
            .partition_point(|s| (s.class, s.bytes) < (class, min));
        let hi = self
            .slots
            .partition_point(|s| (s.class, s.bytes) < (class, max));
        let index = self.slots[lo..hi]
            .iter()
            .position(|s| Arc::strong_count(s) == 1)
            .map(|i| lo + i)
            .ok_or(hi - lo)?;
        let slot = &mut self.slots[index];
        let s = Arc::get_mut(slot).expect("pool holds the only reference");
        s.children.clear();
        s.layout = layout;
        *s.submitted.get_mut() = false;
        Ok(slot)
    }
    /// # Safety
    /// Inputs must remain valid opaque indexed triangles for every execution.
    /// Positions are finite float3 at offset zero and u32 indices are in range.
    /// A refit must use the original index values and unchanged topology.
    pub unsafe fn triangles(
        &mut self,
        g: &mut Graph,
        layout: TriangleLayout,
        vertices: BufferHandle,
        indices: BufferHandle,
        previous: Option<&BottomLevel>,
    ) -> Result<(BottomLevel, Option<SizeQuery>), GraphError> {
        if let Some(p) = previous
            && (p.slot.owner != self.owner
                || !p.submitted()
                || !layout.deformable
                || p.layout() != layout)
        {
            return Err(GraphError::invalid_input("invalid AS update source"));
        }
        let size = if self.query && !layout.deformable {
            Some(g.buffer("AS compact size", BufferDesc { size: 8 })?)
        } else {
            None
        };
        let key = Layout::Mesh(layout);
        let slot = self.acquire(key)?.clone();
        let producer = g.acceleration(
            if previous.is_some() {
                "BLAS refit"
            } else {
                "BLAS build"
            },
            Command {
                dst: slot.clone(),
                src: previous.map(|p| p.slot.clone()),
                inputs: Inputs::Mesh {
                    layout,
                    vertices: g.buffer_id(vertices)?,
                    indices: g.buffer_id(indices)?,
                },
                query: size.map(|b| b.index),
            },
        )?;
        let query = if let Some(b) = size {
            Some(SizeQuery {
                slot: slot.clone(),
                pass: g.readback_buffer("AS size readback", b, 0, 8)?,
            })
        } else {
            None
        };
        Ok((BottomLevel { slot, producer }, query))
    }

    pub fn compact(
        &mut self,
        g: &mut Graph,
        src: &BottomLevel,
        size: &CompactSize,
    ) -> Result<Option<BottomLevel>, GraphError> {
        if src.slot.owner != self.owner
            || !src.submitted()
            || !Arc::ptr_eq(&src.slot, &size.slot)
            || src.layout().deformable
        {
            return Err(GraphError::invalid_input("invalid AS compaction source"));
        }
        if size.bytes >= src.bytes() {
            return Ok(None);
        }
        let Ok(slot) = self.find_slot(None, size.bytes, src.bytes(), src.slot.layout) else {
            return Ok(None);
        };
        let slot = slot.clone();
        let producer = g.acceleration(
            "BLAS compact",
            Command {
                dst: slot.clone(),
                src: Some(src.slot.clone()),
                inputs: Inputs::Compact,
                query: None,
            },
        )?;
        Ok(Some(BottomLevel { slot, producer }))
    }

    pub fn instance_capacity(&self) -> u32 {
        self.instances
    }

    pub fn scene<'a>(
        &mut self,
        g: &mut Graph,
        instances: impl IntoIterator<Item = Instance<'a>>,
        previous: Option<&RayTracingSceneView>,
    ) -> Result<RayTracingSceneView, GraphError> {
        if previous.is_some_and(|p| p.slot.owner != self.owner || !p.submitted()) {
            return Err(GraphError::invalid_input("invalid TLAS source"));
        }
        let mut count = 0;
        self.records.clear();
        self.producers.clear();
        self.referenced.clear();
        for i in instances {
            if count == self.instances {
                return Err(GraphError::capacity_error(
                    GraphCapacityKind::InputRecords("AS instances"),
                    self.instances as usize,
                    Some(count as usize + 1),
                ));
            }
            let b = i.blas;
            if b.slot.owner != self.owner
                || i.record_offset >= 1 << 24
                || i.record_offset
                    .checked_add(b.layout().triangles)
                    .is_none_or(|end| end > self.hit_records.get())
                || !invertible(i.transform)
            {
                return Err(GraphError::invalid_input("invalid TLAS instance"));
            }
            if self.referenced.insert(b.slot.index) && !b.submitted() {
                if b.producer.graph != g.graph_id() {
                    return Err(GraphError::invalid_input("invalid TLAS instance"));
                }
                self.producers.push(b.producer);
            }
            self.records.extend_from_slice(&i.encode());
            count += 1;
        }
        let src = previous
            .filter(|p| p.instances == count)
            .map(|p| p.slot.clone());
        if count == 0 {
            self.records.resize(64, 0);
        }
        // Each build or compact pass produces a single, exclusive slot.
        for &pass in &self.producers {
            g.check_as_dependency(pass, self.producers.len())?;
        }
        let input = g.buffer(
            "AS instances",
            BufferDesc {
                size: u64::from(self.instances) * 64,
            },
        )?;
        g.upload_buffer("AS instance upload", input, 0, &self.records)?;
        let class = Layout::Scene(self.instances);
        let bound = self.hit_records;
        let index = self.acquire(class)?.index;
        let (children, scenes) = self.slots.split_at_mut(index);
        let dst = &mut scenes[0];
        Arc::get_mut(dst)
            .unwrap()
            .children
            .extend(self.referenced.indices.iter().map(|&i| children[i].clone()));
        let producer = g.acceleration(
            if src.is_some() {
                "TLAS update"
            } else {
                "TLAS build"
            },
            Command {
                dst: dst.clone(),
                src,
                inputs: Inputs::Scene {
                    instances: input.index,
                    count,
                },
                query: None,
            },
        )?;
        let slot = dst.clone();
        for &pass in &self.producers {
            g.depends_on(producer, pass)?;
        }
        Ok(RayTracingSceneView {
            slot,
            instances: count,
            producer,
            bound,
        })
    }
}

pub fn invertible(transform: [[f32; 4]; 3]) -> bool {
    if transform.iter().flatten().any(|x| !x.is_finite()) {
        return false;
    }
    let [[a, b, c, _], [d, e, f, _], [g, h, i, _]] = transform;
    (a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g)).is_normal()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interleaved_instances_pin_each_slot_once_per_build() {
        let mut refs = ReferencedSlots {
            indices: Vec::with_capacity(3),
            seen: vec![false; 4],
        };
        for index in [2, 0, 2, 3, 0, 3] {
            refs.insert(index);
        }
        assert_eq!(refs.indices, [2, 0, 3]);
        refs.clear();
        assert!(refs.insert(3));
        assert!(refs.insert(2));
        assert_eq!(refs.indices, [3, 2]);
    }
}
