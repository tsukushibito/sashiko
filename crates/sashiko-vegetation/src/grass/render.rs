//! Shared screen-space transitions and wind for studio and game clumps.
use super::{Joint, Vec3};
pub mod atlas;
use sashiko_renderer_pbr::{
    model::{LodLayer, LodSelection, ScreenLod},
    pbr::Transform,
    scene::RenderObject,
};

pub fn select<const N: usize>(
    history: &mut [ScreenLod; N],
    distance: f32,
    focal: f32,
    range: impl Fn(usize) -> (f32, f32),
) -> LodSelection {
    let errors = std::array::from_fn(|i| {
        let (end, width) = range(i);
        (1. + (end * focal / distance.max(0.01) - 1.) * 0.5 / width).max(0.)
    });
    LodSelection::select(history, errors, 1., 1., 1.)
}
pub fn bend(root: Vec3, flexibility: f32, wind: [f32; 2], seconds: f32) -> [f32; 2] {
    Joint {
        root,
        flexibility,
        lag: 0.27,
    }
    .slope(wind, seconds)
}
pub fn instance(
    mut obj: RenderObject,
    transform: Transform,
    level: usize,
    layer: Option<LodLayer>,
) -> RenderObject {
    obj.transform = transform;
    obj.casts_shadow = level < 4;
    if let Some(layer) = layer {
        obj.transform = layer.transform(obj.transform);
        obj.casts_shadow &= layer.casts_shadow;
    }
    obj
}
