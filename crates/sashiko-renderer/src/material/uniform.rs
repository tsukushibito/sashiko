//! Transient and resident argument buffers for all material projections.

use sashiko_renderer_core::{
    graph::{
        Binding, BindingResource, BufferDesc, BufferHandle, Graph, GraphError, ImportBuffer,
        PassHandle, RasterBindings, ResourceKey,
    },
    program::{BindingType, MAX_RASTER_BINDINGS, ManagedRasterProgram},
    runtime::{ExecutionError, FrameSubmission, Runtime},
};

use super::{AlphaMode, MaterialMode};

/// Argument size reserved for terrain, leaf and character programs.
pub const MATERIAL_BYTES: usize = 64;

const SIZE: u64 = MATERIAL_BYTES as u64;

/// PBR material constants uploaded into the current Graph. The buffer and its
/// alpha classification originate from the same checked CPU input.
#[derive(Clone, Copy, Debug)]
pub struct MaterialUniform {
    buffer: BufferHandle,
    bytes: u64,
    graph: u64,
    mode: MaterialMode,
}

impl MaterialUniform {
    /// Graph-local buffer containing the encoded PBR factors.
    pub const fn buffer(self) -> BufferHandle {
        self.buffer
    }

    /// Buffer class used for material uploads and resident registrations.
    pub const DESC: BufferDesc = BufferDesc { size: SIZE };

    pub(super) fn append_arguments(
        graph: &mut Graph,
        name: &str,
        bytes: &[u8],
        capacity: usize,
        mode: MaterialMode,
    ) -> Result<Self, GraphError> {
        // Transient arguments share one physical buffer class per recipe.
        // Only the initialized logical range can be bound or read back.
        let size = bytes.len().max(capacity) as u64;
        let buffer = graph.buffer(name, BufferDesc { size })?;
        graph.upload_buffer(name, buffer, 0, bytes)?;
        Ok(Self {
            buffer,
            bytes: bytes.len() as u64,
            graph: graph.graph_id(),
            mode,
        })
    }

    pub(crate) fn import_snapshot(
        graph: &mut Graph,
        name: &str,
        snapshot: &ImportBuffer,
        mode: MaterialMode,
    ) -> Result<Self, GraphError> {
        Ok(Self {
            buffer: graph.import_buffer(name, snapshot)?,
            bytes: snapshot.desc().size,
            graph: graph.graph_id(),
            mode,
        })
    }
    pub const fn alpha_mode(self) -> AlphaMode {
        self.mode.alpha()
    }

    /// Keep the uploaded data available to later Graphs.
    pub fn export(self, graph: &mut Graph) -> Result<(), GraphError> {
        self.check_graph(graph)?;
        graph.export_buffer(self.buffer)
    }

    /// Acquire the export from the matching accepted submission.
    pub fn accept(
        self,
        submission: &FrameSubmission,
    ) -> Result<ResidentMaterialUniform, ExecutionError> {
        let snapshot = submission.export_buffer(self.buffer)?;
        Ok(ResidentMaterialUniform {
            key: snapshot.key(),
            snapshot: Some(snapshot),
            mode: self.mode,
        })
    }

    /// Request a CPU copy while keeping the Graph buffer private.
    pub fn readback(self, graph: &mut Graph, name: &str) -> Result<PassHandle, GraphError> {
        self.check_graph(graph)?;
        graph.readback_buffer(name, self.buffer, 0, self.bytes)
    }

    /// Construct read-only Raster bindings with this uniform at group 0, slot
    /// 1. Supply the Program's remaining operands in `other`.
    pub fn raster_bindings(
        self,
        graph: &mut Graph,
        program: &ManagedRasterProgram,
        other: &[Binding],
    ) -> Result<RasterBindings, GraphError> {
        let uniform = self.binding(graph)?;
        let factors = program
            .bindings()
            .iter()
            .zip(program.binding_bytes())
            .find(|(layout, _)| (layout.group, layout.binding) == (0, 1));
        if !factors.is_some_and(|(layout, &bytes)| {
            layout.kind == BindingType::Uniform
                && layout.min_size == self.bytes
                && bytes == self.bytes
        }) || other.len() >= MAX_RASTER_BINDINGS
        {
            return Err(GraphError::invalid_input(
                "PBR material argument range differs from group 0, slot 1",
            ));
        }
        let mut bindings = [uniform; MAX_RASTER_BINDINGS];
        let count = 1 + other.len();
        bindings[1..count].copy_from_slice(other);
        graph.raster_bindings(program, &bindings[..count])
    }

    pub(crate) fn binding(self, graph: &Graph) -> Result<Binding, GraphError> {
        self.check_graph(graph)?;
        Ok(Binding {
            group: 0,
            binding: 1,
            resource: BindingResource::Buffer {
                buffer: self.buffer,
                offset: 0,
                size: self.bytes,
            },
        })
    }

    fn check_graph(self, graph: &Graph) -> Result<(), GraphError> {
        if self.graph == graph.graph_id() {
            Ok(())
        } else {
            Err(GraphError::invalid_input(
                "PBR material uniform belongs to another Graph",
            ))
        }
    }
}

/// Accepted immutable material data. Replace it by uploading and accepting a
/// new material, then release the old registration.
#[derive(Debug)]
#[must_use = "release the registration when the material is no longer needed"]
pub struct ResidentMaterialUniform {
    key: ResourceKey,
    snapshot: Option<ImportBuffer>,
    pub(crate) mode: MaterialMode,
}

impl ResidentMaterialUniform {
    pub const fn alpha_mode(&self) -> AlphaMode {
        self.mode.alpha()
    }

    /// Import the scheduled contents of this material without waiting for GPU
    /// completion. The Runtime retains them through every accepted consumer.
    pub fn import(&self, graph: &mut Graph, name: &str) -> Result<MaterialUniform, GraphError> {
        MaterialUniform::import_snapshot(graph, name, self.snapshot()?, self.mode)
    }
    pub(crate) fn snapshot(&self) -> Result<&ImportBuffer, GraphError> {
        self.snapshot
            .as_ref()
            .ok_or_else(|| GraphError::invalid_input("PBR material snapshot is not available"))
    }

    /// Unregister the material. Previously accepted work keeps its leases.
    /// On failure, the registration remains available for a retry.
    pub fn release(&mut self, runtime: &mut Runtime) -> Result<(), ExecutionError> {
        runtime.delete(self.key)?;
        self.snapshot = None;
        Ok(())
    }
}
