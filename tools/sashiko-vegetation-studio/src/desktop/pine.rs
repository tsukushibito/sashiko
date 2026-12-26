//! Inspection views follow the grown organs, including after a seed change.
use super::{Editor, Result, editor::Orbit, panel};
#[cfg(feature = "capture")]
pub mod photo;
use sashiko::space::OrbitView;
use sashiko_renderer_pbr::view::{CameraView, ViewId};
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
    BarkFace,
    BarkOblique,
    BarkEdge,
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
    pub const PATCH: [Self; 3] = [Self::BarkFace, Self::BarkOblique, Self::BarkEdge];
    pub const NAMES: [&'static str; 10] = [
        "whole",
        "roots",
        "bark",
        "crown",
        "detail",
        "tip",
        "cone",
        "bark-face",
        "bark-oblique",
        "bark-edge",
    ];

    pub fn parse(s: &str) -> Self {
        Self::ALL
            .into_iter()
            .chain(Self::PATCH)
            .zip(Self::NAMES)
            .find(|(_, name)| *name == s)
            .unwrap()
            .0
    }

    pub fn is_bark(self) -> bool {
        self == Self::Bark || Self::PATCH.contains(&self)
    }

    fn target(self, m: &Model) -> (Vec3, f32) {
        let mid = (m.min + m.max) * 0.5;
        let span = m.max - m.min;
        match self {
            Self::Whole => (mid, span.y().max(span.x().max(span.z()) * 0.78) * 1.74),
            Self::Roots => (m.roots, 2.72),
            Self::Bark => (m.bark, 0.98),
            Self::BarkFace | Self::BarkOblique | Self::BarkEdge => (m.bark_patch, 0.31),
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
    pub fn frame(&mut self, frame: Framing, model: &Model) {
        self.framing = frame;
        self.pan = [0., 0.];
        self.zoom = 1.;
        self.meters = 1.;
        self.fixed_patch = Framing::PATCH.contains(&frame);
        self.orient(model);
    }

    pub fn orient(&mut self, model: &Model) {
        let frame = self.framing;
        (self.yaw, self.pitch) = match frame {
            Framing::Whole => (-0.19, 0.035),
            Framing::Roots => (-0.38, 0.32),
            Framing::Bark => (0.22, 0.065),
            Framing::BarkFace | Framing::BarkOblique | Framing::BarkEdge => {
                // Orbit the patch, not the centre of the stem. The day sun
                // remains fixed in world space while the camera moves.
                let angle: f32 = match frame {
                    Framing::BarkFace => 0.,
                    Framing::BarkOblique => 48.,
                    _ => 72.,
                };
                let (s, c) = angle.to_radians().sin_cos();
                let n = (model.bark_patch - model.bark).normalize_or_zero();
                let eye = n * c + model.bark_axis.cross(n) * s;
                (eye.x().atan2(eye.z()), eye.y().clamp(-1., 1.).asin())
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::editor::Lighting;

    #[test]
    fn same_patch_with_a_fixed_day_light_even_on_a_leaning_stem() {
        let mut o = Orbit::default();
        let mut model = Model {
            bark: Vec3::new(0.7, 1.55, -0.2),
            ..Model::default()
        };
        for (frame, degrees) in Framing::PATCH.into_iter().zip([0_f32, 48., 72.]) {
            for angle in [0.17_f32, -0.49] {
                let (s, c) = angle.sin_cos();
                model.bark_axis = Vec3::new(0., c, s);
                let normal = Vec3::new(0., -s, c);
                model.bark_patch = model.bark + normal * 0.29;
                if o.framing != frame {
                    o.frame(frame, &model);
                } else {
                    o.orient(&model);
                }
                assert!(o.fixed_patch);
                assert_eq!(frame.target(&model), (model.bark_patch, 0.31));
                let eye = -o.axes().0;
                assert!(eye.dot(model.bark_axis).abs() < 1e-5);
                assert!((eye.dot(normal) - degrees.to_radians().cos()).abs() < 1e-5);
                assert_eq!(Lighting::Day.direction(&o), [-0.47, 0.83, 0.55]);
            }
        }
        o.frame(Framing::Bark, &model);
        assert!(!o.fixed_patch);
    }
}
