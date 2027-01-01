//! Structural envelopes for authored crossings and settlements. Shaping
//! the exposed faces does not move the walking surface or open a rain seam.
use super::*;
use sashiko_math::Vec3;

/// The finish determines both the profile and the grain of a member.
/// Shaped timber names a zero-based profile in the project's timber kit.
/// Its nominal solid remains the proxy for contact and indirect lighting.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockFinish {
    #[default]
    Plain,
    Timber,
    Masonry,
    /// Split with the grain along local Z. The upper face is walked on.
    SplitPlank(u8),
    /// A short floorboard laid across the deck, grain along local Z.
    CrossPlank(u8),
    /// A longitudinal beam or handrail along local X.
    Log(u8),
    /// Unequal limbs cradle a rail along local X.
    ForkedPost(u8),
    /// Individual rubble with a broken arris and a broad bearing face.
    Fieldstone,
}

impl BlockFinish {
    /// Rail centre above the end of the tenon, relative to the nominal height.
    pub const FORK_SEAT: f32 = 0.71;
    /// Diameter of the seated rail relative to the nominal trunk width.
    pub const RAIL_RATIO: f32 = 0.50;

    pub fn timber_profile(self) -> Option<u8> {
        match self {
            Self::SplitPlank(id) | Self::CrossPlank(id) | Self::Log(id) | Self::ForkedPost(id) => {
                Some(id)
            }
            _ => None,
        }
    }

    fn plain(&self) -> bool {
        *self == Self::Plain
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainBlock {
    /// Centre of the lower face in world metres. A deck can span a cut.
    pub base: [f32; 3],
    /// Full lower width, height, and lower depth in local metres.
    pub size: [f32; 3],
    /// Width and depth of the upper face in local metres.
    pub top: [f32; 2],
    /// Radians from +X towards +Z.
    pub yaw: f32,
    /// Dry diffuse tint in sRGB.
    pub tint: [u8; 3],
    /// Wood grain follows the longest axis of each face.
    #[serde(default, skip_serializing_if = "BlockFinish::plain")]
    pub finish: BlockFinish,
}

impl TerrainBlock {
    pub const LIMIT: usize = 512;
    /// Counterclockwise, seen from outside. Split along the 0-2 diagonal.
    pub const FACES: [[usize; 4]; 6] = [
        [0, 1, 2, 3],
        [4, 7, 6, 5],
        [0, 4, 5, 1],
        [1, 5, 6, 2],
        [2, 6, 7, 3],
        [3, 7, 4, 0],
    ];

    pub fn corners(&self) -> [Vec3; 8] {
        let [w, h, d] = self.size;
        let (s, c) = self.yaw.sin_cos();
        std::array::from_fn(|i| {
            let [width, depth] = if i < 4 { [w, d] } else { self.top };
            let x = width * if matches!(i % 4, 0 | 3) { -0.5 } else { 0.5 };
            let z = depth * if i % 4 < 2 { -0.5 } else { 0.5 };
            Vec3::from(self.base)
                + Vec3::new(c * x - s * z, if i < 4 { 0. } else { h }, s * x + c * z)
        })
    }

    pub(super) fn valid(&self, grid: TerrainGrid) -> bool {
        (-50_000.0..=50_000.).contains(&self.base[1])
            && self.yaw.is_finite()
            && self.size.iter().all(|s| (0.02..=64.).contains(s))
            && (0.02..=self.size[0]).contains(&self.top[0])
            && (0.02..=self.size[2]).contains(&self.top[1])
            && self.valid_profile()
            && self.corners().iter().all(|p| grid.contains([p.x(), p.z()]))
    }

    fn valid_profile(&self) -> bool {
        let [x, y, z] = self.size;
        if self.finish.timber_profile().is_some() && self.top != [x, z] {
            return false;
        }
        match self.finish {
            BlockFinish::SplitPlank(_) | BlockFinish::CrossPlank(_) => z >= x && x >= y,
            BlockFinish::Log(_) => x >= y.max(z),
            BlockFinish::ForkedPost(_) => y >= 2. * x.max(z) && x.min(z) >= 0.5 * x.max(z),
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roof() -> TerrainBlock {
        TerrainBlock {
            base: [14., 3., 15.],
            size: [9., 3., 7.],
            top: [5., 0.1],
            yaw: -0.45,
            tint: [68, 73, 82],
            finish: BlockFinish::Plain,
        }
    }
    #[test]
    fn profiles_reject_tapered_treads_and_horizontal_forks() {
        use BlockFinish::*;
        let mut member = TerrainBlock {
            finish: CrossPlank(0),
            size: [0.31, 0.106, 3.6],
            ..roof()
        };
        assert!(!member.valid_profile());
        member.top = [0.31, 3.6];
        assert!(member.valid_profile());
        member.finish = SplitPlank(1);
        assert!(member.valid_profile());
        let mut post = TerrainBlock {
            finish: ForkedPost(2),
            ..member
        };
        assert!(!post.valid_profile());
        post.size = [0.16, 1.03, 0.16];
        post.top = [0.16; 2];
        assert!(post.valid_profile());
        post.top[1] = 0.14;
        assert!(!post.valid_profile());
    }
    #[test]
    fn tapered_faces_are_planar_and_outward() {
        let block = roof();
        let corners = block.corners();
        let middle = Vec3::from(block.base) + Vec3::Y * 1.5;
        for face in TerrainBlock::FACES {
            let [a, b, c, d] = face.map(|i| corners[i]);
            let n = (b - a).cross(c - a).normalize_or_zero();
            assert!((a - middle).dot(n) > 0.);
            assert!((d - a).dot(n).abs() < 1e-4);
            assert!((c - a).cross(d - a).dot(n) > 0.);
        }
    }
    #[test]
    fn detail_reach_is_finite_ordered_bounded_and_inside_the_terrain() {
        let grid = TerrainGrid::try_from(crate::GridSpec {
            origin: [0; 2],
            spacing_mm: 1000,
            tile_cells: 32,
            tiles: [4; 2],
        })
        .unwrap();
        let valid = |min, max| {
            TerrainLayout {
                stream: Some(crate::StreamReach { min, max, seed: 13 }),
                ..Default::default()
            }
            .validate(grid)
            .is_ok()
        };
        assert!(valid([3., 4.], [99., 100.]));
        assert!(!valid([-1., 4.], [9., 12.]));
        assert!(!valid([3., 4.], [99.1, 100.]));
        assert!(!valid([3., 4.], [3., 21.]));
        assert!(!valid([3., 4.], [8., 2.]));
        assert!(!valid([3., 4.], [8., f32::NAN]));
    }
    #[test]
    fn layout_rejects_missing_or_out_of_bounds_faces() {
        let grid = TerrainGrid::try_from(crate::GridSpec {
            origin: [0; 2],
            spacing_mm: 1000,
            tile_cells: 32,
            tiles: [1; 2],
        })
        .unwrap();
        let mut layout = TerrainLayout {
            blocks: vec![roof()],
            ..Default::default()
        };
        assert!(layout.validate(grid).is_ok());
        layout.blocks[0].top[1] = 0.;
        assert!(layout.validate(grid).is_err());
        layout.blocks[0] = TerrainBlock {
            base: [1., 0., 1.],
            ..roof()
        };
        assert!(layout.validate(grid).is_err());
        layout.blocks = vec![roof(); TerrainBlock::LIMIT + 1];
        assert!(layout.validate(grid).is_err());
    }
}
