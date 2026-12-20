use crate::Result;
use sashiko::{
    asset::Digest,
    environment::{Weather, water::TerrainWater},
    math::Vec2,
};
use sashiko_world_cook::terrain::{
    BrushPath, TerrainCook, TerrainEffect, TerrainOperation, TerrainStroke,
};
#[path = "ground.rs"]
mod ground;
pub use ground::{Ground, prepare, rebuild};
include!("author.rs");
