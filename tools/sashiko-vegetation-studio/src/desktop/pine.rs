//! Inspection views follow the grown organs, including after a seed change.
use super::{Editor, Result, editor::Orbit, panel};
#[cfg(feature = "capture")]
pub mod photo;
use sashiko::space::OrbitView;
use sashiko_renderer::view::{CameraView, ViewId};
use sashiko_vegetation_cook::{Vec3, tree::pine::Model};

// Like the regular specimen, fit the inspection stage inside the studio
// shadow volume. Camera offsets, wind and clipping scale together.
pub const SCALE: f32 = 0.355;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Framing {
    #[default]
    Whole,
    Roots,
    Bark,
    Crown,
    Branch,
    Bud,
    Cone,
}

impl Framing {
    pub const ALL: [Self; 7] = [
        Self::Whole,
        Self::Roots,
        Self::Bark,
        Self::Crown,
        Self::Branch,
        Self::Bud,
        Self::Cone,
    ];
    pub const LABELS: [&'static str; 7] =
        ["全景", "根元", "樹皮", "樹冠", "枝先", "針葉", "松かさ"];
    pub const NAMES: [&'static str; 7] =
        ["whole", "roots", "bark", "crown", "detail", "tip", "cone"];

    pub fn parse(s: &str) -> Self {
        Self::ALL[Self::NAMES.iter().position(|name| *name == s).unwrap()]
    }

    fn target(self, m: &Model) -> (Vec3, f32) {
        let mid = (m.min + m.max) * 0.5;
        let span = m.max - m.min;
        match self {
            Self::Whole => (mid, span.y().max(span.x().max(span.z()) * 0.78) * 1.74),
            Self::Roots => (m.roots, 2.72),
            Self::Bark => (m.bark, 0.98),
            Self::Crown => (
                mid + Vec3::Y * span.y() * 0.20,
                span.x().max(span.z()) * 0.97,
            ),
            Self::Branch => (m.branch, 1.08),
            Self::Bud => (m.bud, 0.30),
            Self::Cone => (m.cone.unwrap_or(m.bud), 0.30),
        }
    }
}

impl Orbit {
    pub fn frame(&mut self, frame: Framing) {
        self.framing = frame;
        self.pan = [0., 0.];
        self.zoom = 1.;
        self.meters = 1.;
        (self.yaw, self.pitch) = match frame {
            Framing::Whole => (-0.19, 0.035),
            Framing::Roots => (-0.38, 0.32),
            Framing::Bark => (0.22, 0.065),
            Framing::Crown => (-0.43, -0.12),
            Framing::Branch => (0.29, 0.23),
            Framing::Bud => (-0.63, 0.12),
            Framing::Cone => (0.14, -0.20),
        };
    }
}

pub fn camera(e: &Editor, m: &Model, extent: [u32; 2], size: [f32; 2]) -> Result<CameraView> {
    let o = &e.orbit;
    let (forward, right, up) = o.axes();
    let (target, base) = o.framing.target(m);
    let margin = if e.meadow.clean { 0. } else { panel::WIDTH };
    let scale = if e.meadow.clean { 1. } else { 1.23 };
    let distance =
        (base * scale * (size[1] / (size[0] - margin).max(1.)).max(1.) / o.zoom).max(0.024);
    let offset = distance * 20f32.to_radians().tan() / size[1];
    let center = target
        + right * (o.pan[0] * base - offset * margin)
        + up * (o.pan[1] * base + (if e.meadow.clean { 0. } else { 77. }) * offset);
    OrbitView {
        eye: (center - forward * distance) * SCALE,
        forward,
    }
    .view(
        ViewId(0),
        extent,
        40.,
        [
            (distance * 0.009).clamp(0.001, 0.1) * SCALE,
            (distance + 55.).max(80.) * SCALE,
        ],
    )
}
