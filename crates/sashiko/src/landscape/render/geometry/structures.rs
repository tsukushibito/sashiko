use super::*;
use crate::terrain::{BlockFinish, TerrainBlock, TerrainRing, TerrainSurround};
use textures::joinery::Cut;

mod courses;
#[cfg(test)]
mod tests;
mod timber;

type Quad = [[f32; 2]; 4];

struct Member {
    base: Vec3,
    x: Vec3,
    z: Vec3,
    size: [f32; 3],
    cut: Cut,
}

impl Member {
    fn new(b: &TerrainBlock, cut: Cut) -> Self {
        let (s, c) = b.yaw.sin_cos();
        Self {
            base: b.base.into(),
            x: Vec3::new(c, 0., s),
            z: Vec3::new(-s, 0., c),
            size: b.size,
            cut,
        }
    }
    fn variation(&self, i: u32) -> f32 {
        2. * unit(self.cut.seed ^ i) - 1.
    }
}

fn uv_at([[s, t], _, [s1, t1], _]: Quad, u: f32, v: f32) -> [f32; 2] {
    [s + (s1 - s) * u, t + (t1 - t) * v]
}

fn vertex(mesh: &mut Buffer, p: Vec3, n: Vec3, grain: Vec3, uv: [f32; 2]) -> Result<()> {
    let normal = n.normalize_or_zero();
    let t = (grain - normal * normal.dot(grain)).normalize_or_zero();
    mesh.vertices.push(PbrVertex::new(
        p.to_array(),
        normal.to_array(),
        [t.x(), t.y(), t.z(), 1.],
        uv,
    )?);
    Ok(())
}

fn cap(
    mesh: &mut Buffer,
    rim: &[Vec3],
    centre: Vec3,
    normal: Vec3,
    axes: [Vec3; 2],
    uv: Quad,
) -> Result<()> {
    let start = mesh.vertices.len() as u32;
    let [x, y] = axes;
    vertex(mesh, centre, normal, x, uv_at(uv, 0.5, 0.5))?;
    let project = |d: Vec3, a: Vec3| (0.5 + 0.49 * d.dot(a) / a.dot(a)).clamp(0., 1.);
    let flip = x.cross(y).dot(normal) < 0.;
    for (i, p) in rim.iter().enumerate() {
        let d = *p - centre;
        let v = project(d, y);
        vertex(
            mesh,
            *p,
            normal,
            x,
            uv_at(uv, project(d, x), if flip { 1. - v } else { v }),
        )?;
        let j = (i + 1) % rim.len();
        let a = start + 1 + i as u32;
        let b = start + 1 + j as u32;
        if d.cross(rim[j] - centre).dot(normal) > 0. {
            mesh.indices.extend([start, a, b]);
        } else {
            mesh.indices.extend([start, b, a]);
        }
    }
    Ok(())
}

/// One immutable surface and one draw, including the grain-aligned
/// bevels and bindings. Only the nominal solid enters the motor.
pub(in crate::landscape::render) fn structures(
    blocks: &[TerrainBlock],
    source: &textures::MaterialSource<'_>,
) -> Result<MeshData> {
    let kit = source.timber(blocks)?;
    build(blocks, kit.as_ref())?.caster()
}

fn build(
    blocks: &[TerrainBlock],
    kit: Option<&crate::asset::terrain::timber::Kit>,
) -> Result<Buffer> {
    let [mut vertices, mut indices] = kit.map_or([0; 2], |k| k.assembly_size());
    for b in blocks {
        let (v, i) = match b.finish {
            BlockFinish::Plain => (24, 36),
            BlockFinish::Timber | BlockFinish::Masonry => (96, 324),
            BlockFinish::Fieldstone => courses::CAPACITY,
            _ => continue,
        };
        vertices += v;
        indices += i;
    }
    let mut mesh = Buffer {
        vertices: Vec::with_capacity(vertices),
        indices: Vec::with_capacity(indices),
    };
    for (block, cut) in blocks.iter().zip(textures::joinery::cuts(blocks)) {
        let uv = cut.face;
        let corners = block.corners();
        let solid = block.top == [block.size[0], block.size[2]];
        let bevel = match block.finish {
            BlockFinish::Plain => 0.,
            BlockFinish::Timber => 0.006,
            BlockFinish::Masonry => 0.036,
            BlockFinish::Fieldstone => {
                courses::stone(&mut mesh, &Member::new(block, cut), block.top)?;
                continue;
            }
            finish => {
                let id = finish.timber_profile().ok_or("missing timber profile")?;
                let profile = kit
                    .and_then(|k| k.profile(id))
                    .ok_or("missing timber kit entry")?;
                timber::append(&mut mesh, &Member::new(block, cut), profile)?;
                continue;
            }
        };
        let radius = (block.size.iter().copied().fold(1., f32::min) * 0.085).min(bevel);
        for face in TerrainBlock::FACES {
            let [a, b, c, d] = face.map(|i| corners[i]);
            if solid && radius > 0. {
                bevel_face(&mut mesh, [a, b, c, d], uv, radius)?;
                continue;
            }
            let normal = (b - a).cross(c - a).normalize_or_zero();
            let offset = mesh.vertices.len() as u32;
            let mut coords = uv;
            if (b - a).length() < (d - a).length() {
                coords.swap(1, 3);
            }
            for (v, st) in [a, b, c, d].into_iter().zip(coords) {
                mesh.add(v, normal, st)?;
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|v| offset + v));
        }
    }
    Ok(mesh)
}

/// Round the edges of the sawn boards and the stone courses. Project the
/// perimeter onto a rounded box, keeping the broad face and the surveyed
/// walking height unchanged. The neighbouring faces meet on the bisector.
fn bevel_face(mesh: &mut Buffer, corners: [Vec3; 4], uv: [[f32; 2]; 4], radius: f32) -> Result<()> {
    let [a, b, _, d] = corners;
    let [w, h] = [(b - a).length(), (d - a).length()];
    let (u, v) = ((b - a) / w, (d - a) / h);
    let n = u.cross(v).normalize_or_zero();
    let (grain, sign) = if w > h { (u, 1.) } else { (v, -1.) };
    let [[s0, t0], _, [s1, t1], _] = uv;
    let offset = mesh.vertices.len() as u32;
    let cuts = |span| {
        [
            (radius, -1.),
            (radius, 0.),
            (span - radius, 0.),
            (span - radius, 1.),
        ]
    };
    for (y, j) in cuts(h) {
        for (x, i) in cuts(w) {
            let normal = (n + u * i + v * j).normalize_or_zero();
            let pos = a + u * x + v * y + (normal - n) * radius;
            let t = (grain - normal * normal.dot(grain)).normalize_or_zero();
            let (s, b) = ((x + i * radius) / w, (y + j * radius) / h);
            let (s, b) = if w > h { (s, b) } else { (b, s) };
            mesh.vertices.push(PbrVertex::new(
                pos.to_array(),
                normal.to_array(),
                [t.x(), t.y(), t.z(), sign],
                [s0 + (s1 - s0) * s, t0 + (t1 - t0) * b],
            )?);
        }
    }
    for row in 0..3 {
        for col in 0..3 {
            let start = offset + row * 4 + col;
            mesh.indices.extend([0, 1, 5, 0, 5, 4].map(|i| start + i));
        }
    }
    Ok(())
}

/// Standalone probes see the same closed faces on creation and repaint.
pub(super) fn occluders(rays: &mut Rays, blocks: &[TerrainBlock]) {
    for block in blocks {
        let corners = block.corners();
        let rgb = std::array::from_fn(|k| {
            textures::joinery::diffuse(block.tint[k]) * [0.65, 0.69, 0.78][k]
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
