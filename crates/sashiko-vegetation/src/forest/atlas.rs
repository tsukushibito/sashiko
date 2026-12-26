//! Combine directional maps without re-filtering their individual mips.
use super::Canopy;
use sashiko_renderer_pbr::{PipelineResult, core::graph::ImageDesc, pbr::AtlasTile};

/// Build an atlas at registration. All models sharing its material use
/// identical card meshes, regardless of the height or species of the tree.
pub struct Atlas {
    side: usize,
    next: usize,
    maps: [Vec<u8>; 2],
}

impl Atlas {
    /// Limit each map to 3072 square. Use additional atlases for larger sets.
    pub const CAPACITY: usize = 64;

    pub fn new(count: usize) -> PipelineResult<Self> {
        if !(1..=Self::CAPACITY).contains(&count) {
            return Err("forest atlas requires 1..=64 prototypes".into());
        }
        let side = (count - 1).isqrt() + 1;
        Ok(Self {
            side,
            next: 0,
            maps: std::array::from_fn(|_| vec![0; Canopy::map_bytes() * side * side]),
        })
    }

    /// Store a complete prototype and return the tile for [super::Model].
    pub fn push(&mut self, canopy: &Canopy) -> PipelineResult<AtlasTile> {
        if self.next >= self.side * self.side
            || canopy.color.len() != Canopy::map_bytes()
            || canopy.normal_depth.len() != Canopy::map_bytes()
        {
            return Err("forest atlas is full or the canopy is incomplete".into());
        }
        let (x, y) = (self.next % self.side, self.next / self.side);
        let tile = AtlasTile::new(self.side as u8, x as u8, y as u8)?;
        for (target, src) in self
            .maps
            .iter_mut()
            .zip([&canopy.color, &canopy.normal_depth])
        {
            let mut offset = 0;
            for mip in 0..Canopy::MIPS {
                let size = Canopy::SIDE >> mip;
                let row = size * 4;
                let dest = offset * self.side * self.side + (y * size * self.side + x) * row;
                for line in 0..size {
                    let a = offset + line * row;
                    let b = dest + line * row * self.side;
                    target[b..b + row].copy_from_slice(&src[a..a + row]);
                }
                offset += row * size;
            }
        }
        self.next += 1;
        Ok(tile)
    }

    pub fn images(self) -> [(ImageDesc, Vec<u8>); 2] {
        let mut descriptions = Canopy::descriptions().into_iter();
        self.maps.map(|map| {
            let mut desc = descriptions.next().unwrap();
            desc.width *= self.side as u32;
            desc.height *= self.side as u32;
            (desc, map)
        })
    }
}

#[cfg(test)]
#[test]
fn each_tile_preserves_both_filtered_chains_without_touching_its_neighbours() {
    let mut atlas = Atlas::new(3).unwrap();
    let mut tree = Canopy {
        center: super::Vec3::ZERO,
        size: [2., 3.],
        color: vec![0; Canopy::map_bytes()],
        normal_depth: vec![0; Canopy::map_bytes()],
        relief: Default::default(),
    };
    for i in 0..4 {
        tree.color.fill(i + 1);
        tree.normal_depth.fill(i + 5);
        assert_eq!(
            atlas.push(&tree).unwrap(),
            AtlasTile::new(2, i % 2, i / 2).unwrap()
        );
    }
    assert!(atlas.push(&tree).is_err());
    for (index, (desc, map)) in atlas.images().into_iter().enumerate() {
        let mut offset = 0;
        for mip in 0..desc.mip_levels {
            let s = (desc.width >> mip) as usize;
            for y in 0..s {
                for x in [0, s / 2 - 1, s / 2, s - 1] {
                    let tile = (y * 2 / s) * 2 + x * 2 / s;
                    assert_eq!(map[offset + (y * s + x) * 4], (1 + index * 4 + tile) as u8);
                }
            }
            offset += s * s * 4;
        }
        assert_eq!(offset, map.len());
    }
}
