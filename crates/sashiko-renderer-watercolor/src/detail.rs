use crate::frame::ViewData;
use sashiko_renderer::{
    core::{
        graph::{GraphError, RasterConstants, RasterDraw},
        program::ManagedRasterProgram,
    },
    geometry::Bounds,
};
use std::{cell::Cell, rc::Rc};

/// World-space half-width, filter radius and inner transition width.
/// Update the shared snapshot before recording each view.
#[derive(Clone, Copy, Debug)]
pub struct NearShadow {
    pub center: [f32; 3],
    pub radius: f32,
    pub blur: f32,
    pub transition: f32,
}
pub(crate) struct Detail {
    pub inspection: bool,
    pub config: Rc<Cell<NearShadow>>,
    pub program: ManagedRasterProgram,
    pub draws: Vec<RasterDraw>,
}
#[derive(Clone, Copy)]
pub(crate) struct Crop(pub [f32; 5]);
impl NearShadow {
    pub(crate) fn crop(self, view: &ViewData, far: f32, side: u32) -> Result<Crop, GraphError> {
        let zoom = far / self.radius;
        let scale = side as f32 * 0.5;
        let offset = |i: usize| {
            let q = view.shadow[3][i]
                + (0..3)
                    .map(|j| view.shadow[j][i] * self.center[j])
                    .sum::<f32>();
            -(q * zoom * scale).round() / scale
        };
        let crop = Crop([
            zoom,
            offset(0),
            offset(1),
            self.blur * scale / far,
            self.transition / self.radius,
        ]);
        if !crop.0.iter().all(|x| x.is_finite())
            || zoom <= 1.
            || self.blur <= 0.
            || self.transition <= 0.
            || self.transition > self.radius
        {
            return Err(GraphError::invalid_input("invalid near shadow extent"));
        }
        Ok(crop)
    }
}
impl Crop {
    pub fn parameters(self, constants: RasterConstants) -> Result<RasterConstants, GraphError> {
        let mut words = [0; 32];
        let n = constants.words().len();
        words[..n].copy_from_slice(constants.words());
        words[1..6].copy_from_slice(&self.0.map(f32::to_bits));
        RasterConstants::new(&words[..n])
    }
    pub fn intersects(self, data: &ViewData, b: Bounds) -> bool {
        let [zoom, x, y, ..] = self.0;
        let lo = b.min();
        let hi = b.max();
        [x, y].into_iter().enumerate().all(|(i, offset)| {
            let mut min = data.shadow[3][i];
            let mut max = min;
            for j in 0..3 {
                let a = data.shadow[j][i] * lo[j];
                let b = data.shadow[j][i] * hi[j];
                min += a.min(b);
                max += a.max(b);
            }
            max * zoom + offset >= -1.0001 && min * zoom + offset <= 1.0001
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn light_space_grid_is_fixed_between_texels() {
        let view = ViewData {
            bytes: [0; 256],
            shadow: sashiko_renderer::view::IDENTITY,
        };
        let mut c = NearShadow {
            center: [0.; 3],
            radius: 1.,
            blur: 0.04,
            transition: 0.2,
        };
        let a = c.crop(&view, 2., 128).unwrap();
        c.center[0] = 0.002;
        assert_eq!(a.0, c.crop(&view, 2., 128).unwrap().0);
        assert!(a.intersects(&view, Bounds::new([-1.; 3], [0.; 3]).unwrap()));
        assert!(!a.intersects(&view, Bounds::new([1.; 3], [2.; 3]).unwrap()));
        c.center[0] = 0.01;
        assert_eq!(c.crop(&view, 2., 128).unwrap().0[1], -1. / 64.);
        c.radius = 0.;
        assert!(c.crop(&view, 2., 128).is_err());
    }
}
