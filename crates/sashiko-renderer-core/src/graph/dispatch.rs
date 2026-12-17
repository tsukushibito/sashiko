//! Owned managed shader bindings and their reviewed logical accesses.

use super::{
    AccessPurpose, BufferHandle, Graph, GraphCapacityKind, GraphError, GraphErrorKind, ImageView,
    Operation, PassHandle, ResourceAccess, storage::capacity_error,
};
use crate::program::{
    BindingLayout, BindingType, BufferRange, DispatchWorkgroups, ManagedProgram,
    ManagedRasterProgram, ProgramId, SamplerDescriptor,
};

/// A private GPU-written command table. No writable handle escapes to callers.
/// The Graph tracks the 12 bytes read by each invocation independently.
#[derive(Clone, Copy, Debug)]
pub struct IndirectDispatchTable {
    buffer: BufferHandle,
    count: u32,
}

#[derive(Clone, Copy)]
enum DispatchRequest {
    Direct,
    Grid([u32; 2]),
    Encode(Binding),
    Indirect(IndirectDispatchTable, u32),
}

/// Immutable descriptors validated for one Graph and one Raster Program.
/// Reusing the handle shares owned operands without borrowing caller data.
/// A new Graph checkout or a different Program requires a new set.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RasterBindings {
    graph: u64,
    program: ProgramId,
    first: usize,
    len: usize,
}

impl RasterBindings {
    pub(super) fn resolve(
        bindings: Option<Self>,
        graph: u64,
        program: &ManagedRasterProgram,
    ) -> Result<std::ops::Range<usize>, GraphError> {
        let Some(bindings) = bindings else {
            return if program.bindings().is_empty() {
                Ok(0..0)
            } else {
                Err(GraphError::new(
                    GraphErrorKind::InvalidInput,
                    "Raster Program requires a validated binding set",
                ))
            };
        };
        if bindings.graph != graph {
            return Err(GraphError::new(
                GraphErrorKind::WrongOwner,
                "foreign Graph Raster binding set",
            ));
        }
        if bindings.program != program.identity() {
            return Err(GraphError::new(
                GraphErrorKind::InvalidInput,
                "Raster binding set belongs to a different Program",
            ));
        }
        Ok(bindings.first..bindings.first + bindings.len)
    }
}

/// A graph-local descriptor borrowed only during pass construction. Programs
/// derive resource uses; callers do not repeat a read/write or stage declaration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Binding {
    pub group: u32,
    pub binding: u32,
    pub resource: BindingResource,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindingResource {
    Buffer {
        buffer: BufferHandle,
        offset: u64,
        size: u64,
    },
    ImageView(ImageView),
    /// Immutable sampler settings are copied into the owned plan. This is a
    /// logical sampler, not a native object or a separate content resource.
    Sampler(SamplerDescriptor),
}

/// Complete canonical descriptor operands, distinct from shader footprints.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(
    not(any(test, feature = "vulkan", all(feature = "d3d12", windows))),
    allow(
        dead_code,
        reason = "native operands are retained but not consumed by the CPU-only library"
    )
)]
pub(crate) enum BindingOperands {
    Buffer { resource: usize, range: BufferRange },
    ImageView(ImageView),
    Sampler(SamplerDescriptor),
}

/// Graph-local snapshot of sampled views and sampler states. Each pair
/// occupies two binding slots. Access is declared only by the consuming pass.
#[derive(Clone, Copy, Debug)]
pub struct SampledImages {
    graph: u64,
    first: usize,
    count: usize,
}
impl SampledImages {
    pub fn len(self) -> usize {
        self.count
    }
    pub fn is_empty(self) -> bool {
        self.count == 0
    }
}

impl Graph {
    /// Store a variable length set without allocating per material or per pass.
    /// These operands cannot stand in for validated raster/compute bindings.
    pub fn sampled_images(
        &mut self,
        pairs: &[(ImageView, SamplerDescriptor)],
    ) -> Result<SampledImages, GraphError> {
        let first = self.data().bindings.len();
        let capacity = self.data().capacity.bindings;
        if pairs.len() > (capacity - first) / 2 {
            return Err(capacity_error(
                GraphCapacityKind::Bindings,
                capacity,
                pairs
                    .len()
                    .checked_mul(2)
                    .and_then(|n| first.checked_add(n)),
            ));
        }
        if pairs
            .iter()
            .any(|(view, _)| view.image().graph != self.graph_id())
        {
            return Err(GraphError::new(
                GraphErrorKind::WrongOwner,
                "foreign sampled image",
            ));
        }
        let bindings = &mut self.data_mut().bindings;
        for &(view, sampler) in pairs {
            bindings.push(BindingOperands::ImageView(view));
            bindings.push(BindingOperands::Sampler(sampler));
        }
        Ok(SampledImages {
            graph: self.graph_id(),
            first,
            count: pairs.len(),
        })
    }

    pub fn sampled_image_pairs(
        &self,
        images: SampledImages,
    ) -> Result<impl ExactSizeIterator<Item = (ImageView, SamplerDescriptor)> + '_, GraphError>
    {
        if images.graph != self.graph_id() {
            return Err(GraphError::new(
                GraphErrorKind::WrongOwner,
                "foreign sampled image set",
            ));
        }
        let end = images.first + images.count * 2;
        let items =
            self.data().bindings.get(images.first..end).ok_or_else(|| {
                GraphError::invalid_input("sampled images are no longer available")
            })?;
        Ok(items.as_chunks::<2>().0.iter().map(|pair| {
            let [
                BindingOperands::ImageView(view),
                BindingOperands::Sampler(sampler),
            ] = pair
            else {
                unreachable!("sampled image sets own immutable pairs")
            };
            (*view, *sampler)
        }))
    }
}

#[derive(Clone, Copy)]
struct BufferGrid<'a> {
    group: u32,
    binding: u32,
    read_bindings: &'a [(u32, u32)],
    workgroup_count: u64,
}

impl<'a> BufferGrid<'a> {
    fn from_dispatch(
        domain: DispatchWorkgroups<'a>,
        workgroups: Option<[u32; 2]>,
    ) -> Result<Option<Self>, GraphError> {
        let DispatchWorkgroups::BufferGrid2d {
            group,
            binding,
            read_bindings,
            max_workgroups: [max_x, max_y],
        } = domain
        else {
            return if workgroups.is_some() {
                Err(GraphError::new(
                    GraphErrorKind::InvalidInput,
                    "explicit workgroup counts require a buffer-grid Program",
                ))
            } else {
                Ok(None)
            };
        };
        let Some([x, y]) = workgroups else {
            return Err(GraphError::new(
                GraphErrorKind::InvalidInput,
                "a buffer-grid Program requires dispatch_buffer_grid",
            ));
        };
        if x == 0 || y == 0 || x > max_x || y > max_y {
            return Err(GraphError::new(
                GraphErrorKind::Unsupported,
                "workgroup counts exceed the reviewed 2D buffer grid domain",
            ));
        }
        Ok(Some(Self {
            group,
            binding,
            read_bindings,
            workgroup_count: u64::from(x) * u64::from(y),
        }))
    }
}

impl Graph {
    /// Validate and capture the complete Program binding layout once into
    /// prepared Graph storage. This does not declare a resource read: each
    /// Raster pass using the set selects its contents at that pass's position.
    pub fn raster_bindings(
        &mut self,
        program: &ManagedRasterProgram,
        bindings: &[Binding],
    ) -> Result<RasterBindings, GraphError> {
        let first = self.data().bindings.len();
        let first_access = self.data().binding_accesses.len();
        let result = self.append_bindings_into(
            program.bindings(),
            program.binding_bytes(),
            bindings,
            true,
            None,
        );
        match result {
            Ok(owned) => {
                if !owned.is_empty() {
                    let accesses = first_access..self.data().binding_accesses.len();
                    self.data_mut().raster_binding_access_ranges[first] = accesses;
                }
                Ok(RasterBindings {
                    graph: self.graph_id(),
                    program: program.identity(),
                    first,
                    len: owned.len(),
                })
            }
            Err(error) => {
                let data = self.data_mut();
                data.bindings.truncate(first);
                data.binding_accesses.truncate(first_access);
                Err(error)
            }
        }
    }

    pub(super) fn capture_fullscreen_bindings(
        &mut self,
        program: &ManagedRasterProgram,
        bindings: &[Binding],
    ) -> Result<std::ops::Range<usize>, GraphError> {
        // A fullscreen draw uses its bindings once. Place its shader reads in
        // the pass directly, without retaining an additional reusable template.
        self.append_bindings(program.bindings(), program.binding_bytes(), bindings, None)
    }

    pub(super) fn use_raster_bindings(
        &mut self,
        program: &ManagedRasterProgram,
        bindings: Option<RasterBindings>,
    ) -> Result<std::ops::Range<usize>, GraphError> {
        let range = RasterBindings::resolve(bindings, self.graph_id(), program)?;
        self.register_raster_binding_reads(&range)?;
        Ok(range)
    }

    pub(super) fn register_raster_binding_reads(
        &mut self,
        bindings: &std::ops::Range<usize>,
    ) -> Result<(), GraphError> {
        // Successful creation is the only publisher of these private ranges.
        // Both arenas are append-only for this Graph identity, and rollback
        // removes only unpublished additions after all existing handles. There
        // is no public invalidation operation within the same Graph.
        if !bindings.is_empty() && !self.data().raster_binding_seen[bindings.start] {
            let accesses = self.data().raster_binding_access_ranges[bindings.start].clone();
            // The trusted Raster contract allows only read-only descriptors
            // and forbids shader side effects/inter-draw synchronization.
            // Creation already validated their immutable ranges and input
            // permissions. Only remaining pass capacity changes on reuse.
            // Compute write footprints keep the separate dispatch path.
            let required = self.data().accesses.len().checked_add(accesses.len());
            if required.is_none_or(|required| required > self.data().capacity.accesses) {
                return Err(capacity_error(
                    GraphCapacityKind::Accesses,
                    self.data().capacity.accesses,
                    required,
                ));
            }
            let data = self.data_mut();
            data.accesses
                .extend_from_slice(&data.binding_accesses[accesses]);
            data.raster_binding_seen[bindings.start] = true;
            // Every nonempty set owns at least one unique binding slot.
            data.raster_binding_sets.push(bindings.start);
        }
        Ok(())
    }

    /// Own a managed Compute dispatch and derive its accesses and workgroup
    /// counts from the reviewed Program and bindings. Image-domain Programs
    /// ceil-divide the selected View's first mip extent by their local size.
    /// The shader must guard fringe invocations. Use [`Self::dispatch_buffer_grid`]
    /// for Programs with a caller-selected buffer grid.
    pub fn dispatch(
        &mut self,
        name: &str,
        program: &ManagedProgram,
        bindings: &[Binding],
    ) -> Result<PassHandle, GraphError> {
        self.build_dispatch(name, program, bindings, DispatchRequest::Direct)
    }

    /// Own a dispatch for a buffer-grid Program. The caller selects the active
    /// workgroup count on X and Y. Z is always one. The Program's reviewed
    /// strides determine the buffer footprints for that grid. Bytes outside
    /// the write footprint are unchanged.
    pub fn dispatch_buffer_grid(
        &mut self,
        name: &str,
        program: &ManagedProgram,
        bindings: &[Binding],
        workgroups: [u32; 2],
    ) -> Result<PassHandle, GraphError> {
        self.build_dispatch(name, program, bindings, DispatchRequest::Grid(workgroups))
    }

    /// Run a reviewed, single-workgroup command encoder. Pass every binding
    /// except the final output. The Graph alone allocates and binds that slot.
    /// The resource keeps the prepared capacity, but the encoder only sees
    /// the active prefix and only that prefix can be consumed.
    pub fn encode_dispatch_indirect(
        &mut self,
        name: &str,
        program: &ManagedProgram,
        bindings: &[Binding],
        capacity: u32,
        count: u32,
    ) -> Result<IndirectDispatchTable, GraphError> {
        if count == 0
            || count > capacity
            || program.dispatch_contract().workgroups != DispatchWorkgroups::EncodeIndirect
        {
            return Err(GraphError::invalid_input(
                "expected a nonempty dispatch table within capacity and its encoder",
            ));
        }
        #[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
        if program.uses_ray_query() {
            return Err(GraphError::invalid_input(
                "dispatch table encoder cannot query a scene",
            ));
        }
        let slot = program.bindings().last().expect("encoder output");
        let size = u64::from(count) * crate::program::DISPATCH_ARGUMENT_BYTES;
        let resources = self.data().resources.len();
        let names = self.data().names.len();
        let buffer = self.buffer(
            "dispatch arguments",
            super::BufferDesc {
                size: u64::from(capacity) * crate::program::DISPATCH_ARGUMENT_BYTES,
            },
        )?;
        let output = Binding {
            group: slot.group,
            binding: slot.binding,
            resource: BindingResource::Buffer {
                buffer,
                offset: 0,
                size,
            },
        };
        if let Err(error) =
            self.build_dispatch(name, program, bindings, DispatchRequest::Encode(output))
        {
            // The pass transaction has rolled back its operands. The new
            // resource and its name have not been published yet.
            let data = self.data_mut();
            data.resources.truncate(resources);
            data.exported.truncate(resources);
            data.names.truncate(names);
            return Err(error);
        }
        Ok(IndirectDispatchTable { buffer, count })
    }

    /// Dispatch with one entry of a table created by [`Self::encode_dispatch_indirect`].
    pub fn dispatch_indirect(
        &mut self,
        name: &str,
        program: &ManagedProgram,
        bindings: &[Binding],
        table: IndirectDispatchTable,
        index: u32,
    ) -> Result<PassHandle, GraphError> {
        self.build_dispatch(
            name,
            program,
            bindings,
            DispatchRequest::Indirect(table, index),
        )
    }

    fn build_dispatch(
        &mut self,
        name: &str,
        program: &ManagedProgram,
        bindings: &[Binding],
        request: DispatchRequest,
    ) -> Result<PassHandle, GraphError> {
        #[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
        if program.uses_ray_query() {
            let scene = program.ray_query_scene().ok_or_else(|| {
                GraphError::invalid_input("bind a ray query scene before dispatch")
            })?;
            if let Some(producer) = scene.producer {
                self.check_as_dependency(producer, 1)?;
            }
        }
        let pass = self.build_pass(name, |graph| {
            let contract = program.dispatch_contract();
            let first_access = graph.data().accesses.len();
            let (active_grid, indirect) = match (request, contract.workgroups) {
                (DispatchRequest::Indirect(table, index), DispatchWorkgroups::Indirect)
                    if index < table.count =>
                {
                    let resource = graph.buffer_id(table.buffer)?;
                    (
                        None,
                        Some((
                            resource,
                            u64::from(index) * crate::program::DISPATCH_ARGUMENT_BYTES,
                        )),
                    )
                }
                (DispatchRequest::Encode(_), DispatchWorkgroups::EncodeIndirect) => (None, None),
                (_, DispatchWorkgroups::Indirect | DispatchWorkgroups::EncodeIndirect)
                | (DispatchRequest::Indirect(..) | DispatchRequest::Encode(_), _) => {
                    return Err(GraphError::invalid_input(
                        "invalid indirect dispatch domain or index",
                    ));
                }
                (DispatchRequest::Grid(grid), _) => (Some(grid), None),
                (DispatchRequest::Direct, _) => (None, None),
            };
            let buffer_grid = BufferGrid::from_dispatch(contract.workgroups, active_grid)?;
            let layout = program.bindings();
            let owned = if let DispatchRequest::Encode(output) = request {
                let n = layout.len() - 1;
                let inputs =
                    graph.append_bindings(&layout[..n], &contract.bytes[..n], bindings, None)?;
                let args =
                    graph.append_bindings(&layout[n..], &contract.bytes[n..], &[output], None)?;
                inputs.start..args.end
            } else {
                graph.append_bindings(layout, contract.bytes, bindings, buffer_grid)?
            };
            graph.validate_dispatch_image_layouts(program.bindings(), owned.clone())?;
            let workgroups = match active_grid {
                Some([x, y]) => [x, y, 1],
                None => {
                    graph.derive_dispatch_workgroups(program, contract.workgroups, owned.clone())?
                }
            };
            let accesses = first_access..graph.data().accesses.len();
            if let Some(left) = graph.conflicting_pass_access(accesses.clone())? {
                let access = &graph.data().accesses[accesses.start + left];
                // Samplers do not append a content access, so resolve its slot
                // from the reviewed non-sampler ordering rather than arena index.
                let slot = program
                    .bindings()
                    .iter()
                    .filter(|slot| slot.kind.descriptor_class() != BindingType::Sampler)
                    .nth(left)
                    .unwrap();
                return Err(graph
                    .resource_error(
                        GraphErrorKind::InvalidInput,
                        "overlapping dispatch read/write footprints are unsupported",
                        access.resource,
                    )
                    .with_range(graph.access_range(access.resource, access.range.clone()))
                    .with_binding(slot.group, slot.binding));
            }
            // This private buffer is newly allocated by the encoder. It cannot
            // alias any user-provided descriptor, including a writable binding.
            if let Some((resource, offset)) = indirect {
                graph.append_access(super::builder::read(
                    resource,
                    offset..offset + crate::program::DISPATCH_ARGUMENT_BYTES,
                    AccessPurpose::Indirect,
                ))?;
            }
            Ok((
                Operation::Dispatch {
                    indirect,
                    #[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
                    scene: program.ray_query_scene().cloned(),
                    program: program.identity(),
                    bindings: owned,
                    workgroups,
                },
                first_access..graph.data().accesses.len(),
                false,
            ))
        })?;
        #[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
        if let Some(producer) = program.ray_query_scene().and_then(|s| s.producer) {
            self.depends_on(pass, producer)?;
        }
        Ok(pass)
    }

    fn validate_dispatch_image_layouts(
        &self,
        layout: &[BindingLayout],
        owned: std::ops::Range<usize>,
    ) -> Result<(), GraphError> {
        // A sampled descriptor uses a read-only native image layout, while a
        // storage descriptor uses GENERAL. Even two reads cannot give the same
        // View those two layouts within one dispatch. Multiple storage reads
        // remain valid; their descriptors share the GENERAL layout.
        for (index, slot) in layout.iter().enumerate() {
            if slot.kind.descriptor_class() != BindingType::SampledImage {
                continue;
            }
            let BindingOperands::ImageView(sampled) = self.data().bindings[owned.start + index]
            else {
                unreachable!("canonical sampled image operand");
            };
            for (other_index, other_slot) in layout.iter().enumerate() {
                if matches!(
                    other_slot.kind,
                    BindingType::StorageImageRead(_) | BindingType::StorageImageWrite(_)
                ) && matches!(self.data().bindings[owned.start + other_index], BindingOperands::ImageView(view)
                    if view.image == sampled.image && view.layer == sampled.layer
                        && view.mip < sampled.mip + sampled.mip_count
                        && sampled.mip < view.mip + view.mip_count)
                {
                    return Err(self
                        .resource_error(
                            GraphErrorKind::InvalidInput,
                            "one dispatch cannot sample and use storage for the same image View",
                            sampled.image.index,
                        )
                        .with_binding(other_slot.group, other_slot.binding));
                }
            }
        }
        Ok(())
    }

    fn derive_dispatch_workgroups(
        &self,
        program: &ManagedProgram,
        domain: DispatchWorkgroups<'_>,
        owned: std::ops::Range<usize>,
    ) -> Result<[u32; 3], GraphError> {
        let (group, binding, scale) = match domain {
            DispatchWorkgroups::Indirect => {
                return Ok([
                    crate::program::MAX_INDIRECT_GROUPS,
                    crate::program::MAX_INDIRECT_GROUPS,
                    1,
                ]);
            }
            DispatchWorkgroups::EncodeIndirect => return Ok([1, 1, 1]),
            DispatchWorkgroups::Fixed(workgroups) => return Ok(workgroups),
            DispatchWorkgroups::BufferGrid2d { .. } => {
                unreachable!("buffer-grid workgroups were validated before capturing bindings")
            }
            DispatchWorkgroups::Image2d { group, binding } => (group, binding, [1, 1]),
            DispatchWorkgroups::ImageGrid2d {
                group,
                binding,
                storage_scale,
            } => (group, binding, storage_scale),
        };
        // The trusted descriptor selects a unique image slot. Resolve the
        // canonical View, including its base mip, without consulting caller data.
        let layout = program.bindings();
        let operands = &self.data().bindings[owned];
        let target = layout
            .iter()
            .position(|slot| slot.group == group && slot.binding == binding)
            .expect("trusted image dispatch target is a declared slot");
        let BindingOperands::ImageView(view) = operands[target] else {
            unreachable!("trusted image dispatch target is an image");
        };
        let [width, height] = self
            .image_desc_at(view.image.index)?
            .mip_extent(view.mip)
            .expect("immutable View has a valid mip extent");
        let (Some(w), Some(h)) = (width.checked_mul(scale[0]), height.checked_mul(scale[1])) else {
            return Err(self
                .resource_error(
                    GraphErrorKind::InvalidInput,
                    "dispatch storage extent overflow",
                    view.image.index,
                )
                .with_binding(group, binding));
        };
        for (slot, operand) in layout.iter().zip(operands) {
            if matches!(
                slot.kind,
                BindingType::StorageImageRead(_) | BindingType::StorageImageWrite(_)
            ) {
                let BindingOperands::ImageView(other) = *operand else {
                    unreachable!("canonical storage image operand");
                };
                if self.image_desc_at(other.image.index)?.mip_extent(other.mip) != Some([w, h]) {
                    return Err(self
                        .resource_error(
                            GraphErrorKind::InvalidInput,
                            "storage image extents differ from the dispatch domain",
                            other.image.index,
                        )
                        .with_binding(slot.group, slot.binding));
                }
            }
        }
        let local = program.workgroup_size();
        Ok([width.div_ceil(local[0]), height.div_ceil(local[1]), 1])
    }

    /// Append canonical owned descriptors and shader-derived accesses using only
    /// prepared storage. The caller's build_pass transaction rolls back failures.
    fn append_bindings(
        &mut self,
        layout: &[BindingLayout],
        bytes: &[u64],
        bindings: &[Binding],
        buffer_grid: Option<BufferGrid<'_>>,
    ) -> Result<std::ops::Range<usize>, GraphError> {
        self.append_bindings_into(layout, bytes, bindings, false, buffer_grid)
    }

    fn append_binding_access(
        &mut self,
        access: ResourceAccess,
        template: bool,
    ) -> Result<(), GraphError> {
        if !template {
            return self.append_access(access);
        }
        self.check_input_access(&access)?;
        if self.data().binding_accesses.len() == self.data().capacity.bindings {
            return Err(capacity_error(
                GraphCapacityKind::Bindings,
                self.data().capacity.bindings,
                self.data().binding_accesses.len().checked_add(1),
            ));
        }
        self.data_mut().binding_accesses.push(access);
        Ok(())
    }

    fn append_bindings_into(
        &mut self,
        layout: &[BindingLayout],
        bytes: &[u64],
        bindings: &[Binding],
        template: bool,
        buffer_grid: Option<BufferGrid<'_>>,
    ) -> Result<std::ops::Range<usize>, GraphError> {
        if bindings.len() != layout.len() {
            return Err(GraphError::new(
                GraphErrorKind::InvalidInput,
                "bindings must cover the complete Program layout",
            ));
        }
        let first = self.data().bindings.len();
        let required = first.checked_add(layout.len());
        if required.is_none_or(|required| required > self.data().capacity.bindings) {
            return Err(capacity_error(
                GraphCapacityKind::Bindings,
                self.data().capacity.bindings,
                required,
            ));
        }
        for (slot, &bytes) in layout.iter().zip(bytes) {
            let mut matches = bindings
                .iter()
                .filter(|input| input.group == slot.group && input.binding == slot.binding);
            let input = matches.next().ok_or_else(|| {
                GraphError::new(GraphErrorKind::InvalidInput, "missing Program binding slot")
                    .with_binding(slot.group, slot.binding)
            })?;
            if matches.next().is_some() {
                return Err(GraphError::new(
                    GraphErrorKind::InvalidInput,
                    "duplicate Program binding slot",
                )
                .with_binding(slot.group, slot.binding));
            }
            let result = (|| {
                let operand = match (slot.kind, input.resource) {
                    (
                        BindingType::Uniform
                        | BindingType::StorageRead
                        | BindingType::StorageWrite
                        | BindingType::StorageReadWrite,
                        BindingResource::Buffer {
                            buffer,
                            offset,
                            size,
                        },
                    ) => {
                        let resource = self.buffer_id(buffer)?;
                        let descriptor = self.buffer_range(resource, offset, size, false)?;
                        if size < slot.min_size {
                            return Err(self
                                .resource_error(
                                    GraphErrorKind::InvalidInput,
                                    "buffer descriptor is smaller than the Program ABI",
                                    resource,
                                )
                                .with_range(super::AccessRange::Buffer(descriptor)));
                        }
                        let bytes = if bytes == crate::program::WHOLE_BINDING {
                            if !size.is_multiple_of(slot.min_size) {
                                return Err(GraphError::invalid_input(
                                    "storage descriptor ends inside an element",
                                ));
                            }
                            size
                        } else {
                            bytes
                        };
                        let footprint = buffer_grid
                            .filter(|grid| {
                                (grid.group, grid.binding) == (slot.group, slot.binding)
                                    || grid.read_bindings.contains(&(slot.group, slot.binding))
                            })
                            .map_or(Some(bytes), |grid| bytes.checked_mul(grid.workgroup_count));
                        let end = footprint
                            .and_then(|bytes| offset.checked_add(bytes))
                            .filter(|&end| end <= descriptor.end)
                            .ok_or_else(|| {
                                self.resource_error(
                                    GraphErrorKind::InvalidInput,
                                    "dispatch footprint exceeds the buffer descriptor",
                                    resource,
                                )
                                .with_range(super::AccessRange::Buffer(descriptor))
                            })?;
                        let (read, write, purpose) = match slot.kind {
                            BindingType::Uniform => (true, false, AccessPurpose::Uniform),
                            BindingType::StorageRead => (true, false, AccessPurpose::StorageRead),
                            BindingType::StorageWrite => (false, true, AccessPurpose::StorageWrite),
                            BindingType::StorageReadWrite => {
                                (true, true, AccessPurpose::StorageReadWrite)
                            }
                            _ => unreachable!(),
                        };
                        self.append_binding_access(
                            ResourceAccess {
                                resource,
                                range: offset..end,
                                read,
                                write,
                                // A read/write slot requires the complete prior prefix.
                                // Untouched bytes therefore also remain valid afterwards.
                                initializes: write,
                                discard_after: false,
                                purpose,
                                stages: slot.stages,
                            },
                            template,
                        )?;
                        BindingOperands::Buffer {
                            resource,
                            range: BufferRange { offset, size },
                        }
                    }
                    (
                        BindingType::SampledImage
                        | BindingType::SampledDepth
                        | BindingType::SampledUint
                        | BindingType::StorageImageRead(_)
                        | BindingType::StorageImageWrite(_),
                        BindingResource::ImageView(view),
                    ) => {
                        let resource = self.image_id(view.image)?;
                        self.single_sample_image(resource)?;
                        let desc = self.image_desc_at(resource)?;
                        if (desc.format == crate::ImageFormat::Rg32Uint)
                            != (slot.kind == BindingType::SampledUint)
                        {
                            return Err(self.resource_error(
                                GraphErrorKind::InvalidInput,
                                "integer image requires a matching typed load",
                                resource,
                            ));
                        }
                        let (read, write, purpose) = match slot.kind {
                            BindingType::SampledDepth
                                if desc.format != crate::ImageFormat::Depth32Float =>
                            {
                                return Err(self.resource_error(
                                    GraphErrorKind::InvalidInput,
                                    "comparison sampling requires a depth view",
                                    resource,
                                ));
                            }
                            BindingType::SampledImage
                            | BindingType::SampledDepth
                            | BindingType::SampledUint => (true, false, AccessPurpose::Sampled),
                            BindingType::StorageImageRead(format)
                            | BindingType::StorageImageWrite(format) => {
                                if !format.supports_storage() {
                                    return Err(self.resource_error(
                                        GraphErrorKind::Unsupported,
                                        "image format does not support storage bindings",
                                        resource,
                                    ));
                                }
                                if desc.format != format {
                                    return Err(self.resource_error(
                                        GraphErrorKind::InvalidInput,
                                        "storage image View format differs from the Program ABI",
                                        resource,
                                    ));
                                }
                                if view.mip_count != 1 {
                                    return Err(self.resource_error(
                                        GraphErrorKind::InvalidInput,
                                        "storage image bindings select exactly one mip level",
                                        resource,
                                    ));
                                }
                                let write = matches!(slot.kind, BindingType::StorageImageWrite(_));
                                (
                                    !write,
                                    write,
                                    if write {
                                        AccessPurpose::StorageWrite
                                    } else {
                                        AccessPurpose::StorageRead
                                    },
                                )
                            }
                            _ => unreachable!(),
                        };
                        // The private immutable View already establishes its
                        // range and aspect. Sampling has no write side effect.
                        let unit = u64::from(view.layer) * u64::from(desc.mip_levels)
                            + u64::from(view.mip);
                        self.append_binding_access(
                            ResourceAccess {
                                resource,
                                range: unit..unit + u64::from(view.mip_count),
                                read,
                                write,
                                initializes: write,
                                discard_after: false,
                                purpose,
                                stages: slot.stages,
                            },
                            template,
                        )?;
                        BindingOperands::ImageView(view)
                    }
                    (
                        kind @ (BindingType::Sampler | BindingType::ComparisonSampler),
                        BindingResource::Sampler(sampler),
                    ) if sampler.compare_depth == (kind == BindingType::ComparisonSampler) => {
                        BindingOperands::Sampler(sampler)
                    }
                    _ => {
                        return Err(GraphError::new(
                            GraphErrorKind::InvalidInput,
                            "binding resource type differs from the Program slot",
                        ));
                    }
                };
                self.data_mut().bindings.push(operand);
                Ok(())
            })();
            result.map_err(|error: GraphError| error.with_binding(slot.group, slot.binding))?;
        }
        Ok(first..self.data().bindings.len())
    }

    pub(super) fn conflicting_pass_access(
        &mut self,
        accesses: std::ops::Range<usize>,
    ) -> Result<Option<usize>, GraphError> {
        let data = self.data_mut();
        super::accesses::conflicting_accesses_in(
            &data.accesses[accesses.clone()],
            |access| (access.resource, access.range.clone(), access.write),
            &mut data.overlap,
        )
        .map(|conflict| conflict.map(|(left, _)| left))
        .map_err(|_| {
            capacity_error(
                GraphCapacityKind::Accesses,
                data.capacity.accesses,
                Some(accesses.len()),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ImageFormat;
    use crate::graph::{BufferDesc, GraphCapacity, GraphPool};

    #[test]
    fn typed_image_loads_require_matching_components() {
        use crate::graph::ImageDesc;
        let mut pool = GraphPool::new(GraphCapacity::default(), 1).unwrap();
        let mut graph = pool.begin().unwrap();
        for desc in [ImageDesc::rg32_uint(2, 3), ImageDesc::rgba16_float(2, 3)] {
            let image = graph.image("typed", desc).unwrap();
            let view = graph.image_view(image, 0, 0).unwrap();
            for kind in [BindingType::SampledImage, BindingType::SampledUint] {
                let slot = BindingLayout {
                    group: 0,
                    binding: 0,
                    kind,
                    stages: crate::program::ShaderStages::COMPUTE,
                    min_size: 0,
                };
                let binding = Binding {
                    group: 0,
                    binding: 0,
                    resource: BindingResource::ImageView(view),
                };
                let accepted = graph
                    .append_bindings(&[slot], &[0], &[binding], None)
                    .is_ok();
                assert_eq!(
                    accepted,
                    (kind == BindingType::SampledUint) == (desc.format == ImageFormat::Rg32Uint)
                );
            }
        }
    }

    #[test]
    fn typed_indirect_commands_are_bounded_private_and_graph_local() {
        use crate::program::{
            ComputeProgramDescriptor, DispatchContract, ShaderBinaries, ShaderStages, WHOLE_BINDING,
        };
        static ENCODE: ComputeProgramDescriptor = ComputeProgramDescriptor {
            entry: "main",
            workgroup_size: [1; 3],
            bindings: &[BindingLayout {
                group: 0,
                binding: 0,
                kind: BindingType::StorageWrite,
                stages: ShaderStages::COMPUTE,
                min_size: 12,
            }],
            dispatch: DispatchContract {
                workgroups: DispatchWorkgroups::EncodeIndirect,
                bytes: &[WHOLE_BINDING],
            },
            shaders: ShaderBinaries::metadata_only(),
        };
        static CONSUME: ComputeProgramDescriptor = ComputeProgramDescriptor {
            entry: "main",
            workgroup_size: [64, 1, 1],
            bindings: &[BindingLayout {
                group: 0,
                binding: 0,
                kind: BindingType::StorageReadWrite,
                stages: ShaderStages::COMPUTE,
                min_size: 8,
            }],
            dispatch: DispatchContract {
                workgroups: DispatchWorkgroups::Indirect,
                bytes: &[WHOLE_BINDING],
            },
            shaders: ShaderBinaries::metadata_only(),
        };
        // SAFETY: Metadata-only fixtures have no executable binary on any backend.
        let (encode, consume) = unsafe {
            (
                ManagedProgram::from_trusted_descriptor(&ENCODE),
                ManagedProgram::from_trusted_descriptor(&CONSUME),
            )
        };
        let mut pool = GraphPool::new(GraphCapacity::default(), 1).unwrap();
        let mut graph = pool.begin().unwrap();
        let output = graph.buffer("pixels", BufferDesc { size: 24 }).unwrap();
        let binding = |size| Binding {
            group: 0,
            binding: 0,
            resource: BindingResource::Buffer {
                buffer: output,
                offset: 0,
                size,
            },
        };
        assert!(
            graph
                .encode_dispatch_indirect("empty", &encode, &[], 4, 0)
                .is_err()
        );
        assert!(
            graph
                .encode_dispatch_indirect("overflow", &encode, &[], 2, 3)
                .is_err()
        );
        assert!(
            graph
                .encode_dispatch_indirect("wrong", &consume, &[], 1, 1)
                .is_err()
        );
        let before = graph.data().resources.len();
        assert!(
            graph
                .encode_dispatch_indirect("extra", &encode, &[binding(8)], 4, 2)
                .is_err()
        );
        assert_eq!(graph.data().resources.len(), before);
        let table = graph
            .encode_dispatch_indirect("scan", &encode, &[], 4, 2)
            .unwrap();
        assert_eq!(graph.buffer_desc(table.buffer).unwrap().size, 48);
        assert!(
            graph
                .data()
                .accesses(0)
                .iter()
                .any(|a| a.purpose == AccessPurpose::StorageWrite && a.range == (0..24))
        );
        assert!(
            graph
                .dispatch("unsafe direct", &consume, &[binding(24)])
                .is_err()
        );
        assert!(
            graph
                .dispatch_indirect("past end", &consume, &[binding(24)], table, 2)
                .is_err()
        );
        assert!(
            graph
                .dispatch_indirect("short tail", &consume, &[binding(12)], table, 0)
                .is_err()
        );
        graph.upload_buffer("clear", output, 0, &[0; 24]).unwrap();
        let pass = graph
            .dispatch_indirect("shade", &consume, &[binding(24)], table, 1)
            .unwrap();
        graph.readback_buffer("result", output, 0, 24).unwrap();
        let plan = graph.compile().unwrap();
        let accesses = plan.data().accesses(pass.index);
        assert!(
            accesses
                .iter()
                .any(|a| a.purpose == AccessPurpose::Indirect && a.range == (12..24))
        );
        assert!(
            accesses
                .iter()
                .any(|a| a.purpose == AccessPurpose::StorageReadWrite && a.range == (0..24))
        );
        drop(plan);
        let mut next = pool.begin().unwrap();
        assert_eq!(
            next.dispatch_indirect("expired", &consume, &[], table, 0)
                .unwrap_err()
                .kind(),
            GraphErrorKind::WrongOwner
        );
    }

    #[test]
    fn binding_set_creation_rolls_back_partial_operands_and_keeps_published_sets() {
        let mut pool = GraphPool::new(
            GraphCapacity {
                bindings: 3,
                ..GraphCapacity::default()
            },
            1,
        )
        .unwrap();
        let mut graph = pool.begin().unwrap();
        let uniform = graph.buffer("uniform", BufferDesc { size: 16 }).unwrap();
        let image = graph
            .image("texture", super::super::ImageDesc::rgba8(2, 2))
            .unwrap();
        let view = graph.image_view(image, 0, 0).unwrap();
        let mut inputs = [
            Binding {
                group: 0,
                binding: 0,
                resource: BindingResource::Buffer {
                    buffer: uniform,
                    offset: 0,
                    size: 16,
                },
            },
            Binding {
                group: 1,
                binding: 0,
                resource: BindingResource::ImageView(view),
            },
            Binding {
                group: 1,
                binding: 1,
                resource: BindingResource::ImageView(view),
            },
        ];
        let program = ManagedRasterProgram::textured_mesh();
        assert_eq!(
            graph.raster_bindings(&program, &inputs).unwrap_err().kind(),
            GraphErrorKind::InvalidInput
        );
        assert!(graph.data().bindings.is_empty());
        assert!(graph.data().binding_accesses.is_empty());
        assert!(
            graph.data().accesses.is_empty(),
            "set creation must not select resource contents"
        );
        inputs[2].resource = BindingResource::Sampler(SamplerDescriptor::NearestClamp);
        let published = graph.raster_bindings(&program, &inputs).unwrap();
        assert_eq!(graph.data().bindings.len(), 3);
        assert_eq!(graph.data().binding_accesses.len(), 2);
        assert_eq!(
            graph.raster_bindings(&program, &inputs).unwrap_err().kind(),
            GraphErrorKind::CapacityExhausted
        );
        assert_eq!(
            graph
                .use_raster_bindings(&program, Some(published))
                .unwrap(),
            0..3
        );
        assert_eq!(graph.data().accesses.len(), 2);
        assert_eq!(
            graph
                .use_raster_bindings(&program, Some(published))
                .unwrap(),
            0..3
        );
        assert_eq!(
            graph.data().accesses.len(),
            2,
            "each pass consumes a set only once"
        );
    }

    #[test]
    fn raster_binding_set_expires_with_its_loaded_program_version() {
        use crate::program::{RasterProgramDescriptor, RasterShaderStages, ShaderBinaries};

        let embedded = ManagedRasterProgram::mesh();
        let load_mesh = || {
            // SAFETY: These are the unchanged Vulkan mesh shaders and use the
            // exact ABI and behavior of the embedded mesh Program.
            unsafe {
                ManagedRasterProgram::from_trusted_owned_descriptor(RasterProgramDescriptor {
                    shaders: ShaderBinaries::vulkan(RasterShaderStages {
                        vertex: include_bytes!(
                            "../../shaders/raster/generated/vulkan/mesh.vert.spv"
                        )
                        .as_slice(),
                        fragment: Some(
                            include_bytes!("../../shaders/raster/generated/vulkan/mesh.frag.spv")
                                .as_slice(),
                        ),
                    }),
                    ..embedded.descriptor()
                })
            }
            .unwrap()
        };
        let mut pool = GraphPool::new(GraphCapacity::default(), 1).unwrap();
        let mut graph = pool.begin().unwrap();
        let first_program = load_mesh();
        let bindings = graph.raster_bindings(&first_program, &[]).unwrap();
        assert!(
            graph
                .use_raster_bindings(&first_program.clone(), Some(bindings))
                .is_ok()
        );
        drop(first_program);

        let next_program = load_mesh();
        assert_eq!(
            graph
                .use_raster_bindings(&next_program, Some(bindings))
                .unwrap_err()
                .kind(),
            GraphErrorKind::InvalidInput
        );
        let next_bindings = graph.raster_bindings(&next_program, &[]).unwrap();
        assert!(
            graph
                .use_raster_bindings(&next_program, Some(next_bindings))
                .is_ok()
        );
    }

    #[test]
    fn empty_sets_are_bounded_program_local_and_expire_with_the_graph() {
        let mut pool = GraphPool::new(
            GraphCapacity {
                bindings: 0,
                ..GraphCapacity::default()
            },
            2,
        )
        .unwrap();
        let mut graph = pool.begin().unwrap();
        let program = ManagedRasterProgram::mesh();
        let published = graph.raster_bindings(&program, &[]).unwrap();
        for _ in 0..128 {
            assert_eq!(graph.raster_bindings(&program, &[]).unwrap(), published);
        }
        assert!(graph.data().bindings.is_empty());
        assert!(graph.data().binding_accesses.is_empty());
        assert!(graph.data().raster_binding_sets.is_empty());
        assert_eq!(
            graph
                .use_raster_bindings(&ManagedRasterProgram::mesh_hdr(), Some(published))
                .unwrap_err()
                .kind(),
            GraphErrorKind::InvalidInput
        );
        assert_eq!(
            graph
                .use_raster_bindings(&ManagedRasterProgram::textured_mesh(), None)
                .unwrap_err()
                .kind(),
            GraphErrorKind::InvalidInput
        );
        assert!(
            graph
                .use_raster_bindings(&program, None)
                .unwrap()
                .is_empty()
        );
        let mut other = pool.begin().unwrap();
        assert_eq!(
            other
                .use_raster_bindings(&program, Some(published))
                .unwrap_err()
                .kind(),
            GraphErrorKind::WrongOwner
        );
        drop(other);
        drop(graph);
        let mut recycled = pool.begin().unwrap();
        assert_eq!(
            recycled
                .use_raster_bindings(&program, Some(published))
                .unwrap_err()
                .kind(),
            GraphErrorKind::WrongOwner
        );
    }

    #[test]
    fn unused_sets_do_not_create_reads_or_require_initialized_contents() {
        let mut pool = GraphPool::new(GraphCapacity::default(), 1).unwrap();
        let mut graph = pool.begin().unwrap();
        let uniform = graph
            .buffer("uninitialized uniform", BufferDesc { size: 16 })
            .unwrap();
        let image = graph
            .image(
                "uninitialized texture",
                super::super::ImageDesc::rgba8(2, 2),
            )
            .unwrap();
        let view = graph.image_view(image, 0, 0).unwrap();
        let inputs = [
            Binding {
                group: 0,
                binding: 0,
                resource: BindingResource::Buffer {
                    buffer: uniform,
                    offset: 0,
                    size: 16,
                },
            },
            Binding {
                group: 1,
                binding: 0,
                resource: BindingResource::ImageView(view),
            },
            Binding {
                group: 1,
                binding: 1,
                resource: BindingResource::Sampler(SamplerDescriptor::NearestClamp),
            },
        ];
        graph
            .raster_bindings(&ManagedRasterProgram::textured_mesh(), &inputs)
            .unwrap();
        assert_eq!(graph.compile().unwrap().pass_count(), 0);
    }

    #[test]
    fn sampled_and_storage_reads_share_only_disjoint_image_subresources() {
        use crate::program::ShaderStages;
        let mut pool = GraphPool::new(GraphCapacity::default(), 1).unwrap();
        let mut graph = pool.begin().unwrap();
        let image = graph
            .image(
                "two layers",
                super::super::ImageDesc {
                    array_layers: 2,
                    ..super::super::ImageDesc::rgba16_float(3, 5)
                },
            )
            .unwrap();
        let first = graph.image_view(image, 0, 0).unwrap();
        let second = graph.image_view(image, 0, 1).unwrap();
        let mut layout = [
            BindingLayout {
                group: 0,
                binding: 0,
                kind: BindingType::SampledImage,
                stages: ShaderStages::COMPUTE,
                min_size: 0,
            },
            BindingLayout {
                group: 0,
                binding: 1,
                kind: BindingType::StorageImageRead(ImageFormat::Rgba16Float),
                stages: ShaderStages::COMPUTE,
                min_size: 0,
            },
        ];
        for (other, accepted) in [(first, false), (second, true)] {
            let operands = [first, other].map(BindingResource::ImageView);
            let input = std::array::from_fn::<_, 2, _>(|index| Binding {
                group: 0,
                binding: index as u32,
                resource: operands[index],
            });
            let owned = graph
                .append_bindings(&layout, &[0, 0], &input, None)
                .unwrap();
            let result = graph.validate_dispatch_image_layouts(&layout, owned);
            if accepted {
                result.unwrap();
            } else {
                assert_eq!(result.unwrap_err().kind(), GraphErrorKind::InvalidInput);
            }
        }
        // Read/read aliasing is allowed when both descriptors use the same
        // storage image layout. Rejecting every duplicate image is too broad.
        layout[0].kind = layout[1].kind;
        let input = std::array::from_fn::<_, 2, _>(|index| Binding {
            group: 0,
            binding: index as u32,
            resource: BindingResource::ImageView(first),
        });
        let owned = graph
            .append_bindings(&layout, &[0, 0], &input, None)
            .unwrap();
        graph
            .validate_dispatch_image_layouts(&layout, owned)
            .unwrap();
    }

    #[test]
    fn reviewed_dispatch_footprints_cover_each_slot_and_fit_the_abi() {
        for program in [
            ManagedProgram::uniform_readback(),
            ManagedProgram::storage_readback(),
            ManagedProgram::sampled_readback(),
            ManagedProgram::sampled_float_readback(),
        ] {
            let contract = program.dispatch_contract();
            assert_eq!(contract.workgroups, DispatchWorkgroups::Fixed([1, 1, 1]));
            assert_eq!(contract.bytes.len(), program.bindings().len());
            for (slot, &bytes) in program.bindings().iter().zip(contract.bytes) {
                assert_eq!(slot.stages, crate::program::ShaderStages::COMPUTE);
                match slot.kind {
                    BindingType::Uniform
                    | BindingType::StorageRead
                    | BindingType::StorageWrite
                    | BindingType::StorageReadWrite => {
                        assert!(bytes > 0 && bytes <= slot.min_size)
                    }
                    BindingType::SampledImage
                    | BindingType::SampledDepth
                    | BindingType::SampledUint
                    | BindingType::StorageImageRead(_)
                    | BindingType::StorageImageWrite(_)
                    | BindingType::Sampler
                    | BindingType::ComparisonSampler => assert_eq!(bytes, 0),
                }
            }
        }
    }

    #[test]
    fn partial_atomic_updates_require_the_entire_prior_prefix() {
        let mut pool = GraphPool::new(GraphCapacity::default(), 1).unwrap();
        for initialized in [4, 8] {
            let mut graph = pool.begin().unwrap();
            let buffer = graph
                .buffer("page requests", BufferDesc { size: 8 })
                .unwrap();
            graph
                .upload_buffer("clear", buffer, 0, &[0; 8][..initialized])
                .unwrap();
            let layout = [BindingLayout {
                group: 0,
                binding: 0,
                kind: BindingType::StorageReadWrite,
                stages: crate::program::ShaderStages::COMPUTE,
                min_size: 8,
            }];
            let binding = [Binding {
                group: 0,
                binding: 0,
                resource: BindingResource::Buffer {
                    buffer,
                    offset: 0,
                    size: 8,
                },
            }];
            graph
                .build_pass("mark", |graph| {
                    let first = graph.data().accesses.len();
                    graph.append_bindings(&layout, &[8], &binding, None)?;
                    Ok((
                        Operation::Declared(crate::graph::PassKind::Compute),
                        first..graph.data().accesses.len(),
                        false,
                    ))
                })
                .unwrap();
            graph.readback_buffer("result", buffer, 0, 8).unwrap();
            let plan = graph.compile();
            if initialized == 8 {
                assert!(
                    plan.unwrap()
                        .ordered_pass_names()
                        .eq(["clear", "mark", "result"])
                );
            } else {
                assert_eq!(plan.unwrap_err().kind(), GraphErrorKind::UninitializedRead);
            }
        }
    }

    #[test]
    fn buffer_grid_initializes_only_the_active_workgroups() {
        let mut pool = GraphPool::new(GraphCapacity::default(), 1).unwrap();
        for (workgroups, read_size, succeeds) in
            [([2, 3], 48, true), ([1, 3], 24, true), ([1, 3], 28, false)]
        {
            let mut graph = pool.begin().unwrap();
            let output = graph.buffer("grid", BufferDesc { size: 80 }).unwrap();
            let layout = [BindingLayout {
                group: 1,
                binding: 2,
                kind: BindingType::StorageWrite,
                stages: crate::program::ShaderStages::COMPUTE,
                min_size: 8,
            }];
            let bindings = [Binding {
                group: 1,
                binding: 2,
                resource: BindingResource::Buffer {
                    buffer: output,
                    offset: 16,
                    size: 64,
                },
            }];
            let grid = BufferGrid::from_dispatch(
                DispatchWorkgroups::BufferGrid2d {
                    group: 1,
                    binding: 2,
                    read_bindings: &[],
                    max_workgroups: [2, 3],
                },
                Some(workgroups),
            )
            .unwrap();

            // Exercise the production access builder without importing a
            // placeholder native shader that cannot initialize the grid.
            graph
                .build_pass("tile lists", |graph| {
                    let start = graph.data().accesses.len();
                    graph.append_bindings(&layout, &[8], &bindings, grid)?;
                    Ok((
                        Operation::Declared(crate::graph::PassKind::Compute),
                        start..graph.data().accesses.len(),
                        false,
                    ))
                })
                .unwrap();
            graph
                .readback_buffer("active lists", output, 16, read_size)
                .unwrap();
            let result = graph.compile();
            if succeeds {
                assert_eq!(
                    result.unwrap().ordered_pass_names().collect::<Vec<_>>(),
                    ["tile lists", "active lists"]
                );
            } else {
                assert_eq!(
                    result.unwrap_err().kind(),
                    GraphErrorKind::UninitializedRead
                );
            }
        }
    }

    #[test]
    fn buffer_grid_rejects_invalid_workgroups_and_an_output_too_small_for_the_grid() {
        let domain = DispatchWorkgroups::BufferGrid2d {
            group: 0,
            binding: 0,
            read_bindings: &[],
            max_workgroups: [u32::MAX; 2],
        };
        for workgroups in [[0, 1], [1, 0]] {
            assert!(BufferGrid::from_dispatch(domain, Some(workgroups)).is_err());
        }
        let small_domain = DispatchWorkgroups::BufferGrid2d {
            group: 0,
            binding: 0,
            read_bindings: &[],
            max_workgroups: [4; 2],
        };
        assert!(BufferGrid::from_dispatch(small_domain, Some([1, 5])).is_err());
        let mut pool = GraphPool::new(GraphCapacity::default(), 1).unwrap();
        let mut graph = pool.begin().unwrap();
        let output = graph.buffer("grid", BufferDesc { size: 32 }).unwrap();
        let layout = [BindingLayout {
            group: 0,
            binding: 0,
            kind: BindingType::StorageWrite,
            stages: crate::program::ShaderStages::COMPUTE,
            min_size: 8,
        }];
        let bindings = [Binding {
            group: 0,
            binding: 0,
            resource: BindingResource::Buffer {
                buffer: output,
                offset: 4,
                size: 28,
            },
        }];
        for workgroups in [[2, 2], [u32::MAX, u32::MAX]] {
            let error = graph
                .append_bindings(
                    &layout,
                    &[8],
                    &bindings,
                    BufferGrid::from_dispatch(domain, Some(workgroups)).unwrap(),
                )
                .unwrap_err();
            assert_eq!(error.kind(), GraphErrorKind::InvalidInput);
        }
    }

    #[test]
    fn plan_retains_program_and_complete_canonical_descriptors_separately_from_footprints() {
        let mut pool = GraphPool::new(GraphCapacity::default(), 1).unwrap();
        let mut graph = pool.begin().unwrap();
        let source = graph.buffer("uniform", BufferDesc { size: 64 }).unwrap();
        let output = graph.buffer("output", BufferDesc { size: 64 }).unwrap();
        graph.upload_buffer("seed", source, 16, &[0; 16]).unwrap();
        let dispatch = {
            let bindings = [
                Binding {
                    group: 1,
                    binding: 0,
                    resource: crate::graph::BindingResource::Buffer {
                        buffer: output,
                        offset: 32,
                        size: 32,
                    },
                },
                Binding {
                    group: 0,
                    binding: 0,
                    resource: crate::graph::BindingResource::Buffer {
                        buffer: source,
                        offset: 16,
                        size: 48,
                    },
                },
            ];
            graph
                .dispatch("dispatch", &ManagedProgram::uniform_readback(), &bindings)
                .unwrap()
        };
        graph.readback_buffer("result", output, 32, 16).unwrap();
        let plan = graph.compile().unwrap();
        let plan = plan.data();
        let Operation::Dispatch {
            program,
            bindings,
            workgroups,
            ..
        } = &plan.passes[dispatch.index].operation
        else {
            panic!("expected the owned dispatch operation");
        };
        assert_eq!(*program, ManagedProgram::uniform_readback().identity());
        assert_eq!(*workgroups, [1, 1, 1]);
        let operands = &plan.bindings[bindings.clone()];
        assert_eq!(operands.len(), 2);
        assert_eq!(
            match operands[0] {
                BindingOperands::Buffer { resource, .. } => resource,
                _ => panic!(),
            },
            source.index
        );
        assert_eq!(
            match operands[0] {
                BindingOperands::Buffer { range, .. } => range,
                _ => panic!(),
            },
            BufferRange {
                offset: 16,
                size: 48
            }
        );
        assert_eq!(
            match operands[1] {
                BindingOperands::Buffer { resource, .. } => resource,
                _ => panic!(),
            },
            output.index
        );
        assert_eq!(
            match operands[1] {
                BindingOperands::Buffer { range, .. } => range,
                _ => panic!(),
            },
            BufferRange {
                offset: 32,
                size: 32
            }
        );
        let accesses = plan.accesses(dispatch.index);
        assert_eq!(accesses[0].range, 16..32);
        assert_eq!(accesses[0].purpose, AccessPurpose::Uniform);
        assert_eq!(accesses[1].range, 32..48);
        assert_eq!(accesses[1].purpose, AccessPurpose::StorageWrite);
    }
}
