//! PBR maps for the master. Keep ordinary RGB normals and zero metallic
//! for glTF. The studio packs AO, transmission and wet response on upload.
use super::{Image, Result, bark, relief::light};
use sashiko_vegetation_cook::tree::pine::{
    Surface,
    bark::{noise, plate},
};
use std::path::Path;

pub struct Maps {
    pub color: Image,
    pub normal: Image,
    pub orm: Image,
}

pub struct Bank(pub Vec<Maps>);

impl Bank {
    pub fn load(root: &Path, include_site: bool) -> Result<Self> {
        let source = Image::source(root, "akamatsu_bark.png", false)?.tiled(1024);
        // Bake the expensive bark fields concurrently once, while opening
        // the document. Preserve the order of the material slots.
        let bake = |kind| -> Result<Maps> {
            Ok(match kind {
                Surface::Bole | Surface::OuterBark => trunk(&source, kind),
                Surface::Root | Surface::Limb => wood(&source, kind),
                Surface::Needle | Surface::Scale => organ(kind),
                Surface::Granite => granite(),
                Surface::Soil => soil(root)?,
            })
        };
        std::thread::scope(|scope| {
            let workers: Vec<_> = Surface::ALL
                .into_iter()
                .filter(|kind| include_site || !kind.is_site())
                .map(|kind| scope.spawn(move || bake(kind)))
                .collect();
            let maps = workers
                .into_iter()
                .map(|job| job.join().map_err(|_| "pine material bake failed")?)
                .collect::<Result<_>>()?;
            Ok(Self(maps))
        })
    }
}

fn pixel(rgb: [f32; 3]) -> [u8; 4] {
    let [r, g, b] = rgb.map(|v| v.round().clamp(0., 255.) as u8);
    [r, g, b, 255]
}

fn wood(source: &Image, kind: Surface) -> Maps {
    let n = source.side;
    let mut occlusion = Vec::with_capacity(n * n);
    let color = Image::build(n, |x, y| {
        let t = y as f32 / n as f32;
        let uv = [x as f32 / n as f32, t];
        let p = plate(uv);
        let grain = noise(uv, 143, 83);
        let patina = noise([uv[0], t], 10, 11) + 0.45 * noise(uv, 37, 22);
        let [r, g, b, _] = source.at(x, y);
        let [r, g, b] = [r, g, b].map(f32::from);
        let luma = (r + 2. * g + b) * 0.25;
        let grey = (luma - 113.) * 0.95 + 84. + 12. * patina;
        let old = [grey * 1.09, grey * 0.996, grey * 0.90];
        let fresh = [0.92 * r + 3., 1.01 * g, 1.08 * b];
        let age = if kind == Surface::Root { 0.89 } else { 0.115 };
        let age = (age + 0.36 * p.variation + 0.23 * patina - 0.065 * grain).clamp(0., 1.);
        let depth = p.fissure * (0.28 + age * 0.39);
        let shadow = (1. - depth) * (0.976 + 0.087 * p.variation + grain * 0.044);
        occlusion.push((250. * (1. - depth * 0.58)) as u8);
        pixel(std::array::from_fn(|k| {
            (fresh[k] + (old[k] - fresh[k]) * age) * shadow
        }))
    });
    let (normal, mut orm) = bark::bake(&color);
    for (v, ao) in orm.pixels.iter_mut().zip(occlusion) {
        v[0] = ao;
    }
    Maps { color, normal, orm }
}

/// Both surfaces represent outer bark. Where a scale has come away the
/// newly exposed layer is orange-brown. Weathering dulls the older faces.
fn trunk(source: &Image, kind: Surface) -> Maps {
    let n = source.side;
    let outer = kind == Surface::OuterBark;
    let mut relief = Vec::with_capacity(n * n);
    let mut orm = Vec::with_capacity(n * n);
    let color = Image::build(n, |x, y| {
        let uv = [x as f32 / n as f32, y as f32 / n as f32];
        let src = source.at(x, y);
        let fibre = noise(uv, 231, 67);
        let grain = noise(uv, 417, 312);
        let patina = noise(uv, 11, 8) + 0.48 * noise(uv, 43, 17);
        let luma = light(src);
        let split = (1.0 - luma * 3.5).clamp(0., 1.);
        let grain_color = (f32::from(src[0]) - f32::from(src[1]) - 64.) / 128.;
        // Smaller islands of old bark persist even inside the wider gaps.
        // Break their edge along the fibres of the source material.
        let fleck = noise(uv, 71, 49);
        let worn = (patina * 0.36
            + noise(uv, 47, 14)
            + 0.38 * fleck
            + 0.19 * fibre
            + 0.84 * grain_color
            + 0.13 * grain)
            .clamp(-1., 1.);
        // The source supplies short grooves and fibres at sub-plate scale.
        // Keep the broad pigmentation changes out of the normal map.
        let (tone, rust, contrast, rough, depth) = if outer {
            // The plate's U offset selects its age. Preserve a little ochre
            // in younger flakes without painting the bright red gaps over
            // the broad, dull grey faces. Most of the hue is in the bed.
            let age = uv[0].min((1. - uv[0]) * 8.);
            let warm = ((age - 0.425) * 3.6).clamp(0., 1.);
            let soil = ((0.395 - age) * 4.).clamp(0., 1.);
            let rust =
                (0.09 + 0.31 * warm + 0.12 * patina + 0.19 * worn + 0.065 * fleck).clamp(0., 0.48);
            (
                115. + 3. * warm + patina * 14. + fleck * 10. - soil * 32. - 12. * worn,
                rust,
                159.,
                212.,
                0.68,
            )
        } else {
            // A recently exposed surface is smoother than the flaking
            // scales above it. Keep veins and fine grain in the openings.
            let remnant = ((-worn - 0.26) * 2.55).clamp(0., 1.);
            let fresh = (0.82 + patina * 0.16 + fleck * 0.08 + grain_color * 0.27).clamp(0.48, 1.);
            (
                113. + patina * 12. + fleck * 6. + remnant * 2.,
                fresh * (1. - 0.68 * remnant),
                152.,
                172. + 17. * remnant,
                0.49 + 0.16 * remnant,
            )
        };
        let value = tone + (luma - 0.45) * contrast + fibre * 6. + grain * 10.;
        let ao = 248. - 91. * split;
        orm.push([
            ao as u8,
            (rough + grain * 9. + 17. * split + patina * 8.) as u8,
            0,
            255,
        ]);
        relief.push(depth * (luma - 0.086 * split + 0.038 * fibre + 0.027 * grain));
        pixel([
            value * (1.044 + 0.408 * rust),
            value * (1.0 - 0.082 * rust),
            value * (0.971 - 0.325 * rust),
        ])
    });
    Maps {
        color,
        normal: bark::relief(n, &relief),
        orm: Image {
            side: n,
            pixels: orm,
        },
    }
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
            1 => Image::build(self.color.side, |x, y| {
                let [r, g, _, _] = self.normal.at(x, y);
                let transmission = if needle {
                    if y * 100 < self.color.side * 81 {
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
            _ => Image::build(self.color.side, |x, y| {
                let [ao, rough, _, _] = self.orm.at(x, y);
                let wet = match surface {
                    Surface::Needle => 235,
                    Surface::Bole => 210,
                    Surface::OuterBark => 146,
                    _ => 182,
                };
                [ao, rough, wet, 255]
            })
            .mips(Filter::Linear),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plates_are_opaque_rougher_and_greyer_than_the_exposed_bed() {
        let source = Image::build(64, |_, _| [156, 93, 62, 255]);
        let outer = trunk(&source, Surface::OuterBark);
        let bed = trunk(&source, Surface::Bole);
        // Check the distributions on a uniform source. Comparing averages
        // alone let entire scales blend in with the newly exposed patches.
        let share = |m: &Maps, band: fn(f32) -> bool| {
            let n = m
                .color
                .pixels
                .iter()
                .filter(|&&[r, g, b, a]| {
                    assert_eq!(a, 255);
                    assert!(r > 0 && r >= g && g >= b);
                    band(f32::from(r - b) / f32::from(r))
                })
                .count();
            n as f32 / m.color.pixels.len() as f32
        };
        assert!(share(&outer, |s| s < 0.30) > 0.75);
        assert!(share(&bed, |s| s > 0.40) > 0.50);
        assert!(share(&bed, |s| s < 0.30) > 0.05);
        // Higher U on the same material is used for younger flakes.
        let redness = |x| {
            (0..source.side)
                .map(|y| {
                    let [r, _, b, _] = outer.color.at(x, y);
                    f32::from(r - b) / f32::from(r)
                })
                .sum::<f32>()
        };
        assert!(redness(source.side / 4) < redness(source.side * 3 / 4));
        for (&a, &b) in outer.orm.pixels.iter().zip(&bed.orm.pixels) {
            assert_eq!((a[2], b[2]), (0, 0));
            assert!(a[1] > b[1]);
        }
        assert_ne!(outer.normal.pixels, bed.normal.pixels);
    }
}
