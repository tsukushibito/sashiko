//! Mutable authoring page. Only changed blocks get new identities.
use super::layout::*;
use crate::core::graph::GraphError;
use std::sync::atomic::{AtomicU64, Ordering};
/// Positive distances are detailed members, negative distances a merged far card.
/// Members and their surrogate must share the same center and absolute distance.
#[derive(Clone, Copy, Debug)]
pub struct Cluster {
    pub center: [f32; 3],
    pub distance: f32,
}
#[derive(Clone, Copy, Debug)]
pub enum Material {
    Grass,
    Evergreen,
}
#[derive(Clone, Copy, Debug)]
pub struct Plant {
    pub root: [f32; 3],
    pub height: f32,
    pub half_width: f32,
    pub wind: f32,
    pub range: f32,
    pub material: Material,
    pub albedo: [f32; 3],
    pub cluster: Option<Cluster>,
}
impl Plant {
    pub(super) fn pack(self) -> Result<Packed, GraphError> {
        let [x, y, z] = self.root;
        let [r, g, b] = self.albedo;
        let [u, v, w, d] = self.cluster.map_or([0.; 4], |c| {
            let [u, v, w] = c.center;
            [u, v, w, c.distance]
        });
        let a = [
            x,
            y,
            z,
            self.height,
            self.half_width,
            self.wind,
            self.range,
            match self.material {
                Material::Grass => 0.,
                Material::Evergreen => 1.,
            },
            r,
            g,
            b,
            0.,
            u,
            v,
            w,
            d,
        ];
        if a.iter().any(|s| !s.is_finite() || s.abs() > 1e7)
            || self.height <= 0.
            || self.half_width <= 0.
            || self.range <= 0.
            || self.albedo.iter().any(|&c| !(0.0..=1.).contains(&c))
            || (self.cluster.is_some() && d == 0.)
        {
            return Err(GraphError::invalid_input(
                "invalid plant dimensions, cluster or reflectance",
            ));
        }
        Ok(*a
            .map(f32::to_le_bytes)
            .as_flattened()
            .first_chunk()
            .unwrap())
    }
}
/// Authoring side of a page. Invalid edits leave the prior revision intact.
pub struct WorldPage {
    slots: Box<[Packed]>,
    versions: [u64; BLOCKS],
}
impl Default for WorldPage {
    fn default() -> Self {
        Self {
            slots: vec![[0; RECORD]; CAPACITY].into_boxed_slice(),
            versions: [0; BLOCKS],
        }
    }
}
impl WorldPage {
    pub(super) fn slots(&self) -> &[Packed] {
        &self.slots
    }
    pub(super) fn versions(&self) -> &[u64; BLOCKS] {
        &self.versions
    }

    pub fn set(&mut self, index: usize, plant: Option<Plant>) -> Result<(), GraphError> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let slot = self
            .slots
            .get_mut(index)
            .ok_or_else(|| GraphError::invalid_input("world page capacity exceeded"))?;
        let bytes = plant.map_or(Ok([0; RECORD]), Plant::pack)?;
        if *slot != bytes {
            self.versions[index / BLOCK_SIZE] = NEXT
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                .map_err(|_| GraphError::invalid_input("world revision exhausted"))?;
            *slot = bytes;
        }
        Ok(())
    }
}
