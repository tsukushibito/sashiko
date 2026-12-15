//! Tile one immutable, single-scenario UV2 rectangle at cook time.
//! The same rectangle can be referenced by many independently drawn meshes.
//! Never downsample placement records, unrelated charts, or a packed mask as RGB.
use super::{PageFormat, PageKey, PageLayout, PageProducer};
use crate::invalid;
use sashiko_renderer::pbr::LightmapPage;
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct LightmapFlags {
    pub rough_reflections: bool,
    pub directional_sky: bool,
}

pub struct LightmapTiles {
    layout: PageLayout,
    flags: LightmapFlags,
    levels: Vec<Vec<[f32; 4]>>,
}

impl LightmapTiles {
    /// Slot numbers start at one. Multiple scenarios and distinct back charts
    /// stay on the ordinary surface path until explicitly baked into one chart.
    pub fn new(page: &LightmapPage, slot: u32) -> io::Result<Self> {
        let data = page.rgba32f().as_chunks::<16>().0;
        let at = |i: usize| {
            data[i]
                .as_chunks::<4>()
                .0
                .try_into()
                .map(|words: &[[u8; 4]; 4]| words.map(f32::from_le_bytes))
                .unwrap()
        };
        let [slots, keys, start, flags] = at(0).map(|n| n as usize);
        if slot == 0 || slot as usize > slots || keys != 1 {
            return Err(invalid(
                "expected one lightmap key and an existing placement slot",
            ));
        }
        let [origin, pitch, back, stride] = at(2 * slot as usize - 1).map(|n| n as usize);
        if (origin, pitch) != (back, stride) {
            return Err(invalid("separate back charts require resident lighting"));
        }
        let [w, h, _, _] = at(2 * slot as usize).map(|n| n as usize);
        let layout = PageLayout::image([w as u32, h as u32], PageFormat::Lightmap, [false; 2])?;
        let flags = LightmapFlags {
            rough_reflections: flags & 1 != 0,
            directional_sky: flags & 2 != 0,
        };
        // LightmapPage guarantees a one-texel border on all four sides.
        let mut base = Vec::with_capacity((w + 2) * (h + 2));
        for y in 0..h + 2 {
            let i = start + origin - pitch - 1 + y * pitch;
            base.extend((i..i + w + 2).map(at));
        }
        let mut levels = vec![base];
        for mip in 0..layout.root().mip {
            let [w, h] = [w, h].map(|v| (v >> mip).max(1));
            let [nw, nh] = [w, h].map(|v| (v / 2).max(1));
            let prev = levels.last().unwrap();
            let mut next = Vec::with_capacity((nw + 2) * (nh + 2));
            for y in 0..nh + 2 {
                let y = y.saturating_sub(1).min(nh - 1);
                for x in 0..nw + 2 {
                    let x = x.saturating_sub(1).min(nw - 1);
                    let mut color = [0f64; 3];
                    let mut count = 0;
                    for j in y * h / nh..(y + 1) * h / nh {
                        for i in x * w / nw..(x + 1) * w / nw {
                            let pixel = prev[(j + 1) * (w + 2) + i + 1];
                            for c in 0..3 {
                                color[c] += f64::from(pixel[c]);
                            }
                            count += 1;
                        }
                    }
                    let [r, g, b] = color.map(|v| (v / f64::from(count)) as f32);
                    // Pick one complete directional visibility sample at the center.
                    let i = (2 * x + 1) * w / (2 * nw);
                    let j = (2 * y + 1) * h / (2 * nh);
                    next.push([r, g, b, prev[(j + 1) * (w + 2) + i + 1][3]]);
                }
            }
            levels.push(next);
        }
        Ok(Self {
            layout,
            flags,
            levels,
        })
    }

    /// Repack one complete level for ordinary, whole-chart streaming.
    /// Both paths consume the same filtered radiance, mask and border pixels.
    pub fn surface_level(
        &self,
        mip: u8,
    ) -> sashiko_renderer::pipeline::PipelineResult<LightmapPage> {
        use sashiko_renderer::pbr::{SurfaceLightmapIndex, SurfacePageRecord};
        let data = self
            .levels
            .get(usize::from(mip))
            .ok_or("unknown lightmap mip")?;
        let [w, h] = self.layout.pixels().map(|v| (v >> mip).max(1));
        let stride = (w + 2) as f32;
        let flags =
            u32::from(self.flags.rough_reflections) | (u32::from(self.flags.directional_sky) << 1);
        let header = [
            [1., 1., 3., flags as f32],
            [stride + 1., stride, stride + 1., stride],
            [w as f32, h as f32, 0., 0.],
        ];
        let extent = [w + 2, h + 3];
        let len = (extent[0] * extent[1]) as usize * 16;
        let mut bytes = Vec::with_capacity(len);
        for v in header.iter().chain(data).flatten() {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        bytes.resize(len, 0);
        let page = SurfacePageRecord::from_texels(1, extent, vec![0], &bytes)?;
        let index = SurfaceLightmapIndex::new(1, vec![page], [0; 32])?;
        let maps = index.load([0], None, |_| Ok(std::mem::take(&mut bytes)))?;
        Ok(maps.into_parts().0.pop().unwrap())
    }

    pub fn flags(&self) -> LightmapFlags {
        self.flags
    }
}

impl PageProducer for LightmapTiles {
    fn layout(&self) -> PageLayout {
        self.layout
    }
    fn produce(&self, page: PageKey, out: &mut [u8]) -> io::Result<()> {
        let l = self.layout;
        l.index(page)?;
        if out.len() != l.bytes() {
            return Err(invalid("wrong lightmap tile size"));
        }
        let level = &self.levels[page.mip as usize];
        let [w, h] = l.pixels().map(|v| (v >> page.mip).max(1) as usize);
        let [x, y] = page
            .xy
            .map(|n| i32::from(n) * i32::from(l.inner()) - i32::from(l.gutter()) + 1);
        let side = usize::from(l.side());
        for (i, dest) in out.as_chunks_mut::<16>().0.iter_mut().enumerate() {
            let col = (x + (i % side) as i32).clamp(0, w as i32 + 1);
            let row = (y + (i / side) as i32).clamp(0, h as i32 + 1);
            let p = level[row as usize * (w + 2) + col as usize];
            for (d, v) in dest.as_chunks_mut::<4>().0.iter_mut().zip(p) {
                d.copy_from_slice(&v.to_le_bytes());
            }
        }
        Ok(())
    }
}
