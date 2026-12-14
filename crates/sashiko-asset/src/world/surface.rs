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
        PageLayout::new(grid.dimensions, self.side, self.gutter, 2)
    }
}

#[cfg(feature = "world-cook")]
impl BiomeMap {
    pub(super) fn cook_surface(&self, folder: &Path) -> io::Result<Option<Digest>> {
        let Some(config) = self.profile.paging else {
            return Ok(None);
        };
        let layout = config.layout(self.grid())?;
        let source = SurfaceSource { map: self, layout };
        PageArchive::cook(&folder.join("surface"), &source).map(Some)
    }
}

#[cfg(feature = "world-cook")]
struct SurfaceSource<'a> {
    map: &'a BiomeMap,
    layout: PageLayout,
}

#[cfg(feature = "world-cook")]
impl PageProducer for SurfaceSource<'_> {
    fn layout(&self) -> PageLayout {
        self.layout
    }
    fn produce(&self, page: crate::vt::PageKey, out: &mut [u8]) -> io::Result<()> {
        let grid = self.map.grid();
        let count = self.map.materials().len();
        let width = f32::from(grid.region_m);
        let origin = grid.origin.map(|v| v as f32);
        let upper =
            std::array::from_fn::<_, 2, _>(|i| origin[i] + width * f32::from(grid.dimensions[i]));
        let footprint = width * (1u32 << page.mip) as f32
            / f32::from(self.layout.side() - 2 * u16::from(self.layout.gutter()));
        let taps = (footprint / f32::from(grid.step_m)).ceil().clamp(1., 4.) as usize;
        self.layout.compose(page, out, |xy, target| {
            let mut weights = [0.; MAX_MATERIALS];
            let axis = |i: usize, t: usize| {
                let offset = ((t as f32 + 0.5) / taps as f32 - 0.5) * footprint;
                (origin[i] + xy[i] * width + offset).clamp(origin[i], upper[i])
            };
            for v in 0..taps {
                for u in 0..taps {
                    let sample = self.map.sample([axis(0, u), axis(1, v)]).unwrap();
                    for (j, w) in weights[..count].iter_mut().enumerate() {
                        *w += sample.material(j).unwrap();
                    }
                }
            }
            biome::quantize(&weights, target);
        })
    }
}
