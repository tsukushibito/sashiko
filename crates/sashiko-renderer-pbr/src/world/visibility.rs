//! Shared projection and the optional current-frame depth pyramid.
use super::{WorldPrograms, WorldView, layout::*};
use crate::{
    core::graph::*,
    pbr::{Sun, ViewInput},
};
pub(crate) fn levels([w, h]: [u32; 2]) -> [ImageDesc; 2] {
    [4, 16].map(|s| ImageDesc::rgba16_float(w.div_ceil(s), h.div_ceil(s)))
}

fn image(binding: u32, view: ImageView) -> Binding {
    Binding {
        group: 0,
        binding,
        resource: BindingResource::ImageView(view),
    }
}

pub(super) fn parameters(
    camera: ViewInput,
    sun: Sun,
    extent: [u32; 2],
    options: WorldView,
    reset: u16,
) -> Camera {
    let mut params = Camera::default();
    let m = camera.clip_from_world();
    params[..4].copy_from_slice(&m);
    params[4][..3].copy_from_slice(&camera.eye());
    let focal =
        (m[0][1] * m[0][1] + m[1][1] * m[1][1] + m[2][1] * m[2][1]).sqrt() * extent[1] as f32 * 0.5;
    params[5] = [
        extent[0] as f32,
        extent[1] as f32,
        focal,
        options.detail_pixels,
    ];
    let scale =
        camera.pre_exposure * (0.18 + 0.42 * sun.direction()[1].max(0.)) / std::f32::consts::PI;
    params[6][..3].copy_from_slice(&sun.rgb_lux().map(|x| (x * scale).min(65504.)));
    params[7] = [options.density, f32::from(reset), 0., 0.];
    params[8..8 + WIND_ROWS].copy_from_slice(&options.wind.uniforms());
    params
}
#[derive(Clone, Copy)]
pub(super) struct Gpu {
    pub(super) history: BufferHandle,
    pub(super) occlusion: bool,
}

impl Gpu {
    pub(super) fn classify(
        self,
        g: &mut Graph,
        p: &WorldPrograms,
        bindings: [Binding; 3],
        list: BufferHandle,
        depth: ImageHandle,
    ) -> Result<(), GraphError> {
        let history = buffer(3, self.history, HISTORY);
        g.dispatch(PASS, &p.reset, &[buffer(0, list, LIST)])?;
        if self.occlusion {
            let desc = g.image_desc(depth)?;
            let extent = [desc.width, desc.height];
            let mut src = depth;
            for (desc, k) in levels(extent).into_iter().zip([&p.z, &p.reduce]) {
                let out = g.image(PASS, desc)?;
                g.dispatch(
                    PASS,
                    k,
                    &[
                        image(0, g.image_view(src, 0, 0)?),
                        Binding {
                            group: 1,
                            ..image(0, g.image_view(out, 0, 0)?)
                        },
                    ],
                )?;
                src = out;
            }
            g.dispatch(
                PASS,
                &p.occlude,
                &[
                    bindings[0],
                    bindings[1],
                    bindings[2],
                    history,
                    image(4, g.image_view(src, 0, 0)?),
                ],
            )?;
        } else {
            g.dispatch(
                PASS,
                &p.cull,
                &[bindings[0], bindings[1], bindings[2], history],
            )?;
        }
        g.export_buffer(self.history)?;
        Ok(())
    }
}
