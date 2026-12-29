//! Stable, explicitly packed ABI shared with shaders/view.hlsli and surface.hlsli.
use crate::{WatercolorCamera, WatercolorLight, WatercolorMaterial, WatercolorPointLights};
use sashiko_renderer::{
    camera::{Projection, cross, dot},
    core::graph::{GraphError, RasterConstants},
    instance::Instance,
    view::{Matrix4, multiply},
};

pub const VIEW_BYTES: usize = 256;
pub const LIT_BYTES: usize = VIEW_BYTES + 32 * WatercolorPointLights::CAPACITY;
pub const PAINT_BYTES: u32 = 128;
pub const SHADOW_BYTES: u32 = 64;

fn vec4([x, y, z]: [f32; 3], w: f32) -> [f32; 4] {
    [x, y, z, w]
}

fn normalized(v: [f64; 3]) -> [f64; 3] {
    let len = dot(v, v).sqrt();
    v.map(|x| x / len)
}

struct Shadow {
    rows: [[f32; 4]; 3],
    sun: [f32; 3],
}
fn shadow_view(l: WatercolorLight) -> Result<Shadow, GraphError> {
    let sun = normalized(l.direction.map(f64::from));
    let up = if sun[1].abs() > 0.99 {
        [0., 0., 1.]
    } else {
        [0., 1., 0.]
    };
    let x = normalized(cross(up, sun));
    let y = cross(x, sun); // top-origin
    let axis = |v: [f64; 3], scale: f64, bias: f64| {
        let s = scale / f64::from(l.radius);
        vec4(
            v.map(|a| (a * s) as f32),
            (bias - s * dot(l.center.map(f64::from), v)) as f32,
        )
    };
    let rows = [axis(x, 1., 0.), axis(y, 1., 0.), axis(sun, -0.5, 0.5)];
    if !rows.as_flattened().iter().all(|x| x.is_finite()) {
        return Err(GraphError::invalid_input(
            "watercolor shadow camera out of range",
        ));
    }
    Ok(Shadow {
        rows,
        sun: sun.map(|x| x as f32),
    })
}

pub struct ViewData {
    pub bytes: [u8; VIEW_BYTES],
    pub(crate) shadow: Matrix4,
}

impl ViewData {
    pub fn pack(
        view: &WatercolorCamera,
        [w, h]: [u32; 2],
        shadow_side: u32,
    ) -> Result<Self, GraphError> {
        view.check()?;
        let cam = view.camera;
        let s = view.settings;
        let l = view.light;
        let [near, far] = cam.near_far();
        let (eye, ortho) = if matches!(cam.projection(), Projection::Orthographic) {
            (cam.forward().map(|v| -v as f32), 1.)
        } else {
            (cam.eye(), 0.)
        };
        let Shadow {
            rows: [x, y, z],
            sun,
        } = shadow_view(l)?;
        let [a, b, c, d] = cam.clip_from_world();
        let vectors = [
            a,
            b,
            c,
            d,
            x,
            y,
            z,
            vec4(sun, s.shadows),
            vec4(l.color, s.cangiante),
            vec4(l.shade, s.dilution),
            vec4(s.paper, s.turbulence),
            vec4(eye, s.tremor),
            [near, far, ortho, s.depth_threshold],
            [
                1. / w as f32,
                1. / h as f32,
                s.view as u8 as f32,
                s.paper_scale,
            ],
            [s.bleeding, s.edge_darkening, s.distortion, s.granulation],
            [
                s.roughness,
                1. / w.div_ceil(2) as f32,
                1. / h.div_ceil(2) as f32,
                1. / shadow_side as f32,
            ],
        ];
        let mut bytes = [0u8; VIEW_BYTES];
        for (dst, f) in bytes
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(vectors.as_flattened())
        {
            dst.copy_from_slice(&f.to_le_bytes());
        }
        let shadow = std::array::from_fn(|i| [x[i], y[i], z[i], f32::from(i == 3)]);
        Ok(Self { bytes, shadow })
    }

    pub fn with_points(&self, points: &WatercolorPointLights) -> [u8; LIT_BYTES] {
        let mut bytes = [0u8; LIT_BYTES];
        bytes[..VIEW_BYTES].copy_from_slice(&self.bytes);
        for (dst, value) in bytes[VIEW_BYTES..]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(points.rows.as_flattened())
        {
            dst.copy_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    /// Reflect the view, not the world: retain world-space normals and
    /// light transforms. Both faces are rendered, so the handedness change
    /// requires no winding switch. Widen X/Y slightly for edge samples.
    pub(crate) fn reflected(
        &self,
        camera: &WatercolorCamera,
        plane: &crate::PlanarReflection,
    ) -> Result<[u8; LIT_BYTES], GraphError> {
        let mut bytes = self.with_points(&camera.points);
        let mut columns = camera.camera.clip_from_world();
        let shift = plane.height() * 2.;
        let [_, vertical, _, origin] = &mut columns;
        for (constant, direction) in origin.iter_mut().zip(vertical) {
            *constant += shift * *direction;
            *direction = -*direction;
        }
        for col in &mut columns {
            col[0] *= crate::reflection::CLIP_SCALE;
            col[1] *= crate::reflection::CLIP_SCALE;
        }
        let y = match camera.camera.projection() {
            Projection::Orthographic => camera.camera.forward()[1] as f32,
            _ => shift - camera.camera.eye()[1],
        };
        if !y.is_finite() || !columns.as_flattened().iter().all(|v| v.is_finite()) {
            return Err(GraphError::invalid_input("reflected camera out of range"));
        }
        for (dst, value) in bytes[..64]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(columns.as_flattened())
        {
            *dst = value.to_le_bytes();
        }
        let eye_y = 11 * 16 + 4;
        bytes[eye_y..eye_y + 4].copy_from_slice(&y.to_le_bytes());
        Ok(bytes)
    }

    pub fn shadow<E>(&self, obj: &Instance<E>) -> Result<RasterConstants, GraphError> {
        let m = multiply(self.shadow, obj.transform.columns());
        let mut words = [0; 16];
        for (dst, v) in words.iter_mut().zip(m.as_flattened()) {
            *dst = v.to_bits();
        }
        RasterConstants::new(&words)
    }
}

pub fn paint<E>(obj: &Instance<E>, m: &WatercolorMaterial) -> Result<RasterConstants, GraphError> {
    let [x, y, z] = obj.transform.model_key();
    let normal = |v, control| vec4(obj.transform.transform_normal(v), control).map(f32::to_bits);
    let pigment = std::array::from_fn(|i| m.pigment[i] * obj.tint[i]);
    let rows = [
        x,
        y,
        z,
        normal([1., 0., 0.], m.turbulence),
        normal([0., 1., 0.], m.distortion),
        normal([0., 0., 1.], m.granulation),
        vec4(pigment, m.density).map(f32::to_bits),
        [m.dilution, m.cangiante, m.wetness, m.dilution_area].map(f32::to_bits),
    ];
    RasterConstants::new(rows.as_flattened())
}
