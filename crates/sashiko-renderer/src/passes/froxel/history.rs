//! Per-view state. A recorded frame has no effect on the read slot until
//! the renderer receives the matching submission receipt.
use super::*;
use crate::{PipelineResult, pbr::ViewInput};
use sashiko_renderer_core::{
    graph::{GraphCapacityKind, ImportImage},
    runtime::{FrameSubmission, Runtime},
};

type Slot = [Option<ImportImage>; 3];

/// Sky constants are shared with the analytic atmosphere. All remaining
/// row packing belongs to this module and mirrors FroxelView in HLSL.
pub(crate) struct FogView {
    pub inverse_clip: [[f32; 4]; 4],
    pub sky: [[f32; 4]; 33],
    pub atlas: Option<ImageHandle>,
    pub previous: Option<ViewInput>,
    pub exposure: f32,
    pub has_lights: bool,
    pub temporal_aa: bool,
    pub snapshot: bool,
}

pub(crate) struct History {
    fields: [Slot; 2],
    grid: Grid,
    quality: FroxelQuality,
    last: usize,
    direction: [f32; 3],
    candidate: [f32; 3],
    pending: Option<[ImageHandle; 3]>,
    volumes: [[u8; 64]; MAX_FOG_VOLUMES],
    count: usize,
    capacity: usize,
}

impl History {
    pub(crate) fn prepared(
        programs: &FroxelPrograms,
        display: [u32; 2],
    ) -> Result<Box<Self>, GraphError> {
        let quality = programs.settings.quality;
        Ok(Box::new(Self {
            fields: Default::default(),
            grid: Grid::new(quality, display)?,
            quality,
            last: 0,
            pending: None,
            direction: [0.; 3],
            candidate: [0.; 3],
            volumes: [[0; 64]; MAX_FOG_VOLUMES],
            count: 0,
            capacity: programs.settings.volume_capacity,
        }))
    }

    pub(crate) fn resize(&mut self, display: [u32; 2]) -> Result<(), GraphError> {
        self.grid = Grid::new(self.quality, display)?;
        Ok(())
    }

    pub(crate) fn begin(&mut self) {
        self.pending = None;
        self.count = 0;
    }

    pub(crate) fn set_volumes(&mut self, volumes: &[FogVolume]) -> Result<(), GraphError> {
        if volumes.len() > self.capacity {
            return Err(GraphError::capacity_error(
                GraphCapacityKind::InputRecords(VOLUMES),
                self.capacity,
                Some(volumes.len()),
            ));
        }
        for (dst, volume) in self.volumes.iter_mut().zip(volumes) {
            let bytes = volume.rows.map(|r| r.map(f32::to_le_bytes));
            dst.copy_from_slice(bytes.as_flattened().as_flattened());
        }
        self.count = volumes.len();
        Ok(())
    }

    pub(crate) fn accept(
        &mut self,
        receipt: &FrameSubmission,
        advance: bool,
    ) -> PipelineResult<()> {
        if let Some([a, b, c]) = self.pending.take() {
            let slot = [
                receipt.export_image(a)?,
                receipt.export_image(b)?,
                receipt.export_image(c)?,
            ];
            let write = 1 - self.last;
            self.fields[write] = slot.map(Some);
            // A linear film measurement may borrow the inactive slot. Its
            // unjittered image must not replace the displayed history.
            if advance {
                self.direction = self.candidate;
                self.last = write;
            }
        }
        Ok(())
    }

    pub(crate) fn close(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        for image in self.fields.iter_mut().flatten() {
            if let Some(field) = image {
                rt.delete(field.key())?;
                *image = None;
            }
        }
        self.begin();
        Ok(())
    }

    pub(crate) fn start<'a>(
        &mut self,
        g: &mut Graph,
        programs: &'a FroxelPrograms,
        view: FogView,
    ) -> Result<FogFrame<'a>, GraphError> {
        let s = programs.settings;
        let grid = self.grid;
        let [w, h] = grid.size;
        let mut rows = [[0.; 4]; PARAM_ROWS];
        rows[..4].copy_from_slice(&view.inverse_clip);
        rows[8..16].copy_from_slice(&view.sky[..8]);
        rows[20..].copy_from_slice(&view.sky[8..]);
        let reuse = s.history && !view.snapshot;
        let mut previous = None;
        if reuse && let Some(last) = view.previous {
            let ratio = view.exposure / last.pre_exposure;
            if (0.0625..=16.).contains(&ratio)
                && let Some(slot) = import(g, &self.fields[self.last])?
            {
                rows[4..8].copy_from_slice(&last.clip_from_world());
                rows[9][0] = ratio;
                previous = Some(slot);
            }
        }
        self.candidate.copy_from_slice(&rows[11][..3]);
        let difference: f32 = self
            .direction
            .into_iter()
            .zip(self.candidate)
            .map(|(x, y)| (x - y) * (x - y))
            .sum();
        // A rapidly moving sun must not leave streaks in world-space shadows.
        rows[19] = [
            f32::from(view.has_lights),
            f32::from(view.temporal_aa),
            (1. - difference * 10000.).max(0.),
            0.,
        ];
        rows[16] = [w as f32, h as f32, grid.layers as f32, s.distance];
        rows[17] = [
            s.anisotropy,
            self.count as f32,
            s.page_budget as f32,
            f32::from(reuse),
        ];
        rows[18][..3].copy_from_slice(&s.ambient);
        rows[18][3] = view.exposure;
        let bytes = rows.map(|r| r.map(f32::to_le_bytes));
        let params = record::upload(g, PARAMETERS, bytes.as_flattened().as_flattened())?;
        let volumes = record::upload(g, VOLUMES, self.volumes.as_flattened())?;
        let desc = grid.fields();
        let fields = match import(g, &self.fields[1 - self.last])? {
            Some(handles) => handles,
            None => [
                g.image(FIELDS[0], desc[0])?,
                g.image(FIELDS[1], desc[1])?,
                g.image(FIELDS[2], desc[2])?,
            ],
        };
        if s.history {
            for field in fields {
                g.export_image(field)?;
            }
            self.pending = Some(fields);
        }
        Ok(FogFrame {
            atlas: view.atlas,
            programs,
            params,
            volumes,
            fields,
            previous,
            depth: g.image(DEPTH, ImageDesc::rgba16_float(w, h))?,
            integrated: g.image(INTEGRATE, desc[0])?,
        })
    }
}

fn import(g: &mut Graph, slot: &Slot) -> Result<Option<[ImageHandle; 3]>, GraphError> {
    match slot {
        [Some(a), Some(b), Some(c)] => Ok(Some([
            g.import_image(FIELDS[0], a)?,
            g.import_image(FIELDS[1], b)?,
            g.import_image(FIELDS[2], c)?,
        ])),
        [None, None, None] => Ok(None),
        _ => Err(GraphError::invalid_input("partially retired fog history")),
    }
}
