use super::*;
use crate::terrain::{TerrainBlock, TerrainRing, TerrainSurround};

/// Static structures share one draw and the existing opaque rough surface.
/// Each solid has a constant UV at the centre of its own palette texel.
pub(in crate::landscape::render) fn structures(blocks: &[TerrainBlock]) -> Result<MeshData> {
    let mut mesh = Buffer {
        vertices: Vec::with_capacity(blocks.len() * 24),
        indices: Vec::with_capacity(blocks.len() * 36),
    };
    for (index, block) in blocks.iter().enumerate() {
        let corners = block.corners();
        let uv = [(index as f32 + 0.5) / blocks.len() as f32, 0.5];
        for face in TerrainBlock::FACES {
            let [a, b, c, d] = face.map(|i| corners[i]);
            let normal = (b - a).cross(c - a).normalize_or_zero();
            let offset = mesh.vertices.len() as u32;
            for v in [a, b, c, d] {
                mesh.add(v, normal, uv)?;
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|v| offset + v));
        }
    }
    mesh.caster()
}

/// Standalone probes see the same closed faces on creation and repaint.
pub(super) fn occluders(rays: &mut Rays, blocks: &[TerrainBlock]) {
    for block in blocks {
        let corners = block.corners();
        let rgb = std::array::from_fn(|k| {
            let v = f32::from(block.tint[k]) / 255.;
            (if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }) * [0.65, 0.69, 0.78][k]
        });
        for face in TerrainBlock::FACES {
            let [a, b, c, d] = face.map(|i| corners[i]);
            rays.push([a, b, c], rgb);
            rays.push([a, c, d], rgb);
        }
    }
}

/// Connect the boundary of the bed to full, nested elevation rings.
/// This surface is outside the simulation area and never casts into VSM.
pub(in crate::landscape::render) fn surround(
    ground: &crate::landscape::TerrainRuntime,
    hills: &TerrainSurround,
) -> Result<MeshData> {
    const N: usize = TerrainRing::SAMPLES;
    let grid = ground.detail.base().grid();
    let count = hills.rings.len();
    let mut p = Vec::with_capacity(N * (count + 1));
    for i in 0..N {
        let [x, z] = TerrainRing::xz(grid, 0, i);
        let y = ground.detail.height([x, z]).ok_or("missing terrain edge")?;
        p.push(Vec3::new(x, y, z));
    }
    for row in &hills.rings {
        for (i, &y) in row.heights_m.iter().enumerate() {
            let [x, z] = TerrainRing::xz(grid, row.offset_m, i);
            p.push(Vec3::new(x, f32::from(y), z));
        }
    }
    let mut data = Buffer {
        vertices: Vec::with_capacity(p.len()),
        indices: Vec::with_capacity(6 * N * count),
    };
    for j in 0..=count {
        for i in 0..N {
            let a = j * N + i;
            let b = j * N + (i + 1) % N;
            let across = p[b] - p[j * N + (i + N - 1) % N];
            let outward = p[(j + 1).min(count) * N + i] - p[j.saturating_sub(1) * N + i];
            let [x, y, z] = p[a].to_array();
            let uv = [(x + y * 0.31) / 780., (y * 0.52 - z) / 780.];
            data.add(p[a], across.cross(outward).normalize_or_zero(), uv)?;
            if j < count {
                data.indices
                    .extend([a, b, a + N, a + N, b, b + N].map(|v| v as u32));
            }
        }
    }
    Ok(MeshData::surface(&data.vertices, &data.indices)?)
}
