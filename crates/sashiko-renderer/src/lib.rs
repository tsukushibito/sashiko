//! Reusable scene geometry, camera pipelines and display composition.
//!
//! Implement [`pipeline::ViewPipeline`] over a [`pipeline::GeometryScene`]
//! or supply your own [`pipeline::ViewScene`]. The driver owns the graph
//! transaction and publishes view updates only on an accepted submission.
#![deny(unsafe_code)]

pub use sashiko_renderer_core as core;

pub mod camera;
pub mod canvas;
pub mod frames;
pub mod geometry;
pub mod instance;
pub mod inverse;
pub mod mesh;
pub mod passes;
pub mod pipeline;
pub mod shader_assets;
pub mod shader_binaries;
pub mod shadow_tiles;
pub mod techniques;
pub mod view;

/// Result shared by asset preparation, rendering and host integration.
pub type PipelineResult<T> = Result<T, Box<dyn std::error::Error>>;

/// Recovery actions for capacity failures during asset preparation.
pub use sashiko_renderer_core::capacity::{CapacityRecovery, RuntimeCapacityError};

pub use sashiko_renderer_core::graph::{GraphCapacityError, GraphCapacityKind};

/// The capacity contract that prevented an asset change.
#[derive(Debug, Clone, Copy)]
pub enum AssetCapacity {
    Runtime(RuntimeCapacityError),
    Graph(GraphCapacityError),
}
impl AssetCapacity {
    pub fn recovery(self) -> CapacityRecovery {
        match self {
            Self::Runtime(details) => details.recovery,
            Self::Graph(details) => match details.kind {
                GraphCapacityKind::Slots
                | GraphCapacityKind::ImportRangeSlots
                | GraphCapacityKind::SnapshotInputs
                    if details.limit > 0
                        && details
                            .required
                            .is_some_and(|needed| needed > details.limit) =>
                {
                    CapacityRecovery::ReleaseOwners
                }
                _ => CapacityRecovery::Prepare,
            },
        }
    }
}

/// Asset-change failure, retaining backend diagnostics for error reporting.
#[derive(Debug)]
pub struct AssetPrepareError(Box<dyn std::error::Error>);
impl From<Box<dyn std::error::Error>> for AssetPrepareError {
    fn from(error: Box<dyn std::error::Error>) -> Self {
        Self(error)
    }
}
impl From<core::graph::GraphError> for AssetPrepareError {
    fn from(error: core::graph::GraphError) -> Self {
        Self(Box::new(error))
    }
}
impl From<core::runtime::ExecutionError> for AssetPrepareError {
    fn from(error: core::runtime::ExecutionError) -> Self {
        Self(Box::new(error))
    }
}
impl From<core::runtime::TextureUploadError> for AssetPrepareError {
    fn from(error: core::runtime::TextureUploadError) -> Self {
        Self(Box::new(error))
    }
}
impl AssetPrepareError {
    fn causes(&self) -> impl Iterator<Item = &(dyn std::error::Error + 'static)> {
        std::iter::successors(Some(self.0.as_ref()), |error| error.source())
    }

    /// Native-independent cause when a runtime operation failed during the change.
    pub fn execution_kind(&self) -> Option<core::runtime::ExecutionErrorKind> {
        self.causes()
            .find_map(|error| error.downcast_ref::<core::runtime::ExecutionError>())
            .map(|error| error.kind())
    }

    pub fn capacity(&self) -> Option<AssetCapacity> {
        for error in self.causes() {
            if let Some(details) = error.downcast_ref::<RuntimeCapacityError>() {
                return Some(AssetCapacity::Runtime(*details));
            }
            if let Some(details) = error
                .downcast_ref::<sashiko_renderer_core::runtime::ExecutionError>()
                .and_then(|e| e.capacity())
            {
                return Some(AssetCapacity::Runtime(details));
            }
            if let Some(details) = error
                .downcast_ref::<core::graph::GraphError>()
                .and_then(|e| e.capacity())
            {
                return Some(AssetCapacity::Graph(details));
            }
        }
        None
    }
}
impl std::fmt::Display for AssetPrepareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
impl std::error::Error for AssetPrepareError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.0.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_transfer_keeps_graph_capacity_recovery() {
        let graph_error =
            core::graph::GraphError::capacity_error(GraphCapacityKind::Slots, 1, Some(2));
        let error = AssetPrepareError::from(core::runtime::TextureUploadError::Graph(graph_error));
        assert_eq!(
            error.capacity().unwrap().recovery(),
            CapacityRecovery::ReleaseOwners
        );
        assert_eq!(error.execution_kind(), None);
    }

    #[test]
    fn pending_window_frame_preserves_poll_recovery() {
        let details = RuntimeCapacityError::new(
            core::capacity::RuntimeCapacityKind::PresentationSlots,
            CapacityRecovery::Poll,
            Some(1),
            Some(2),
        );
        let error = AssetPrepareError(Box::new(details));
        assert!(
            matches!(error.capacity(), Some(AssetCapacity::Runtime(found)) if found == details)
        );
    }
}
