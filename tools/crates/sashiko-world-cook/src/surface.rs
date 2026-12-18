//! Encode virtual material influence pages at cook time.
use crate::biome;
use sashiko_asset::{
    Digest,
    vt::{PageArchive, PageLayout, PageProducer},
    world::{BiomeMap, MAX_MATERIALS},
};
use std::{io, path::Path};

pub(super) fn cook_surface(map: &BiomeMap, folder: &Path) -> io::Result<Option<Digest>> {
    let Some(config) = map.profile().paging else {
        return Ok(None);
    };
    let layout = config.layout(map.grid())?;
    let source = SurfaceSource { map, layout };
    PageArchive::cook(&folder.join("surface"), &source).map(Some)
}

struct SurfaceSource<'a> {
    map: &'a BiomeMap,
    layout: PageLayout,
}

impl PageProducer for SurfaceSource<'_> {
    fn layout(&self) -> PageLayout {
        self.layout
    }
    fn produce(&self, page: sashiko_asset::vt::PageKey, out: &mut [u8]) -> io::Result<()> {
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
