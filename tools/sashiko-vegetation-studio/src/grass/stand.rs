use super::*;
use lod::package::{DIVISIONS, Profile};
use sashiko_vegetation_cook::Mesh;
use std::io::{BufWriter, Write};

pub fn profile(d: &GrassDesign) -> Profile {
    let side = d.stand.side as usize;
    let ratio = d.stand.ratio;
    Profile {
        side,
        flex: 1. - 0.84 * (d.plants[0].stiffness * (1. - ratio) + d.plants[1].stiffness * ratio),
        ends: std::array::from_fn(|l| lod::Knob::End.value(d.lod[l], l)),
        fade: std::array::from_fn(|l| lod::Knob::Fade.value(d.lod[l], l)),
    }
}
impl Reference {
    pub(super) fn write_stand(&self, out: &mut impl Write) -> Result<()> {
        let d = &self.design;
        let layers = self
            .levels
            .as_ref()
            .ok_or("choose a stand, not a single plant")?;
        let side = d.stand.side as usize;
        profile(d).write(out)?;
        out.write_all(layers.projected.footprint.as_flattened())?;
        for i in 0..3 {
            out.write_all(&self.maps.levels(i))?;
        }
        for i in 0..2 {
            out.write_all(&layers.projected.maps.levels(i))?;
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
                for p in lod::subdivide(d, &self.skeleton, l, div, || false)?.cells {
                    cells[index(p.center)] = p.mesh;
                }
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
        self.write_stand(&mut out)?;
        out.flush()?;
        Ok(())
    }
}
