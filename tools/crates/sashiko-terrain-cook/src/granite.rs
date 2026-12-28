//! Offline granite recipes. Split the seed streams so changing one level of
//! geometry never changes the rock's mineral pattern or a neighbour's shape.
use crate::invalid;
use sashiko_math::Vec3;
use sashiko_terrain::{RockLibrary, RockMaterial, RockMesh, RockPrototype};
use std::io;
mod assembly;
mod author;
mod distribution;
pub(crate) use assembly::prepare;
pub use assembly::{RockPin, RockRecipe};
pub(crate) use author::check_pins;
pub use author::{RockEdit, RockGuide, RockReserve};
pub use distribution::{PlacementWork, RockRule};
mod fracture;
mod mineral;
mod shore;
mod support;
pub use fracture::prototype;
pub use mineral::material;
pub use support::RockSupport;
#[cfg(test)]
mod tests;

pub const PROTOTYPES: usize = 12;
/// Rounded stream stones are opt-in pins. Keep the existing cliff and
/// talus indices and avoid loading extra models in landscapes without them.
pub const RIVER_STONES: std::ops::Range<usize> = PROTOTYPES..PROTOTYPES + 4;
pub const PERIOD_M: f32 = 2.56;

pub fn library(seed: u64, weathering: f32) -> io::Result<RockLibrary> {
    let prototypes = (0..PROTOTYPES)
        .map(|i| {
            let age = (weathering + ((i % 4) as f32 - 1.5) * 0.18).clamp(0., 1.);
            prototype(seed, i, age)
        })
        .collect::<io::Result<Vec<_>>>()?;
    let material = material(seed, RockMaterial::GRANITE_EDGE)?;
    Ok(RockLibrary {
        prototypes,
        material: std::sync::Arc::new(material),
    })
}

// Integer lattice noise, including negative coordinates. The index identifies
// a physical feature, independent of traversal order and tessellation.
pub(crate) fn mix_id(mut k: u64) -> u64 {
    k = (k ^ (k >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    k = (k ^ (k >> 27)).wrapping_mul(0x94d049bb133111eb);
    k ^ (k >> 31)
}
fn unit(k: u64) -> f32 {
    (mix_id(k) >> 40) as f32 * (1. / 16777216.)
}
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn smooth(t: f32) -> f32 {
    let u = t.clamp(0., 1.);
    u * u * (3. - 2. * u)
}
fn cell(seed: u64, x: i32, y: i32, z: i32) -> u64 {
    seed ^ (x as u64).wrapping_mul(0x9e3779b185ebca87)
        ^ (y as u64).wrapping_mul(0x632be59bd9b4e019)
        ^ (z as u64).wrapping_mul(0xd6e8feb86659fd93)
}
