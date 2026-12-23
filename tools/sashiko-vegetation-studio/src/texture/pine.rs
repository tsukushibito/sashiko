//! PBR maps for the master. Keep ordinary RGB normals and zero metallic
//! for glTF. The studio packs AO, transmission and wet response on upload.
use super::{Image, Result, bark, relief::light};
use sashiko_vegetation_cook::tree::pine::{Surface, bark::noise};
use std::path::Path;

mod cork;

pub struct Maps {
    pub color: Image,
    pub normal: Image,
    pub orm: Image,
}

pub struct Bank(pub Vec<Maps>);

impl Bank {
    pub fn load(root: &Path, include_site: bool) -> Result<Self> {
        let scan = Image::source(root, "pine_detail.png", false)?;
        // The filter widths and the physical pitch of the four charts
        // are defined for the packed 1K detail source.
        if scan.side != 1024 {
            return Err("pine_detail.png: expected the 1024 x 1024 packed pine scan".into());
        }
        let bark = Image::source(root, "akamatsu_bark.png", false)?.tiled(scan.side);
        let source = cork::Grain::from_scan(scan);
        // Bake the expensive bark fields concurrently once, while opening
        // the document. Preserve the order of the material slots.
        let bake = |kind| -> Result<Maps> {
            Ok(match kind {
                Surface::Root | Surface::Limb => unreachable!("derived from the bole"),
                Surface::Bole | Surface::OuterBark => cork::bake(&source, &bark, kind),
                Surface::Needle | Surface::Scale => organ(kind),
                Surface::Granite => granite(),
                Surface::Soil => soil(root)?,
            })
        };
        std::thread::scope(|scope| {
            let workers: Vec<_> = Surface::ALL
                .into_iter()
                .filter(|kind| include_site || !kind.is_site())
                .filter(|kind| !matches!(kind, Surface::Root | Surface::Limb))
                .map(|kind| scope.spawn(move || bake(kind)))
                .collect();
            let mut maps = workers
                .into_iter()
                .map(|job| job.join().map_err(|_| "pine material bake failed")?)
                .collect::<Result<Vec<_>>>()?;
            // All three wood charts start with the exact same texels.
            // Insert the two derivatives in slot order for preview and glTF.
            let [root, limb] =
                [Surface::Root, Surface::Limb].map(|kind| cork::shaft(&maps[0], kind));
            maps.insert(Surface::Root as usize, root);
            maps.insert(Surface::Limb as usize, limb);
            Ok(Self(maps))
        })
    }
}

fn pixel(rgb: [f32; 3]) -> [u8; 4] {
    let [r, g, b] = rgb.map(|v| v.round().clamp(0., 255.) as u8);
    [r, g, b, 255]
}

fn organ(kind: Surface) -> Maps {
    let needle = kind == Surface::Needle;
    let n = 256;
    let color = Image::build(n, |x, y| {
        let u = x as f32 / n as f32;
        let v = y as f32 / n as f32;
        let variation = noise([u, v], 14, 112) * 0.09 + noise([u, v], 125, 160) * 0.048;
        let (rgb, value) = if !needle {
            let edge = ((u - 0.82) * 8.).clamp(0., 1.);
            (
                [130. + 42. * v, 74. + 46. * v, 39. + 44. * v],
                0.44 + u * 0.62 + edge * 0.26 + variation * 2.83,
            )
        } else if v > 0.81 {
            ([161., 111., 53.], 0.63 + u * 0.55 + variation)
        } else {
            // New terminal leaves are shorter and brighter. Shaded bases
            // have less chlorophyll visible between the papery sheaths.
            (
                [38. + 85. * v, 63. + 84. * v, 38. + 21. * v],
                0.74 + u * 0.47 + variation,
            )
        };
        pixel(rgb.map(|c| c * value))
    });
    let (normal, mut orm) = bark::bake(&color);
    for (i, p) in orm.pixels.iter_mut().enumerate() {
        let u = (i % n) as f32 / n as f32;
        p[0] = (134. + 121. * (2.1 * u).min(1.)) as u8;
        if needle {
            p[1] = (142. - 31. * light(color.pixels[i])) as u8;
        }
    }
    Maps { color, normal, orm }
}

fn soil(dir: &Path) -> Result<Maps> {
    let mut color = Image::source(dir, "soil.png", false)?;
    let mut normal = Image::source(dir, "soil_normal.png", false)?;
    if color.side != normal.side {
        return Err("soil maps have different sizes".into());
    }
    let orm = Image::build(color.side, |x, y| {
        let [r, g, b, _] = color.at(x, y);
        let i = x + y * color.side;
        color.pixels[i] = pixel([r as f32 * 0.67, g as f32 * 0.65, b as f32 * 0.61]);
        let v = normal.pixels[i][3];
        normal.pixels[i][3] = 255;
        [236, v.clamp(128, 220), 0, 255]
    });
    Ok(Maps { color, normal, orm })
}

fn granite() -> Maps {
    let n = 1024;
    let color = Image::build(n, |x, y| {
        let uv = [x as f32 / n as f32, y as f32 / n as f32];
        let cloud = noise(uv, 7, 5) + noise(uv, 17, 23) * 0.6;
        let crystals = noise(uv, 311, 327);
        let quartz = noise(uv, 512, 591);
        let lichens = ((cloud + noise(uv, 66, 70) * 0.32 - 0.56) * 4.).clamp(0., 1.);
        let l = 110. + 16. * cloud + noise(uv, 70, 72) * 21. + 27. * crystals + 22. * quartz
            - 64. * (-crystals * 4. - 1.53).clamp(0., 1.);
        pixel([
            l + 7. - 43. * lichens,
            l - 30. * lichens,
            l - 5. - 54. * lichens,
        ])
    });
    let (normal, orm) = bark::bake(&color);
    Maps { color, normal, orm }
}

#[cfg(all(windows, feature = "desktop"))]
impl Maps {
    pub fn levels(&self, surface: Surface, channel: usize) -> Vec<u8> {
        use super::Filter;
        let needle = surface == Surface::Needle;
        match channel {
            0 => self.color.mips(Filter::Color),
            1 => Image::build_rect(self.color.side, self.color.height(), |x, y| {
                let [r, g, _, _] = self.normal.at(x, y);
                let transmission = if needle {
                    if y * 100 < self.color.height() * 81 {
                        108
                    } else {
                        41
                    }
                } else {
                    0
                };
                [r, g, self.orm.at(x, y)[0], transmission]
            })
            .mips(Filter::Linear),
            _ => Image::build_rect(self.color.side, self.color.height(), |x, y| {
                let [ao, rough, _, _] = self.orm.at(x, y);
                let wet = match surface {
                    Surface::Needle => 235,
                    Surface::Bole | Surface::Root | Surface::Limb => 210,
                    Surface::OuterBark => 146,
                    _ => 182,
                };
                [ao, rough, wet, 255]
            })
            .mips(Filter::Linear),
        }
    }
}
