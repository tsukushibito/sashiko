//! PBR maps for the master. Keep ordinary RGB normals and zero metallic
//! for glTF. The studio packs AO, transmission and wet response on upload.
use super::{Image, Result, bark, relief::light};
use sashiko_vegetation_cook::tree::pine::{Surface, bark::noise};
use sashiko_vegetation_cook::tree::pine::{
    bark::Weather,
    game::{Chart, RootChart},
};
use std::path::Path;

mod cork;
#[cfg(test)]
mod tests;

pub struct Maps {
    pub color: Image,
    pub normal: Image,
    pub orm: Image,
}

pub struct Bank(pub Vec<Maps>);

// Preserve some subpixel contrast only while the major cracks remain
// resolvable. Uniform fields are invariant; the distant tail is a mean.
fn filtered_opening(sums: [f32; 2], step: usize) -> u8 {
    let [mean, second] = sums.map(|s| s / (step * step) as f32);
    let gain = match step {
        2 | 4 => 0.69,
        8 => 0.50,
        16 => 0.32,
        _ => 0.12,
    };
    let spread = (second - mean * mean).max(0.).sqrt();
    (255. - mean - gain * spread.min(mean * 1.6)).round() as u8
}

fn aperture_ao(open: u8) -> f32 {
    0.25 + 0.75 * f32::from(open) / 255.
}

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

impl Maps {
    /// Preserve the orange substrate between real islands of grey cork.
    /// Sample the fitted stem, then include the lips in the tangent map.
    pub fn stem(chart: &Chart, openings: &[[u8; 4]], wood: &Self, cork: &Self) -> Self {
        Self::shell(
            [Chart::WIDTH, Chart::HEIGHT],
            &chart.plates,
            &chart.weather,
            wood,
            cork,
            |x, y| (chart.base(x, y), openings[y * Chart::WIDTH + x][3]),
        )
    }

    /// Bake the actual root flakes into the existing map. Fine roots keep
    /// their grain chart below the eight islands. Reproject the stem at
    /// the collar and rotate its normal map into each root's tangent frame.
    pub fn roots(chart: &Chart, openings: &[u8], wood: &Self, cork: &Self, stem: &Self) -> Self {
        let copy = |m: &Image| Image {
            side: m.side,
            pixels: m.pixels.clone(),
        };
        let mut maps = Self {
            color: copy(&wood.color),
            normal: copy(&wood.normal),
            orm: copy(&wood.orm),
        };
        let (w, h, b) = (RootChart::WIDTH, RootChart::HEIGHT, RootChart::BORDER);
        for root in &chart.roots {
            let samples: Vec<_> = (0..w * h)
                .map(|i| root.sample(i % w, i / w, chart))
                .collect();
            let weather: Vec<_> = samples.iter().map(|p| Weather::bed(p.wood)).collect();
            let [x0, y0] = root.origin();
            let island = Self::shell([w, h], &root.plates, &weather, wood, cork, |x, y| {
                (
                    samples[y * w + x].wood,
                    openings[(y0 + y + b) * Chart::WIDTH + x0 + x + b],
                )
            });
            for y in 0..h + 2 * b {
                for x in 0..w + 2 * b {
                    let src = y.saturating_sub(b).min(h - 1) * w + (x + w - b) % w;
                    let dst = (y0 + y) * maps.color.side + x0 + x;
                    let p = &samples[src];
                    let [u, v] = p.stem;
                    let weight = p.weight;
                    let at = |bole: &Image| {
                        bole.at(
                            (u * bole.side as f32) as usize % bole.side,
                            ((v * bole.height() as f32) as usize).min(bole.height() - 1),
                        )
                    };
                    let blend = |root: &Image, bole: &Image| {
                        let a = root.pixels[src];
                        let b = at(bole);
                        std::array::from_fn(|i| {
                            (a[i] as f32 + weight * (b[i] as f32 - a[i] as f32)).round() as u8
                        })
                    };
                    maps.color.pixels[dst] = blend(&island.color, &stem.color);
                    maps.orm.pixels[dst] = blend(&island.orm, &stem.orm);
                    let aperture = blend(&island.normal, &stem.normal)[3];
                    maps.normal.pixels[dst] = cork::root_normal(
                        island.normal.pixels[src],
                        at(&stem.normal),
                        p.turn,
                        weight,
                    );
                    maps.normal.pixels[dst][3] = aperture;
                }
            }
        }
        maps
    }

    fn shell(
        [w, h]: [usize; 2],
        plates: &[Option<[f32; 3]>],
        weather: &[Weather],
        wood: &Self,
        cork: &Self,
        base: impl Fn(usize, usize) -> ([f32; 2], u8),
    ) -> Self {
        let index = |x, y| y * w + x;
        // Preserve the relief of the thicker basal cork in the baked stem.
        // Cap the response of isolated curled edges, including their AO.
        let height = |x: usize, y: usize| {
            let i = index(x, y);
            plates[i].map_or(0., |p| p[2].min(0.0065))
        };
        let relief = |x, y| height(x, y) + 0.001 * weather[index(x, y)].rise;
        let at = |img: &Image, [u, v]: [f32; 2]| {
            let wrap = |f: f32, n| ((f * n as f32).floor() as i32).rem_euclid(n as i32) as usize;
            img.at(wrap(u, img.side), wrap(v, img.height()))
        };
        let mut normal = Vec::with_capacity(w * h);
        let mut orm = Vec::with_capacity(w * h);
        let color = Image::build_rect(w, h, |x, y| {
            let (bed, open) = base(x, y);
            let (map, uv) = match plates[index(x, y)] {
                Some([u, v, _]) => (cork, [u, v]),
                None => (wood, bed),
            };
            let [r, g, b, a] = at(&map.color, uv);
            let left = (x + w - 1) % w;
            let right = (x + 1) % w;
            let down = (y + 1).min(h - 1);
            let up = y.saturating_sub(1);
            let [nx, ny, _, _] = at(&map.normal, uv);
            let dx = (nx as f32 - 127.5) / 127. + (relief(left, y) - relief(right, y)) * 172.;
            let dy = (ny as f32 - 127.5) / 127. + (relief(x, up) - relief(x, down)) * 135.;
            let f = 127.5 / (1. + dx * dx + dy * dy).sqrt();
            normal.push(pixel([127.5 + f * dx, 127.5 + f * dy, 127.5 + f]));
            let broad = height((x + w - 4) % w, y)
                + height((x + 4) % w, y)
                + height(x, y.saturating_sub(5))
                + height(x, (y + 5).min(h - 1));
            let near = height(left, y) + height(right, y) + height(x, up) + height(x, down);
            let depression = (0.125 * (near + broad) - height(x, y)).max(0.);
            let mut packed = at(&map.orm, uv);
            // The bed behind a plate is dark even on a fully lit plate.
            // Only use the traced bed where that bed is actually visible.
            let exposed = plates[index(x, y)].is_none();
            let aperture = if exposed {
                // A single uncovered sample next to a chipped edge can be
                // under a raised lip. Give long fissures more weight than
                // pinholes when projecting onto a flat surface.
                let support = [(left, y), (right, y), (x, up), (x, down)]
                    .into_iter()
                    .filter(|&(i, j)| plates[index(i, j)].is_none())
                    .count();
                let strength = [0.17, 0.46, 0.78, 0.9, 1.][support];
                (255. - strength * (255. - f32::from(open))).round() as u8
            } else {
                (255. * (1. - 120. * depression).max(0.50)) as u8
            };
            // The long recessed runs are wider than an individual plate.
            // Preserve open shoulders and let the light move over them.
            let hollow = (-weather[index(x, y)].rise * 0.053).clamp(0., 0.55);
            let aperture = (f32::from(aperture) * (1. - hollow)).round() as u8;
            normal[index(x, y)][3] = aperture;
            // Pigment variation is independent of the aperture and sun.
            let [r, g, b] = [r, g, b].map(|c| (c as f32 - 98.) * 1.19 + 98.);
            let mut rgb = [r as u8, g as u8, b as u8, a];
            let weight = if plates[index(x, y)].is_some() {
                0.53
            } else {
                1.
            };
            cork::weather_color(&mut rgb, &mut packed, weather[index(x, y)], weight);
            orm.push(packed);
            rgb
        });
        Self {
            color,
            normal: Image {
                side: w,
                pixels: normal,
            },
            orm: Image {
                side: w,
                pixels: orm,
            },
        }
    }

    /// Keep ordinary RGB normals in portable exports. The game uses XY
    /// with a linear visibility aperture in the otherwise unused alpha.
    pub fn shell_mips(&self) -> Vec<u8> {
        use super::Filter;
        let mut bytes = self.normal.mips(Filter::Linear);
        // Use the original footprint at every level. Repeatedly taking
        // minima would expand a single deep pit into a black rim.
        let mut offset = self.normal.pixels.len() * 4;
        for step in [2, 4, 8, 16, 32] {
            let w = self.normal.side / step;
            let h = self.normal.height() / step;
            if w == 0 || h == 0 {
                break;
            }
            for y in 0..h {
                for x in 0..w {
                    let mut sums = [0f32; 2];
                    for j in y * step..(y + 1) * step {
                        for i in x * step..(x + 1) * step {
                            let blocked = 255. - f32::from(self.normal.at(i, j)[3]);
                            sums[0] += blocked;
                            sums[1] += blocked * blocked;
                        }
                    }
                    bytes[offset + 3] = filtered_opening(sums, step);
                    offset += 4;
                }
            }
        }
        bytes
    }

    // glTF has no visibility cone. Move its ambient term into the
    // conventional occlusion map only after packing the game textures.
    pub fn flatten_opening(&mut self) {
        for (normal, orm) in self.normal.pixels.iter_mut().zip(&mut self.orm.pixels) {
            orm[0] = (f32::from(orm[0]) * aperture_ao(normal[3])).round() as u8;
            normal[3] = 255;
        }
    }

    pub fn sprays(atlas: sashiko_vegetation_cook::tree::pine::game::Atlas) -> Self {
        let color = Image {
            side: atlas.side,
            pixels: atlas.pixels,
        };
        let (normal, mut orm) = bark::bake(&color);
        for (o, c) in orm.pixels.iter_mut().zip(&color.pixels) {
            *o = [179 + c[1] / 4, 158, 0, 255];
        }
        Self { color, normal, orm }
    }

    pub fn spray_mips(&self) -> Vec<u8> {
        use super::Filter;
        let mut bytes = self.color.pixels.as_flattened().to_vec();
        let mut src = &self.color;
        let mut mip;
        while src.side > 4 {
            let mut next = src.half(Filter::Cutout);
            if next.side >= 16 {
                let n = next.side / 8;
                // Preserve the openings between pairs of needles when a mip
                // covers an entire tuft. Texture-local detail follows the wind.
                if (8..=64).contains(&n) {
                    for (i, p) in next.pixels.iter_mut().enumerate() {
                        let v = (i / next.side % n) as f32 / n as f32;
                        if v > 0.67 || p[3] == 0 {
                            continue;
                        }
                        let h = (i as u32).wrapping_mul(0x85ebca6b);
                        let u = ((h ^ (h >> 13)).wrapping_mul(0xc2b2ae35) >> 24) as f32 / 255.;
                        p[3] = (p[3] as f32 * (0.25 + u * 1.47)) as u8;
                        for c in &mut p[..3] {
                            *c = (*c as f32 * (0.67 + u * 0.59)) as u8;
                        }
                    }
                }
                next.preserve_coverage::<64>(src, 8);
                // A filtered twig must still join the parent branch.
                // Preserve the existing brown stem in the lower rows.
                if (4..=32).contains(&n) {
                    for y in next.side / 2..next.side {
                        if y % n < n * 11 / 20 {
                            continue;
                        }
                        for cell in 0..8 {
                            let centre = y * next.side + cell * n + n / 2;
                            for texel in &mut next.pixels[centre - 1..=centre] {
                                if texel[3] > 9 && texel[0] > texel[1] {
                                    texel[3] = texel[3].max(138);
                                }
                            }
                        }
                    }
                }
                // The last two rows hold whole branch fans. At great
                // distance the alpha peak of each tuft can disappear.
                if n <= 16 {
                    for p in &mut next.pixels[next.side * next.side * 3 / 4..] {
                        p[3] = (p[3] as f32 * 1.10) as u8;
                    }
                }
            }
            bytes.extend_from_slice(next.pixels.as_flattened());
            mip = next;
            src = &mip;
        }
        bytes
    }

    pub fn levels(&self, surface: Surface, channel: usize) -> Vec<u8> {
        self.packed(surface, channel, false)
    }

    pub fn packed(&self, surface: Surface, channel: usize, sprays: bool) -> Vec<u8> {
        use super::Filter;
        let needle = surface == Surface::Needle;
        match channel {
            0 => self.color.mips(Filter::Color),
            1 => Image::build_rect(self.color.side, self.color.height(), |x, y| {
                let [r, g, _, _] = self.normal.at(x, y);
                let transmission = if sprays {
                    105
                } else if needle {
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
