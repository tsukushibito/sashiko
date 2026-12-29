//! Reproject a moving river or a changing pond at the same world XZ. Neither a
//! dropped frame nor a second view of the same simulation step advances this
//! view's history. Stable mesh handles imply stable basin numbering.
use super::record::{bindings, buffer, upload};
use super::*;

struct Page {
    source: Option<MeshHandle>,
    len: usize,
    words: Box<[[u8; 4]]>,
}
impl Page {
    fn empty() -> Self {
        Self {
            source: None,
            len: 0,
            words: vec![[0; 4]; STAGE_BYTES as usize / 4].into_boxed_slice(),
        }
    }

    // stages[0..5] are filled at reprojection time. Stages 5 and 6..
    // belong to the same simulation tick even if submission is skipped.
    fn save(&mut self, phase: [f32; 4], levels: &WaterLevels) {
        self.len = levels.len;
        self.words[20..24].copy_from_slice(&phase.map(f32::to_le_bytes));
        for (dst, row) in self.words[24..].iter_mut().zip(&levels.bytes[..self.len]) {
            // Dry basins can carry their last valid height. It cannot
            // supply a previous depth for newly flooded terrain.
            if f32::from_le_bytes(row[12..].try_into().unwrap()) < 0. {
                *dst = (-f32::MAX).to_le_bytes();
            } else {
                dst.copy_from_slice(&row[..4]);
            }
        }
    }
}
pub(crate) struct StageHistory {
    prior: Page,
    pending: Page,
}
impl StageHistory {
    pub(crate) fn new() -> Self {
        Self {
            prior: Page::empty(),
            pending: Page::empty(),
        }
    }
    pub(crate) fn begin(&mut self) {
        self.pending.source = None;
    }
    pub(crate) fn accept(&mut self) {
        std::mem::swap(&mut self.prior, &mut self.pending);
    }

    pub(crate) fn record(
        &mut self,
        g: &mut Graph,
        w: WaterFrame<'_>,
        surface: WaterSurface<'_>,
        previous: Option<ViewInput>,
        depth: ImageHandle,
        velocity: ImageHandle,
    ) -> Result<(), GraphError> {
        let desc = g.image_desc(velocity)?;
        let h = &mut self.prior;
        let reuse = previous.is_some() && h.source == Some(surface.mesh);
        let count = if reuse { h.len } else { 0 };
        let view = previous.map(|v| v.clip_from_world()).unwrap_or_default();
        for (dst, x) in h.words[..16].iter_mut().zip(view.into_iter().flatten()) {
            *dst = x.to_le_bytes();
        }
        h.words[16..20].copy_from_slice(
            &[
                desc.width as f32,
                desc.height as f32,
                count as f32,
                u8::from(reuse) as f32,
            ]
            .map(f32::to_le_bytes),
        );
        let previous = upload(g, STAGES, h.words.as_flattened())?;
        let current = &mut self.pending;
        current.source = Some(surface.mesh);
        current.save(surface.phase, surface.levels);
        let program = &w.programs.velocity;
        let args = bindings([
            buffer(w.params, PARAMS),
            buffer(w.levels, LEVEL_BYTES),
            buffer(previous, STAGE_BYTES),
        ]);
        let draw = RasterDraw {
            vertices: w.mesh.vertices,
            indices: w.mesh.indices,
            first_index: w.mesh.first_index,
            index_count: w.mesh.index_count,
            instance_count: 1,
            secondary_vertices: None,
            bindings: Some(g.raster_bindings(program, &args)?),
            parameters: RasterConstants::default(),
        };
        g.raster(
            MOTION,
            RasterAttachments {
                colors: &[Attachment {
                    view: g.image_view(velocity, 0, 0)?,
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                }],
                depth: Some(Attachment {
                    view: g.image_view(depth, 0, 0)?,
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                }),
                color_resolves: &[],
            },
            |pass| pass.draw(program, [draw]),
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_frame_keeps_the_last_submitted_river_and_all_basin_rows() {
        let mut history = StageHistory::new();
        let mut levels = WaterLevels::default();
        levels
            .update(
                (0..MAX_BASINS).map(|i| [i as f32, i as f32, 1., if i == 1 { -1. } else { 0. }]),
            )
            .unwrap();
        let first = [0., 1., -1., 0.];
        history.begin();
        history.pending.save(first, &levels);
        history.accept();
        levels.update(std::iter::empty()).unwrap();
        history.begin();
        history.pending.save([0., -1., 0., 1.], &levels);
        // The pending frame was never submitted.
        history.begin();
        assert_eq!(history.prior.len, MAX_BASINS);
        let words = &history.prior.words;
        assert_eq!(words[20..24], first.map(f32::to_le_bytes));
        assert_eq!(f32::from_le_bytes(words[24]), 0.);
        assert_eq!(f32::from_le_bytes(words[25]), -f32::MAX);
        assert_eq!(
            f32::from_le_bytes(words[24 + MAX_BASINS - 1]),
            (MAX_BASINS - 1) as f32
        );
        let next = [1., 0., 0., -1.];
        history.pending.save(next, &levels);
        history.accept();
        assert_eq!(history.prior.len, 0);
        assert_eq!(history.prior.words[20..24], next.map(f32::to_le_bytes));
    }
}
