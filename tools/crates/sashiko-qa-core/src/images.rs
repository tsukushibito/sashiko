//! Previews are derived from archived planes. Metric comparisons always read
//! the original values, never a contrast-adjusted diagnostic image.
use crate::{
    Frame, Plane, Result,
    frame::{pixels, rgba, u32_at},
};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

pub const VIEWS: [&str; 22] = [
    "color",
    "scene",
    "depth",
    "linear_depth",
    "blend",
    "previous_statistics",
    "motion",
    "id",
    "lod",
    "sun",
    "cascade",
    "vsm_level",
    "vsm_fallback",
    "history",
    "previous",
    "weight",
    "reason",
    "statistics",
    "shadow0",
    "shadow1",
    "shadow2",
    "shadow3",
];
pub const SHADOWS: [&str; 4] = ["shadow0", "shadow1", "shadow2", "shadow3"];

fn view_plane(view: &str) -> Result<Plane> {
    use Plane::*;
    Ok(match view {
        "color" => Color,
        "scene" => Scene,
        "depth" => Depth,
        "motion" | "linear_depth" => Motion,
        "id" | "lod" => Identity,
        "sun" | "cascade" | "blend" | "vsm_level" | "vsm_fallback" => Sun,
        "history" => History,
        "weight" | "reason" => Decision,
        "previous" => Previous,
        "statistics" => Statistics,
        "previous_statistics" => PreviousStatistics,
        "shadow0" => Shadow0,
        "shadow1" => Shadow1,
        "shadow2" => Shadow2,
        "shadow3" => Shadow3,
        _ => return Err("unknown view".into()),
    })
}

pub struct Picture {
    pub extent: [u32; 2],
    pub rgb: Vec<u8>,
}
fn byte(x: f32) -> u8 {
    (x.clamp(0., 1.) * 255.).round() as u8
}
fn srgb(x: f32) -> u8 {
    byte(if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    })
}
fn heat(x: f32) -> [u8; 3] {
    [byte(2. * x), byte(2. * x - 1.), byte((1. - x) * 0.5)]
}
fn palette(id: u32) -> [u8; 3] {
    if id == 0 {
        return [0; 3];
    }
    let [r, g, b, _] = id.wrapping_mul(0x9e3779b1).to_be_bytes();
    [r | 0x20, g | 0x20, b | 0x20]
}

impl Picture {
    pub fn png(&self, out: impl Write) -> Result<()> {
        let mut encoder = png::Encoder::new(out, self.extent[0], self.extent[1]);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&self.rgb)?;
        writer.finish()?;
        Ok(())
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let mut out = BufWriter::new(File::create_new(path)?);
        self.png(&mut out)?;
        out.flush()?;
        Ok(())
    }
    pub fn grid(tiles: &[Self], columns: u32) -> Result<Self> {
        if columns == 0 || tiles.is_empty() {
            return Err("empty grid".into());
        }
        let [w, h] = tiles[0].extent;
        let rows = u32::try_from(tiles.len())?.div_ceil(columns);
        let size = [
            w.checked_mul(columns).ok_or("grid width")?,
            h.checked_mul(rows).ok_or("grid height")?,
        ];
        let mut rgb = vec![0; pixels(size)? * 3];
        for (i, t) in tiles.iter().enumerate() {
            if t.extent != [w, h] {
                return Err("grid size mismatch".into());
            }
            let (x, y) = (i as u32 % columns * w, i as u32 / columns * h);
            for (r, row) in t.rgb.chunks_exact(w as usize * 3).enumerate() {
                let at = ((y + r as u32) * size[0] + x) as usize * 3;
                rgb[at..at + row.len()].copy_from_slice(row);
            }
        }
        Ok(Self { extent: size, rgb })
    }
    pub fn difference(&self, other: &Self) -> Result<Self> {
        if self.extent != other.extent {
            return Err("different image grids".into());
        }
        Ok(Self {
            extent: self.extent,
            rgb: self
                .rgb
                .iter()
                .zip(&other.rgb)
                .map(|(a, b)| a.abs_diff(*b).saturating_mul(8))
                .collect(),
        })
    }
}

impl Frame {
    /// Return the native channels rather than values from the converted PNG.
    /// This also exposes shadow depth on a cascade's own grid.
    pub fn texel(&self, view: &str, [x, y]: [u32; 2]) -> Result<serde_json::Value> {
        use Plane::*;
        use serde_json::json;
        let extent = self.view_size(view)?;
        let [w, h] = extent;
        if x >= w || y >= h {
            return Err("texel outside view".into());
        }
        let i = (y * w + x) as usize;
        let layer = view_plane(view)?;
        let data = self.plane(layer);
        let value = match layer {
            Color | Statistics | PreviousStatistics => json!(&data[4 * i..][..4]),
            Depth | Shadow0 | Shadow1 | Shadow2 | Shadow3 => json!(f32::from_bits(u32_at(data, i))),
            Identity => {
                let token = u32_at(data, i);
                json!({"token":token,"part":self.part(token)})
            }
            _ => json!(rgba(data, i)),
        };
        Ok(
            json!({"frame":self.info.frame,"view":view,"plane":layer,"extent":extent,
            "pixel":[x,y],"value":value,"bytes":&data[i*layer.bytes()..][..layer.bytes()]}),
        )
    }

    pub fn view_size(&self, name: &str) -> Result<[u32; 2]> {
        match (self.info.vsm.is_some(), name) {
            (true, "cascade" | "blend") | (false, "vsm_level" | "vsm_fallback") => {
                return Err("view unavailable for this shadow technique".into());
            }
            _ => {}
        }
        view_plane(name)?
            .extent(&self.info)
            .ok_or_else(|| "requested plane is unavailable for this frame".into())
    }

    /// Native crop first. Downsample only when explicitly making a preview.
    pub fn picture(
        &self,
        name: &str,
        crop: Option<[u32; 4]>,
        preview: Option<[u32; 2]>,
    ) -> Result<Picture> {
        use Plane::*;
        let [w, h] = self.view_size(name)?;
        let [left, top, cw, ch] = crop.unwrap_or([0, 0, w, h]);
        if cw == 0 || ch == 0 || cw > w || ch > h || left > w - cw || top > h - ch {
            return Err("crop outside the image".into());
        }
        let [ow, oh] = preview.unwrap_or([cw, ch]);
        let mut rgb = Vec::with_capacity(pixels([ow, oh])? * 3);
        let table: [u8; 256] = std::array::from_fn(|i| srgb(i as f32 / 255.));
        let mut cache = (0, [0; 3]);
        for y in 0..oh {
            let row = (top + y * ch / oh) * w;
            for x in 0..ow {
                let i = (row + left + x * cw / ow) as usize;
                let pixel = match name {
                    "color" => {
                        let data = &self.plane(Color)[i * 4..];
                        [
                            table[data[0] as usize],
                            table[data[1] as usize],
                            table[data[2] as usize],
                        ]
                    }
                    "scene" | "history" | "previous" => {
                        let a = rgba(
                            self.plane(match name {
                                "scene" => Scene,
                                "previous" => Previous,
                                _ => History,
                            }),
                            i,
                        );
                        std::array::from_fn(|k| srgb(a[k] / (1. + a[k])))
                    }
                    "depth" => {
                        let d = f32::from_bits(u32_at(self.plane(Depth), i));
                        [byte((1. - d).max(0.).powf(0.25)); 3]
                    }
                    "linear_depth" => {
                        let z = rgba(self.plane(Motion), i)[3];
                        [byte(1. / (1. + z.max(0.) / 20.)); 3]
                    }
                    "motion" => {
                        let [x, y, z, _] = rgba(self.plane(Motion), i);
                        if z <= 0. {
                            [0; 3]
                        } else {
                            [byte(0.5 + x / 32.), byte(0.5 + y / 32.), 128]
                        }
                    }
                    "id" | "lod" => {
                        let id = u32_at(self.plane(Identity), i);
                        if id != cache.0 {
                            cache = (
                                id,
                                self.part(id).map_or(
                                    if id == 0 { [0; 3] } else { [255, 0, 255] },
                                    |p| {
                                        if name == "lod" {
                                            p.lod.map_or([55; 3], |l| palette(1 + u32::from(l)))
                                        } else {
                                            palette(p.object.bytes().fold(2166136261u32, |h, b| {
                                                (h ^ u32::from(b)).wrapping_mul(16777619)
                                            }))
                                        }
                                    },
                                ),
                            );
                        }
                        cache.1
                    }
                    "blend" | "vsm_fallback" => heat(rgba(self.plane(Sun), i)[2]),
                    "sun" | "cascade" | "vsm_level" => {
                        let [v, c, b, active] = rgba(self.plane(Sun), i);
                        if active == 0. {
                            [25, 15, 45]
                        } else if active == 2. {
                            [255, 0, 0]
                        } else if name == "sun" {
                            [byte(v); 3]
                        } else {
                            if self.info.vsm.is_some() {
                                palette(1 + (c as u32).min(7))
                            } else {
                                let cascade = (c as u32).min(3);
                                let a = palette(1 + cascade);
                                let z = palette(2 + cascade);
                                std::array::from_fn(|i| {
                                    (f32::from(a[i]) * (1. - b) + f32::from(z[i]) * b) as u8
                                })
                            }
                        }
                    }
                    "statistics" | "previous_statistics" => {
                        let a = &self.plane(if name == "previous_statistics" {
                            PreviousStatistics
                        } else {
                            Statistics
                        })[i * 4..];
                        [a[2], a[0], a[3]]
                    }
                    "weight" => heat(rgba(self.plane(Decision), i)[0]),
                    "reason" => palette(rgba(self.plane(Decision), i)[1] as u32),
                    _ => {
                        let cascade = [Shadow0, Shadow1, Shadow2, Shadow3]
                            [SHADOWS.iter().position(|&s| s == name).unwrap()];
                        [byte(f32::from_bits(u32_at(self.plane(cascade), i))); 3]
                    }
                };
                rgb.extend_from_slice(&pixel);
            }
        }
        Ok(Picture {
            extent: [ow, oh],
            rgb,
        })
    }
}
