//! Light-space handoff. Both proxies are real casters, independent of
//! the camera's visibility, LOD overrides, and pixel dither.
use super::*;
use crate::vegetation::{
    Mesh,
    grass::{
        blade::{Axis, Part as Organ},
        package::Strip,
    },
};

// One representative per 12.5 cm (fine) or 25 cm (broad) square and growth direction.
// Accumulate blade area, not plant count. A long, broad silhouette
// contributes more to the envelope than short blades under the canopy.
#[derive(Clone, Copy, Default)]
struct Tuft {
    leaf: Option<Strip>,
    max_area: f32,
    area: f32,
}

const DIRECTIONS: usize = 8;
const PATCHES: usize = 4 * 4;
fn patch(p: Vec3) -> usize {
    let index = |v: f32| (((v + 0.5) * 4.) as usize).min(3);
    index(p.x()) + 4 * index(p.z())
}

fn envelope(mesh: &mut Mesh, strips: &[Strip], axes: &[Axis], center: Vec3, fine: bool) {
    let scale = if fine { 2. } else { 1. };
    let dense = strips.len() >= if fine { 152 } else { 128 };
    let mut leaves = [Tuft::default(); PATCHES * DIRECTIONS];
    let mut heads = [None; PATCHES];
    for &s in strips {
        let axis = &axes[s.axis as usize];
        let [p, q, r] = axis.curve;
        let at = patch((axis.origin - center) * scale);
        if axis.part == Organ::Culm {
            let best: &mut Option<(f32, u64)> = &mut heads[at];
            if best.is_none_or(|(height, _)| height < r.y()) {
                *best = Some((r.y(), axis.plant));
            }
        }
        // Retire the low canopy with the fine proxy, leaving its local
        // occlusion in the projected ground cover.
        if axis.part != Organ::Leaf || (!fine && q.y().max(r.y()) < 0.12) {
            continue;
        }
        let delta = r - p;
        // Long overlapping blades need only four azimuths in a dense
        // cell. Keep the extra division where gaps are still visible.
        let diagonal = !dense;
        let dir = usize::from(delta.x() < 0.)
            + 2 * usize::from(delta.z() < 0.)
            + 4 * usize::from(diagonal && delta.x().abs() > delta.z().abs());
        let tuft = &mut leaves[at * DIRECTIONS + dir];
        let length = (q - p).length() + (r - q).length();
        let area = length * s.width;
        tuft.area += area;
        if area > tuft.max_area {
            tuft.leaf = Some(s);
            tuft.max_area = area;
        }
    }
    for tuft in leaves {
        let Some(s) = tuft.leaf else {
            continue;
        };
        let mut axis = axes[s.axis as usize];
        // Overlapping silhouettes do not add linearly. Preserve the
        // selected leaf's height, curvature and cutout. Bound widening.
        let overlap = tuft.area / tuft.max_area;
        let cap = if fine {
            if dense { 1.34 } else { 1.18 }
        } else {
            1.49
        };
        axis.width = s.width * overlap.sqrt().min(cap);
        let segments = if fine {
            s.grid.0.min(
                if dense && overlap > 1.55 && tuft.max_area < s.width * 0.77 {
                    2
                } else {
                    3
                },
            )
        } else if tuft.max_area > s.width * 0.45 {
            if dense {
                if tuft.max_area < s.width * 0.78 { 2 } else { 3 }
            } else {
                4
            }
        } else {
            2
        };
        axis.emit(mesh, (segments, 1));
    }
    for s in strips {
        let mut axis = axes[s.axis as usize];
        if !matches!(axis.part, Organ::Culm | Organ::Silk) {
            continue;
        }
        if heads[patch((axis.origin - center) * scale)]
            .is_some_and(|(_, plant)| plant == axis.plant)
        {
            axis.width = s.width;
            axis.emit(
                mesh,
                if axis.part == Organ::Culm {
                    (1, 2)
                } else {
                    (1, 1)
                },
            );
        }
    }
}

const NEAR: f32 = 2.5;
const CROSS: i32 = 5;
const THIN: f32 = 7.;
const END: i32 = 11;
// Round the eye to the nearest metre boundary. Its displacement is at
// most half a cell, so the closest possible centre in row k or -1-k
// is k metres away. Include both sides; height can only reduce the set.
const ROWS: usize = 2 * END as usize;
const fn half_widths(radius: i32) -> [i32; ROWS] {
    let mut rows = [0; ROWS];
    let mut z = 0;
    while z < radius {
        let mut x = 0;
        while x * x + z * z < radius * radius {
            x += 1;
        }
        rows[(END + z) as usize] = x;
        rows[(END - 1 - z) as usize] = x;
        z += 1;
    }
    rows
}
const FINE: [i32; ROWS] = half_widths(CROSS);
const BROAD: [i32; ROWS] = half_widths(END);
pub(super) const LIMIT: usize = {
    let (mut row, mut count) = (0, 0);
    while row < ROWS {
        count += 2 * (4 * FINE[row] + BROAD[row]);
        row += 1;
    }
    count as usize
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Weights {
    fine: u8,
    broad: u8,
}

fn weights(distance: f32) -> Weights {
    let keep = |lo: f32, hi: f32| {
        let t: f32 = ((distance - lo) / (hi - lo)).clamp(0., 1.);
        (255. * (1. - t * t * (3. - 2. * t))).round() as u8
    };
    let fine = keep(NEAR, CROSS as f32);
    Weights {
        fine,
        broad: (255 - fine).min(keep(THIN, END as f32)),
    }
}

pub(super) struct Casters {
    fine: Vec<Option<Part>>,
    broad: Vec<Option<Part>>,
}

impl Casters {
    pub(super) fn parts(&self) -> impl Iterator<Item = &Part> {
        self.fine.iter().chain(&self.broad).flatten()
    }

    pub(super) fn build(
        proto: &Prototype<'_>,
        material: MaterialHandle,
        meshes: &mut Meshes,
        handles: &mut Vec<MeshHandle>,
    ) -> Result<Self> {
        let mut build = |level: usize| -> Result<Vec<Option<Part>>> {
            let n = DIVISIONS[level];
            let width = proto.profile.side * n;
            let off = |i: usize| (i as f32 + 0.5) / n as f32 - proto.profile.side as f32 * 0.5;
            let mut casters = Vec::with_capacity(width * width);
            for (id, cell) in proto.lod[level].iter().enumerate() {
                if cell.strips.is_empty() {
                    casters.push(None);
                    continue;
                }
                let center = Vec3::new(off(id % width), 0., off(id / width));
                let mut mesh = crate::vegetation::Mesh::default();
                if level == 2 && cell.strips.len() < 96 {
                    for strip in &cell.strips {
                        let mut axis = proto.axes[strip.axis as usize];
                        axis.width = strip.width;
                        axis.emit(&mut mesh, strip.grid);
                    }
                } else {
                    envelope(&mut mesh, &cell.strips, &proto.axes, center, level == 2);
                    if mesh.indices.is_empty() {
                        casters.push(None);
                        continue;
                    }
                }
                let mut vertices = Vec::with_capacity(mesh.vertices.len());
                for v in mesh.vertices {
                    vertices.push(PbrVertex::new(
                        (v.position - center).to_array(),
                        v.normal.to_array(),
                        v.tangent,
                        v.uv,
                    )?);
                }
                let h = meshes.create(MeshData::surface_with_shadow_meshlets(
                    &vertices,
                    &mesh.indices,
                    sashiko_renderer_pbr::mesh::ShadowPartition::Ground,
                )?)?;
                handles.push(h);
                let mut object = RenderObject::new(h, material);
                object.casts_shadow = true;
                object.camera_visible = false;
                casters.push(Some(Part {
                    object,
                    triangles: mesh.indices.len() / 3,
                    bounds: meshes.source_bounds(h)?,
                }));
            }
            Ok(casters)
        };
        Ok(Self {
            fine: build(2)?,
            broad: build(3)?,
        })
    }
}

impl Grass {
    pub(super) fn cast(
        &mut self,
        field: &Field,
        ground: &Ground,
        camera: geometry::Camera,
        env: &Snapshot,
        seconds: f32,
    ) -> Result<()> {
        // Include contributors behind the camera. The sun may project their
        // shadow onto a visible path, rock or leaf.
        let eye = camera.eye;
        let x0 = (eye.x() - field.origin[0]).round() as i32;
        let z0 = (eye.z() - field.origin[1]).round() as i32;
        let [nx, nz] = field.dim;
        if x0 < -END || z0 < -END || x0 > nx as i32 + END || z0 > nz as i32 + END {
            return Ok(());
        }
        for (row, reach) in BROAD.into_iter().enumerate() {
            let z = z0 - END + row as i32;
            if !(0..nz as i32).contains(&z) {
                continue;
            }
            let near = x0 - FINE[row]..x0 + FINE[row];
            for x in (x0 - reach).max(0)..(x0 + reach).min(nx as i32) {
                let cell = &field.cells[z as usize * nx + x as usize];
                let distance = (cell.center - eye).length();
                if distance >= END as f32 {
                    continue;
                }
                let w = weights(distance);
                let [dx, dz] = cell.gradient;
                let (cos, sin) = [(1., 0.), (0., 1.), (-1., 0.), (0., -1.)][cell.turn];
                let flow = env.wind.bend(cell.center).to_array();
                let mut add = |site: field::Site, j: usize, broad: bool| -> Result<()> {
                    if site.fill == 0 {
                        return Ok(());
                    }
                    let source = &self.stands[site.kind as usize];
                    let (n, parts) = if broad {
                        (1, &source.casters.broad)
                    } else {
                        (2, &source.casters.fine)
                    };
                    let width = n * source.profile.side;
                    let [u, v] = field::rotate(
                        x as usize * n + j % n,
                        z as usize * n + j / n,
                        width,
                        cell.turn,
                    );
                    let Some(part) = parts[v * width + u] else {
                        return Ok(());
                    };
                    let (anchor, h, threshold) = if broad {
                        (cell.center, cell.center.y(), 255 - w.broad)
                    } else {
                        let p = cell.center
                            + Vec3::new(
                                (j % 2) as f32 * 0.5 - 0.25,
                                0.,
                                (j / 2) as f32 * 0.5 - 0.25,
                            );
                        let Some(hit) = ground.detail.hit([p.x(), p.z()]) else {
                            return Ok(());
                        };
                        (p, hit.ground.elevation, w.fine)
                    };
                    let bend = render::bend(cell.center, source.profile.flex, flow, seconds);
                    let contact = self
                        .motion
                        .bend([anchor.x(), anchor.z()], usize::from(site.kind != 1));
                    let down = 0.76 * (contact[0] * contact[0] + contact[1] * contact[1]).min(1.);
                    let bend = [
                        bend[0] * (1. - down) + contact[0],
                        bend[1] * (1. - down) + contact[1],
                    ];
                    let scale = 0.42 + 0.58 * site.fill as f32 / 255.;
                    let mut shade = part.object;
                    if down == 0. && distance >= NEAR {
                        shade.surface.shadow_update =
                            sashiko_renderer_pbr::scene::ShadowUpdate::InterleaveFoliage;
                    }
                    shade.transform = Transform::new([
                        [cos * scale, bend[0], sin * scale, anchor.x()],
                        [
                            (dx * cos - dz * sin) * scale,
                            site.height as f32 / 150. * (1. - down),
                            (dx * sin + dz * cos) * scale,
                            h - 0.004,
                        ],
                        [-sin * scale, bend[1], cos * scale, anchor.z()],
                    ])?
                    .with_virtual_shadow_coverage(threshold, broad);
                    // Sweep the actual proxy bounds along the light. This
                    // includes the lean in wind and the current foot contact.
                    if let Some(b) = shade.transform.bounds(part.bounds) {
                        let center = Vec3::from(b.center());
                        let radius = (Vec3::from(b.max()) - Vec3::from(b.min())).length() * 0.5;
                        if !camera.casts(center, radius) {
                            return Ok(());
                        }
                    }
                    self.visible.push(shade);
                    self.shadow_triangles += part.triangles;
                    self.shadow_instances += 1;
                    Ok(())
                };
                if w.fine != 0 && near.contains(&x) {
                    for j in 0..4 {
                        add(field::Site::half(&cell.sites, j), j, false)?;
                    }
                }
                if w.broad != 0 {
                    add(field::Site::metre(&cell.sites), 0, true)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(x: f32, y: f32) -> Axis {
        Axis {
            curve: [
                Vec3::new(0., 0., 0.),
                Vec3::new(0.02, y * 0.7, 0.),
                Vec3::new(x, y, 0.),
            ],
            side: Vec3::new(0., 0., 1.),
            width: 0.012,
            fold: 0.,
            twist: 0.,
            part: Organ::Leaf,
            tile: 8,
            seed: 1,
            root: Vec3::new(0., 0., 0.),
            stiffness: 0.5,
            ambient: 0.5,
            plant: 2,
            origin: Vec3::new(0., 0., 0.),
            damage: 0.,
            collar: None,
        }
    }

    fn proxy(axes: &[Axis], fine: bool) -> Mesh {
        let mut mesh = Mesh::default();
        let strips = axes
            .iter()
            .enumerate()
            .map(|(i, a)| Strip {
                axis: i as u32,
                width: a.width,
                grid: (3, 1),
            })
            .collect::<Vec<_>>();
        envelope(&mut mesh, &strips, axes, Vec3::new(0., 0., 0.), fine);
        mesh
    }
    #[test]
    fn fine_shadows_keep_short_blades_and_separate_eighth_metre_cells() {
        let short = leaf(0.03, 0.08);
        let other = Axis {
            origin: Vec3::new(0.14, 0., 0.),
            ..short
        };
        let mut patch = vec![short; 96];
        assert_eq!(proxy(&patch, true).indices.len(), 18);
        patch.push(other);
        let fine = proxy(&patch, true);
        assert_eq!(fine.indices.len(), 36);
        assert!(proxy(&patch, false).indices.is_empty());
        assert_eq!(fine, proxy(&patch, true));
        let mut dense = vec![short; 152];
        assert_eq!(proxy(&dense, true).indices.len(), 12);
        dense.push(other);
        // The isolated blade in the adjacent cell keeps all three
        // segments. Only a second overlapping blade enables reduction.
        assert_eq!(proxy(&dense, true).indices.len(), 12 + 18);
        dense.push(other);
        assert_eq!(proxy(&dense, true).indices.len(), 12 + 12);
        let long = leaf(0.2, 0.75);
        let two = [
            long,
            Axis {
                origin: other.origin,
                ..long
            },
        ];
        assert_eq!(proxy(&two, true).indices.len(), 36);
        assert_eq!(proxy(&two, false).indices.len(), 24);
    }

    #[test]
    fn metre_proxy_preserves_gaps_directions_and_tall_silhouettes() {
        let make = |axes: &[Axis]| proxy(axes, false);
        assert!(make(&[leaf(0.03, 0.08)]).vertices.is_empty());
        let long = leaf(0.2, 0.75);
        let single = make(&[long]);
        let many = make(&[long; 100]);
        assert_eq!(many.indices.len(), 24);
        assert_eq!(make(&[leaf(0.12, 0.33)]).indices.len(), 12);
        let span = |m: &Mesh| (m.vertices[1].position - m.vertices[0].position).length();
        let gain = span(&many) / span(&single);
        assert!((1.48..1.50).contains(&gain));
        let far = Axis {
            origin: Vec3::new(-0.35, 0., 0.),
            ..long
        };
        let mixed = make(&[long, leaf(0.12, 0.33), leaf(-0.2, 0.5), far]);
        assert_eq!(mixed.indices.len(), 3 * 24);
        assert!(mixed.vertices.iter().any(|v| v.position.y() > 0.74));
        let culm = Axis {
            part: Organ::Culm,
            ..long
        };
        let plume = Axis {
            part: Organ::Silk,
            ..long
        };
        assert_eq!(make(&[culm, plume]).indices.len(), 18);
        assert!(make(&[plume]).vertices.is_empty());
    }

    #[test]
    fn row_bounds_keep_every_active_cell_even_at_half_metre_ties() {
        assert_eq!(LIMIT, 768);
        for z in -END - 1..=END {
            for x in -END - 1..=END {
                // Exact minimum distance to any eye in the rounding square.
                let delta = |i: i32| ((i as f32 + 0.5).abs() - 0.5).max(0.);
                let d = delta(x).hypot(delta(z));
                for (cells, radius) in [(&BROAD, END), (&FINE, CROSS)] {
                    if d < radius as f32 {
                        let reach = cells[(z + END) as usize];
                        assert!((-reach..reach).contains(&x));
                    }
                }
            }
        }
    }

    #[test]
    fn no_caster_cliff_and_no_double_coverage() {
        let mut prev = weights(0.);
        assert_eq!(
            prev,
            Weights {
                fine: 255,
                broad: 0
            }
        );
        for mm in 1..=12000 {
            let d = mm as f32 * 0.001;
            let w = weights(d);
            assert!(w.fine <= prev.fine && prev.fine - w.fine <= 1);
            assert!(w.broad.abs_diff(prev.broad) <= 1);
            if d <= THIN {
                assert_eq!(w.fine, 255 - w.broad);
            }
            if d >= CROSS as f32 {
                assert_eq!(w.fine, 0);
            }
            if d >= END as f32 {
                assert_eq!(w.broad, 0);
            }
            prev = w;
        }
        assert!(weights(4.5).fine > 0 && weights(4.5).broad > 0);
    }
}
