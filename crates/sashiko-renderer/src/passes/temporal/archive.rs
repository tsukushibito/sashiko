//! A sparse, older color frame for recovering recently occluded static detail.
//! Camera matrices refer to fixed output centres, independently of raster size.
use super::{Graph, GraphError, ImageHandle, ViewInput, history::inverse};
use sashiko_renderer_core::graph::ImportImage;

/// An optional older observation for the high-quality reconstruction mode.
/// The per-view renderer supplies this automatically. Hosts using the bare
/// resolve can choose their own retention interval.
#[derive(Clone, Copy, Debug)]
pub struct TemporalArchive {
    pub(super) color: ImageHandle,
    pub(super) exposure: f32,
    pub(super) transforms: [[f32; 4]; 8],
}

impl TemporalArchive {
    /// Use unjittered perspective views. The color must be the resolved
    /// RGBA16F image for `archived`. Exposure is the ratio of current to
    /// archived pre-exposure. Never bridge a camera cut.
    pub fn new(
        color: ImageHandle,
        current: ViewInput,
        previous: ViewInput,
        archived: ViewInput,
        exposure: f32,
    ) -> Result<Self, GraphError> {
        if !(0.0625..=16.).contains(&exposure) {
            return Err(GraphError::invalid_input(
                "invalid temporal archive exposure",
            ));
        }
        Self::from_views(
            color,
            current.unit_clip_depth()?,
            previous.unit_clip_depth()?,
            archived.unit_clip_depth()?,
            exposure,
        )
    }

    fn from_views(
        color: ImageHandle,
        current: ViewInput,
        previous: ViewInput,
        archived: ViewInput,
        exposure: f32,
    ) -> Result<Self, GraphError> {
        let inv = inverse(current.clip_from_world())?;
        if inv[2][3] == 0. {
            return Err(GraphError::invalid_input("archive needs perspective depth"));
        }
        // Solve inverse(clip) * (ndc.x, ndc.y, device_z, 1) for a known
        // reciprocal view depth. This avoids reversing a nonlinear depth
        // buffer in the shader and also works for off-axis projections.
        let eye = inv[2].map(|v| f64::from(v) / f64::from(inv[2][3]));
        let ray = |c: usize| {
            std::array::from_fn::<_, 4, _>(|k| f64::from(inv[c][k]) - eye[k] * f64::from(inv[c][3]))
        };
        let columns = [ray(0), ray(1), ray(3), eye];
        let mut transforms = [[0.; 4]; 8];
        for (i, view) in [previous, archived].into_iter().enumerate() {
            let old = view.clip_from_world();
            for (j, column) in columns.iter().enumerate() {
                transforms[4 * i + j] = std::array::from_fn(|k| {
                    (0..4)
                        .map(|m| f64::from(old[m][k]) * column[m])
                        .sum::<f64>() as f32
                });
            }
        }
        if !transforms.as_flattened().iter().all(|v| v.is_finite()) {
            return Err(GraphError::invalid_input(
                "invalid temporal archive transform",
            ));
        }
        Ok(Self {
            color,
            exposure,
            transforms,
        })
    }
}

pub(super) const NAME: &str = "retained temporal frame";

/// Rotate the previous color into the archive on submission. Its old
/// allocation becomes the next spare, with no copies and no extra pass.
#[derive(Default)]
pub(super) struct Retained {
    pub image: Option<ImportImage>,
    saved: Option<ViewInput>,
    last: Option<ViewInput>,
    pub current: Option<ViewInput>,
    continuous: bool,
}

impl Retained {
    pub fn cut(&mut self) {
        self.saved = None;
        self.last = None;
        self.current = None;
    }

    pub fn record(
        &mut self,
        g: &mut Graph,
        continuous: bool,
    ) -> Result<Option<TemporalArchive>, GraphError> {
        self.continuous = continuous;
        if continuous
            && let (Some(color), Some(now), Some(prev), Some(old)) =
                (&self.image, self.current, self.last, self.saved)
        {
            let ratio = now.pre_exposure / old.pre_exposure;
            if (0.0625..=16.).contains(&ratio) {
                return TemporalArchive::from_views(
                    g.import_image(NAME, color)?,
                    now,
                    prev,
                    old,
                    ratio,
                )
                .map(Some);
            }
        }
        Ok(None)
    }

    pub fn accept(&mut self, previous: &mut Option<ImportImage>, index: u64) {
        if !self.continuous {
            self.saved = None;
        } else if self.saved.is_none() || index.is_multiple_of(7) {
            // Seven is coprime with every projection cycle.
            std::mem::swap(previous, &mut self.image);
            self.saved = self.last;
        }
        self.last = self.current.take();
    }
}
