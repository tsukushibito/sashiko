//! Virtual surface pages contain material influence, independent of the
//! detail textures or the runtime page producer used by a particular game.
use super::*;
use crate::vt::PageLayout;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SurfacePaging {
    pub side: u16,
    pub gutter: u8,
}
impl SurfacePaging {
    pub fn layout(self, grid: &Grid) -> io::Result<PageLayout> {
        PageLayout::new(grid.dimensions.map(u32::from), self.side, self.gutter, 2)
    }
}
