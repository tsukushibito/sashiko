//! A sparse world. The producer only visits requested tiles, including the
//! pinned root. Integer texel coordinates make borders and retries repeatable.
use super::*;
use sashiko_asset::vt::{PageFormat, PageKey};
use std::io;

struct Field(PageLayout);
impl PageProducer for Field {
    fn layout(&self) -> PageLayout {
        self.0
    }
    fn produce(&self, key: PageKey, out: &mut [u8]) -> io::Result<()> {
        let l = self.0;
        l.index(key)?;
        if out.len() != l.bytes() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let width = (l.pixels()[0] >> key.mip).max(1);
        let edge = usize::from(l.side());
        let coord = |axis: usize, i: usize| {
            let base = key.xy[axis] as u32 * u32::from(l.inner());
            ((base + i as u32)
                .saturating_sub(l.gutter().into())
                .min(width - 1) as f32
                + 0.5)
                * ((1u32 << key.mip) as f32 / 120.)
        };
        // Two frequencies of stripes and contour lines expose seams and UV drift.
        for (y, row) in out.chunks_exact_mut(edge * 4).enumerate() {
            let z = coord(1, y);
            let a = (z * 0.19).sin();
            let b = 0.45 * (z * 0.027).cos();
            for (x, dst) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let x = coord(0, x);
                let h = (x * 0.21).sin() + a + b + (x * 0.032).sin();
                let grain = (x * 3.1 + z * 1.6).cos() * (1. - key.mip as f32 * 0.125).max(0.);
                let stripe = (h * 11.).sin();
                *dst = [
                    (103. + 21. * h + 21. * grain) as u8,
                    (122. + 25. * stripe + 14. * grain) as u8,
                    (85. + 20. * h) as u8,
                    255,
                ];
            }
        }
        Ok(())
    }
}
pub(super) struct Route {
    span: f32,
    kind: String,
}
impl Route {
    pub(super) fn camera(
        &self,
        scene: &Workload,
        frame: usize,
        frames: usize,
    ) -> PipelineResult<CameraView> {
        let mut v = scene.view;
        let seconds = frame as f32 / 60.;
        let t = frame as f32 / frames as f32;
        let mut dy = -0.38;
        let mut altitude = 5.;
        let mut direction = 1.;
        let z = match self.kind.as_str() {
            "drive" => seconds * 40.,
            "dash" => seconds * 6.2,
            "flight" => {
                altitude = 20. + (t * std::f32::consts::PI).sin() * 400.;
                dy = -0.84;
                seconds * 100.
            }
            "jump" => {
                if t < 0.5 {
                    -self.span * 0.44
                } else {
                    self.span * 0.44
                }
            }
            _ => {
                if t >= 0.5 {
                    direction = -1.;
                }
                -32. * (1. - (4. * t).min(1.))
            }
        };
        let z = if z.abs() > self.span * 0.48 {
            (z + self.span * 0.48).rem_euclid(self.span * 0.96) - self.span * 0.48
        } else {
            z
        };
        v.position = [-2., altitude + height(-2., z), z];
        v.forward = [0.1 * direction, dy, direction];
        v.camera(scene.screen, [0.1, self.span * 1.5])
    }
}

pub(super) fn build(opts: &Args) -> PipelineResult<Workload> {
    let span = opts.km * 1024;
    let l = PageLayout::image(
        [span * 120; 2],
        PageFormat::Image(ImageBlobFormat::Rgba8Srgb),
        [false; 2],
    )?;
    let bytes = opts.texture_budget()?;
    let slots = (1..=(bytes / l.bytes() as u64).min(u16::MAX as u64) as u16)
        .rev()
        .find(|&n| AtlasLayout::new(l, n).is_ok_and(|a| a.bytes() as u64 <= bytes))
        .ok_or("budget cannot fit VT")?;
    let asset = Asset {
        pack: Arc::new(Field(l)),
        digest: Digest::of(include_bytes!("wide.rs")),
        slots,
        flags: None,
        ordinary: None,
        first: 0,
    };
    Ok(Workload {
        route: Some(Route {
            span: span as f32,
            kind: opts.route.clone(),
        }),
        screen: opts.screen,
        pieces: ground_mesh(false, span as f32)?,
        placements: 1,
        assets: vec![asset],
        view: PerspectiveView {
            position: [0.; 3],
            forward: [0., 0., 1.],
            up: [0., 1., 0.],
            vertical_fov_degrees: 56.,
            mirror_x: false,
        },
        sun: Sun::from_rgb_lux([0.48, 0.89, -0.25], [4.5, 4.35, 4.1])?,
        travel: 0.,
    })
}
