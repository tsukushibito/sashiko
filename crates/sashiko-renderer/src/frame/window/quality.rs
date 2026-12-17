//! Reserve the additional readbacks at the same boundary as the window
//! capture slot. Pass handles never escape their own pending submission.
use super::{Frame, ImageDesc, PipelineResult};
use crate::{
    pipeline::PreparedSetup,
    quality::{OcclusionCounts, QualityCapture, TemporalPlanes},
};
use sashiko_renderer_core::{graph::PassHandle, runtime::FrameCompletion};

const COUNT: usize = 13;
const VISIBILITY: &str = "QA camera visibility";
const RESULT: usize = crate::passes::pbr::occlusion::RESULT;
const NAMES: [&str; COUNT] = [
    "QA scene",
    "QA motion",
    "QA ID",
    "QA CSM response",
    "QA history",
    "QA statistics",
    "QA decision",
    "QA previous",
    "QA last statistics",
    "QA CSM 0",
    "QA CSM 1",
    "QA CSM 2",
    "QA CSM 3",
];

fn layout([w, h]: [u32; 2], [ow, oh]: [u32; 2], resolution: u32) -> [ImageDesc; COUNT] {
    let hdr = ImageDesc::rgba16_float(w, h);
    let history = ImageDesc::rgba16_float(ow, oh);
    let stats = ImageDesc::rgba8(ow, oh);
    let depth = ImageDesc::depth32(resolution, resolution);
    [
        hdr,
        hdr,
        ImageDesc::rgba8(w, h),
        hdr,
        history,
        stats,
        history,
        history,
        stats,
        depth,
        depth,
        depth,
        depth,
    ]
}

pub(in crate::frame) fn reserve(
    plan: &mut PreparedSetup<'_>,
    occlusion: bool,
    scene: [u32; 2],
    display: [u32; 2],
    resolution: u32,
) -> PipelineResult<()> {
    let max = std::array::from_fn(|i| scene[i].max(display[i]));
    for (name, image) in NAMES.into_iter().zip(layout(scene, max, resolution)) {
        plan.reserve_readback(name, image)?;
    }
    if occlusion {
        let bytes = (plan.scene_limits().max_draws * RESULT) as u64;
        plan.reserve_readback_bytes(VISIBILITY, bytes.next_multiple_of(512))?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Metadata {
    occlusion: Option<OcclusionCounts>,
    temporal: TemporalPlanes,
    reused: [bool; 4],
    resolution: u32,
}

pub(super) struct Pending {
    visibility: Option<PassHandle>,
    passes: [Option<PassHandle>; COUNT],
    meta: Metadata,
}

impl Pending {
    pub(super) fn record(frame: &mut Frame<'_>) -> PipelineResult<Self> {
        let temporal = frame
            .history
            .as_ref()
            .and_then(|h| h.temporal.as_ref())
            .and_then(|h| h.capture)
            .ok_or("QA needs a reconstructed frame")?;
        let output = frame
            .recording
            .standard_output(frame.camera.id)
            .ok_or("QA needs a standard scene")?;
        let [identity, sun] = output.scene.quality.ok_or("missing QA color attachments")?;
        let [a, b, c, d] = output.scene.shadows.ok_or("missing cascades")?;
        let reused = output.reused_shadows().unwrap_or_default();
        let visibility = output.occlusion_capture;
        let g = frame.graph();
        let resolution = g.image_desc(a)?.width;
        let mut passes = [None; COUNT];
        let images = [
            Some(temporal.scene),
            Some(temporal.motion),
            Some(identity),
            Some(sun),
            Some(temporal.next.color),
            Some(temporal.next.statistics),
            Some(temporal.decision),
            temporal.previous.map(|p| p.color),
            temporal.previous.map(|p| p.statistics),
            Some(a),
            Some(b),
            Some(c),
            Some(d),
        ];
        for ((pass, name), image) in passes.iter_mut().zip(NAMES).zip(images) {
            if let Some(handle) = image {
                *pass = Some(g.readback_image(name, handle)?);
            }
        }
        Ok(Self {
            passes,
            visibility: visibility
                .map(|(buffer, n)| g.readback_buffer(VISIBILITY, buffer, 0, (n * RESULT) as u64))
                .transpose()?,
            meta: Metadata {
                occlusion: None,
                temporal,
                reused,
                resolution,
            },
        })
    }
}

pub(super) struct Buffers {
    data: [Vec<u8>; COUNT],
    used: [usize; COUNT],
    ready: Option<Metadata>,
    resolution: u32,
}
impl Buffers {
    pub(super) fn new(resolution: u32) -> Self {
        Self {
            data: Default::default(),
            used: [0; COUNT],
            ready: None,
            resolution,
        }
    }
    // Use the same scratch for counts and then the scene-plane readback.
    pub(super) fn reserve_visibility(&mut self, draws: usize) -> PipelineResult<()> {
        let bytes = draws.checked_mul(RESULT).ok_or("QA visibility overflow")?;
        let buf = &mut self.data[0];
        if bytes > buf.len() {
            buf.try_reserve_exact(bytes - buf.len())?;
            buf.resize(bytes, 0);
        }
        Ok(())
    }
    pub(super) fn reserve(&mut self, size: [u32; 2]) -> PipelineResult<()> {
        for (i, (buf, d)) in self
            .data
            .iter_mut()
            .zip(layout(size, size, self.resolution))
            .enumerate()
        {
            let bytes = if matches!(i, 0 | 1 | 3 | 4 | 6 | 7) {
                8
            } else {
                4
            };
            let len = (d.width as usize)
                .checked_mul(d.height as usize)
                .and_then(|n| n.checked_mul(bytes))
                .ok_or("QA extent overflow")?;
            if len > buf.len() {
                buf.try_reserve_exact(len - buf.len())?;
                buf.resize(len, 0)
            }
        }
        Ok(())
    }
    pub(super) fn retire(
        &mut self,
        mut pending: Pending,
        result: &mut FrameCompletion,
    ) -> PipelineResult<()> {
        if let Some(pass) = pending.visibility {
            let n = result.readback_len(pass)?;
            let data = self.data[0]
                .get_mut(..n)
                .ok_or("QA visibility exceeds preparation")?;
            result.readback_into(pass, data)?;
            let mut counts = OcclusionCounts::default();
            for record in data.as_chunks::<RESULT>().0 {
                match record[0] {
                    0 => counts.hidden += 1,
                    1 => counts.early += 1,
                    2 => counts.recovered += 1,
                    _ => return Err("unknown camera visibility decision".into()),
                }
            }
            pending.meta.occlusion = Some(counts);
        }
        for ((slot, used), pass) in self.data.iter_mut().zip(&mut self.used).zip(pending.passes) {
            *used = 0;
            if let Some(handle) = pass {
                let n = result.readback_len(handle)?;
                result.readback_into(
                    handle,
                    slot.get_mut(..n).ok_or("QA readback exceeds preparation")?,
                )?;
                *used = n;
            }
        }
        self.ready = Some(pending.meta);
        Ok(())
    }
    pub(super) fn take(&mut self) -> Option<QualityCapture<'_>> {
        let Metadata {
            occlusion,
            temporal: t,
            reused,
            resolution,
        } = self.ready.take()?;
        let bytes = |i: usize| &self.data[i][..self.used[i]];
        Some(QualityCapture {
            occlusion,
            view_projection: t.view.clip_from_world(),
            eye: t.view.eye(),
            pre_exposure: t.view.pre_exposure,
            jitter: t.jitter,
            previous_jitter: t.previous_jitter,
            history_extent: t.history,
            shadow_extent: [resolution; 2],
            reused,
            scene: bytes(0),
            motion: bytes(1),
            identity: bytes(2),
            sun: bytes(3),
            history: bytes(4),
            statistics: bytes(5),
            decision: bytes(6),
            previous: t.previous.map(|_| (bytes(7), bytes(8))),
            shadows: std::array::from_fn(|i| bytes(i + 9)),
        })
    }
}
