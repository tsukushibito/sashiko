use super::*;
use sha2::{Digest, Sha256};

/// BC3 retains alpha (cutout or transmission). Mips already preserve cutout coverage.
fn encode(mut pixels: &[u8], srgb: bool) -> Vec<u8> {
    let mut encoded = vec![0; lod::package::MAP_BYTES];
    let params = texpresso::Params {
        weights: if srgb {
            texpresso::COLOUR_WEIGHTS_PERCEPTUAL
        } else {
            texpresso::COLOUR_WEIGHTS_UNIFORM
        },
        ..Default::default()
    };
    let mut cursor = 0;
    for level in 0..5 {
        let n = lod::package::SIDE >> level;
        let (mip, rest) = pixels.split_at(n * n * 4);
        texpresso::Format::Bc3.compress(mip, n, n, params, &mut encoded[cursor..cursor + n * n]);
        pixels = rest;
        cursor += n * n;
    }
    encoded
}

use lod::package::{DIVISIONS, Profile};
use sashiko_vegetation_cook::Mesh;
use std::io::{BufWriter, Write};

pub fn profile(d: &GrassDesign) -> Profile {
    let side = d.stand.side as usize;
    let ratio = d.stand.ratio;
    Profile {
        side,
        response: d.response,
        flex: 1. - 0.84 * (d.plants[0].stiffness * (1. - ratio) + d.plants[1].stiffness * ratio),
        ends: std::array::from_fn(|l| lod::Knob::End.value(d.lod[l], l)),
        fade: std::array::from_fn(|l| lod::Knob::Fade.value(d.lod[l], l)),
    }
}
impl Reference {
    pub(super) fn write_stand(&self, out: &mut impl Write, folder: &Path) -> Result<()> {
        let d = &self.design;
        let layers = self
            .levels
            .as_ref()
            .ok_or("choose a stand, not a single plant")?;
        profile(d).write(out)?;
        out.write_all(layers.projected.footprint.as_flattened())?;
        for i in 0..5 {
            let rgba = if i < 3 {
                self.maps.levels(i)
            } else {
                layers.projected.maps.levels(i - 3)
            };
            let bytes = encode(&rgba, i == 0 || i == 3);
            out.write_all(&Sha256::digest(&bytes))?;
            fs::write(folder.join(format!("stand.{i}.gmap")), bytes)?;
        }
        Self::geometry(out, d, layers, &self.skeleton)
    }

    // The editor runs the same spatial partition and topology selection as the
    // packager, while retaining its live, uncompressed material maps.
    #[cfg(all(windows, feature = "desktop"))]
    pub fn preview(&self, layers: &Levels, verge: bool) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        let d = &self.design;
        profile(d).write(&mut out)?;
        out.extend_from_slice(layers.projected.footprint.as_flattened());
        out.extend_from_slice(&[0; 160]);
        if verge {
            Self::geometry(&mut out, d, layers, &grow(&layers.design)?)?;
        } else {
            Self::geometry(&mut out, d, layers, &self.skeleton)?;
        }
        Ok(out)
    }

    fn geometry(
        out: &mut impl Write,
        d: &GrassDesign,
        layers: &Levels,
        skeleton: &GrassSkeleton,
    ) -> Result<()> {
        let side = d.stand.side as usize;
        out.write_all(&(skeleton.axes.len() as u32).to_le_bytes())?;
        for a in &skeleton.axes {
            a.write(out)?;
        }
        for (l, div) in DIVISIONS.into_iter().enumerate() {
            let width = side * div;
            let mut cells: Vec<Mesh> = (0..width * width).map(|_| Mesh::default()).collect();
            let index = |[x, z]: [f32; 2]| {
                let cell = |x: f32| {
                    ((x * div as f32 + width as f32 * 0.5).floor() as usize).min(width - 1)
                };
                cell(x) + cell(z) * width
            };
            if l < 3 {
                let mut strips = vec![Vec::new(); width * width];
                for (i, axis) in skeleton.axes.iter().enumerate() {
                    if let Some((a, grid)) = lod::strip(axis, l, d.lod[l]) {
                        strips[index([a.origin.x(), a.origin.z()])].push(lod::package::Strip {
                            axis: i as u32,
                            width: a.width,
                            grid,
                        });
                    }
                }
                for cell in strips {
                    out.write_all(&(cell.len() as u32).to_le_bytes())?;
                    for strip in cell {
                        strip.write(out)?;
                    }
                }
                continue;
            } else {
                // Each projected quad belongs to the metre containing its base.
                for part in &layers.layers[l].cells {
                    for (j, q) in part.mesh.vertices.as_chunks::<4>().0.iter().enumerate() {
                        let p = (q[0].position + q[2].position) * 0.5;
                        let cell = &mut cells[index([p.x(), p.z()])];
                        let base = cell.vertices.len() as u32;
                        cell.vertices.extend_from_slice(q);
                        cell.indices.extend(
                            part.mesh.indices[6 * j..6 * j + 6]
                                .iter()
                                .map(|&i| base + (i - 4 * j as u32)),
                        );
                    }
                }
            }
            for (idx, cell) in cells.iter().enumerate() {
                let offset = |v: usize| (v as f32 + 0.5) / div as f32 - side as f32 * 0.5;
                let center = Vec3::new(offset(idx % width), 0., offset(idx / width));
                for n in [cell.vertices.len(), cell.indices.len()] {
                    out.write_all(&(n as u32).to_le_bytes())?;
                }
                for v in &cell.vertices {
                    for f in (v.position - center)
                        .to_array()
                        .into_iter()
                        .chain(v.normal.to_array())
                        .chain(v.tangent)
                        .chain(v.uv)
                    {
                        out.write_all(&f.to_le_bytes())?;
                    }
                }
                for i in &cell.indices {
                    out.write_all(&i.to_le_bytes())?;
                }
            }
        }
        Ok(())
    }
    pub fn stand(&self, folder: &Path) -> Result<()> {
        let mut out = BufWriter::new(fs::File::create(folder.join("stand.grass"))?);
        self.write_stand(&mut out, folder)?;
        out.flush()?;
        Ok(())
    }
}
