//! Per-view Hi-Z. Import the accepted levels, read them before the prepass,
//! overwrite after it, and publish their projection only on GPU acceptance.
use crate::pbr::{MapFrame, MapHistory, MapUpdates, ShadowHistoryError, ShadowKey};
use sashiko_renderer_core::{
    graph::{Graph, GraphError, ImageDesc, ImageHandle},
    runtime::{FrameSubmission, Runtime},
};

pub(super) const NAMES: [&str; 2] = ["camera Hi-Z 4", "camera Hi-Z 16"];

#[derive(Clone, Copy)]
pub(crate) struct Projection {
    pub matrix: [[f32; 4]; 4],
    pub extent: [u32; 2],
}

#[derive(Clone, Copy)]
pub(crate) struct Targets {
    pub images: [ImageHandle; 2],
    pub previous: Option<Projection>,
    pub current: Projection,
}

#[derive(Default)]
pub(crate) struct History {
    maps: [MapHistory<1>; 2],
    previous: Option<Projection>,
}

pub(crate) struct Pending {
    maps: [MapFrame<1>; 2],
    pub targets: Targets,
}

pub(crate) struct Updates {
    maps: [MapUpdates<1>; 2],
    projection: Projection,
}

impl History {
    pub(crate) fn begin(
        &self,
        graph: &mut Graph,
        levels: [ImageDesc; 2],
        current: Projection,
    ) -> Result<Pending, GraphError> {
        let mut level = |i: usize| {
            let mut map = self.maps[i].begin_maps(
                graph,
                levels[i],
                [NAMES[i]],
                [ShadowKey::new(current.matrix, 0)],
            )?;
            // Matching projection alone says nothing about moving occluders.
            map.mark_written(0);
            Ok::<_, GraphError>(map)
        };
        let maps = [level(0)?, level(1)?];
        let targets = Targets {
            images: maps.each_ref().map(|m| m.target(0)),
            previous: self.previous.filter(|p| p.extent == current.extent),
            current,
        };
        Ok(Pending { maps, targets })
    }

    pub(crate) fn check(&self, graph: u64, updates: &Updates) -> Result<(), ShadowHistoryError> {
        for (map, update) in self.maps.iter().zip(&updates.maps) {
            map.check_updates(graph, update)?;
        }
        Ok(())
    }

    pub(crate) fn accept(
        &mut self,
        receipt: &FrameSubmission,
        updates: &mut Updates,
    ) -> Result<(), ShadowHistoryError> {
        self.check(receipt.graph_id(), updates)?;
        for (map, update) in self.maps.iter_mut().zip(&mut updates.maps) {
            map.accept(receipt, update)?;
        }
        self.previous = Some(updates.projection);
        Ok(())
    }

    pub(crate) fn invalidate(&mut self) -> Result<(), GraphError> {
        for map in &self.maps {
            map.require_idle()?;
        }
        self.previous = None;
        Ok(())
    }

    pub(crate) fn clear(&mut self, runtime: &mut Runtime) -> Result<(), ShadowHistoryError> {
        self.previous = None;
        for map in &mut self.maps {
            map.clear(runtime)?;
        }
        Ok(())
    }
}

impl Pending {
    pub(crate) fn export(self, graph: &mut Graph) -> Result<Updates, GraphError> {
        let [fine, coarse] = self.maps;
        Ok(Updates {
            maps: [fine.export(graph)?, coarse.export(graph)?],
            projection: self.targets.current,
        })
    }
}
