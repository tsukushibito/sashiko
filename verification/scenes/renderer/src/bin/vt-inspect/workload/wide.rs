//! A sparse world. The producer only visits requested tiles, including the
//! pinned root. Integer texel coordinates make borders and retries repeatable.
use super::*;
use sashiko_asset::vt::{PageFormat, PageKey};
use std::io;

// Long wavelengths keep the slope field resolved even on the 32 km mesh.
pub(super) fn ground(x: f32, z: f32) -> f32 {
    32. * (x * 0.002).sin() * (z * 0.001).cos() + 8. * ((x + z) * 0.004).sin()
}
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
            let base = key.xy[axis] * u32::from(l.inner());
            ((base + i as u32)
                .saturating_sub(l.gutter().into())
                .min(width - 1) as f32
                + 0.5)
                * ((1u32 << key.mip) as f32 / 120.)
        };
        // Evaluate the separable trigonometric terms once per row and
        // column. The same global texel (including a gutter) has one color.
        let mut columns = [[0f32; 5]; 256];
        for (i, column) in columns[..edge].iter_mut().enumerate() {
            let x = coord(0, i);
            let h = (x * 0.21).sin() + (x * 0.032).sin();
            let (s, c) = (h * 11.).sin_cos();
            let (a, b) = (x * 3.1).sin_cos();
            *column = [h, s, c, a, b];
        }
        let fade = (1. - key.mip as f32 * 0.125).max(0.);
        for (y, row) in out.chunks_exact_mut(edge * 4).enumerate() {
            let z = coord(1, y);
            let hz = (z * 0.19).sin() + 0.45 * (z * 0.027).cos();
            let (s, c) = (hz * 11.).sin_cos();
            let (a, b) = (z * 1.6).sin_cos();
            for (&[hx, sx, cx, ax, bx], dst) in columns.iter().zip(row.as_chunks_mut::<4>().0) {
                let h = hx + hz;
                let grain = (bx * b - ax * a) * fade;
                let stripe = sx * c + cx * s;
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
    pub(super) fn speed(&self) -> f32 {
        match self.kind.as_str() {
            "walk" => 1.6,
            "dash" => 6.2,
            "drive" => 40.,
            "flight" => 100.,
            _ => 0.,
        }
    }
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
            "drive" | "walk" | "dash" => seconds * self.speed(),
            "flight" => {
                altitude = 20. + (t * std::f32::consts::PI).sin() * 400.;
                dy = -0.84;
                seconds * self.speed()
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
        v.position = [-2., altitude + ground(-2., z), z];
        v.forward = [0.1 * direction, dy, direction];
        v.camera(scene.screen, [0.1, self.span * 1.5])
    }
}

pub(super) fn build(opts: &Args) -> PipelineResult<Workload> {
    let span = opts.km * 1000;
    let l = PageLayout::image_with_side(
        [span * 120; 2],
        PageFormat::Image(ImageBlobFormat::Rgba8Srgb),
        [false; 2],
        opts.page_side,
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
        pieces: ground_mesh(1, span as f32, ground, false)?,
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
