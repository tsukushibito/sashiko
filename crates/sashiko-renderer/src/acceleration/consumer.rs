//! Publication of per-consumer resources is coupled to queue acceptance.
//! Updating the table and consuming temporal history are independent steps.
use super::*;
use crate::core::graph::ResourceKey;

pub(super) struct Consumer {
    key: ResourceKey,
    accepted: SceneVersion,
    staged: Option<SceneVersion>,
}

pub(crate) struct Selection {
    pub view: RayTracingSceneView,
    pub refresh: bool,
    index: usize,
    version: SceneVersion,
}

pub(crate) struct HistoryUpdate<'a> {
    staged: &'a mut u64,
    requested: u64,
}
impl HistoryUpdate<'_> {
    pub fn needs_reset(&self) -> bool {
        *self.staged != self.requested
    }
    pub fn recorded(&mut self) {
        *self.staged = self.requested;
    }
}

impl AccelerationStructureManager {
    // Only changed at registration / teardown, never while recording a frame.
    pub(crate) fn register_consumer(&mut self, key: ResourceKey) {
        self.consumers.push(Consumer {
            key,
            accepted: SceneVersion::default(),
            staged: None,
        });
    }
    pub(crate) fn release_consumer(
        &mut self,
        rt: &mut Runtime,
        key: ResourceKey,
    ) -> crate::pipeline::PipelineResult<()> {
        let index = self
            .consumers
            .iter()
            .position(|c| c.key == key)
            .ok_or("unregistered AS consumer")?;
        rt.delete(key)?;
        self.consumers.swap_remove(index);
        Ok(())
    }

    pub(crate) fn select(&self, g: &Graph, key: ResourceKey) -> Result<Selection, GraphError> {
        let pending = self
            .pending
            .as_ref()
            .filter(|p| p.graph == g.graph_id() && p.scene == self.scene.version.content)
            .ok_or_else(|| GraphError::invalid_input("record AS after the last scene edit"))?;
        let (index, consumer) = self
            .consumers
            .iter()
            .enumerate()
            .find(|(_, c)| c.key == key && c.staged.is_none())
            .ok_or_else(|| {
                GraphError::invalid_input("unregistered or already bound AS consumer")
            })?;
        let view = pending
            .view
            .as_ref()
            .or(self.current.as_ref())
            .ok_or_else(|| GraphError::invalid_input("no complete AS scene"))?;
        let version = if pending.view.is_some() {
            pending.target
        } else {
            self.published
        };
        let refresh = version.surfaces != consumer.accepted.surfaces;
        if refresh && pending.stats.deferred != 0 {
            // Today's geometry cannot reconstruct yesterday's missing table.
            return Err(GraphError::invalid_input(
                "AS consumer must wait for a complete generation",
            ));
        }
        Ok(Selection {
            view: view.clone(),
            refresh,
            index,
            version,
        })
    }

    pub(crate) fn stage_consumer(&mut self, selection: Selection) -> HistoryUpdate<'_> {
        let c = &mut self.consumers[selection.index];
        let staged = c.staged.insert(SceneVersion {
            history: c.accepted.history,
            ..selection.version
        });
        HistoryUpdate {
            staged: &mut staged.history,
            requested: selection.version.history,
        }
    }

    pub(super) fn accept_consumers(&mut self) {
        for consumer in &mut self.consumers {
            if let Some(version) = consumer.staged.take() {
                consumer.accepted = version;
            }
        }
    }
    pub(super) fn cancel_consumers(&mut self) {
        for consumer in &mut self.consumers {
            consumer.staged = None;
        }
    }
}
