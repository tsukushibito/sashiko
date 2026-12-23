//! Partition at plate boundaries first, then index small connected triangle
//! runs locally. Every triangle, including underside and frayed rim, survives.
use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
struct Builder {
    groups: Vec<Mesh>,
    source: Vec<(usize, u32)>,
}

impl Builder {
    fn triangle(&mut self, part: usize, surface: &Mesh, face: [u32; 3]) {
        let keys = face.map(|i| (part, i));
        let extra = keys.iter().filter(|k| !self.source.contains(k)).count();
        if self.groups.last().is_none_or(|m| {
            m.indices.len() >= 3 * Bark::TRIANGLES || self.source.len() + extra > Bark::VERTICES
        }) {
            self.groups.push(Mesh::default());
            self.source.clear();
        }
        let mesh = self.groups.last_mut().unwrap();
        for key in keys {
            let index = self
                .source
                .iter()
                .position(|&v| v == key)
                .unwrap_or_else(|| {
                    let v = surface.vertices[key.1 as usize];
                    self.source.push(key);
                    mesh.vertices.push(v);
                    self.source.len() - 1
                });
            mesh.indices.push(index as u32);
        }
    }
}

pub(super) fn build(model: &Model) -> Result<Bark, Error> {
    let mut pages = BTreeMap::new();
    for (part, range) in &model.topology.plates {
        let mesh = &model.parts[*part].mesh;
        let indices = &mesh.indices[range.clone()];
        if let Some(&first) = indices.first() {
            let p = mesh.vertices[first as usize].position;
            // Vertical ordering keeps neighbouring runs contiguous as the
            // eye moves along the trunk. Never split a flake between runs.
            let cell = [p.y(), p.x(), p.z()].map(|v| (v / 0.23).floor() as i32);
            pages
                .entry(cell)
                .or_insert_with(Vec::new)
                .push((*part, indices));
        }
    }
    let mut bark = Bark::default();
    for items in pages.values() {
        let mut builder = Builder::default();
        for &(part, indices) in items {
            for &face in indices.as_chunks::<3>().0 {
                builder.triangle(part, &model.parts[part].mesh, face);
            }
        }
        bark.push_page(&builder.groups)?;
    }
    Ok(bark)
}
