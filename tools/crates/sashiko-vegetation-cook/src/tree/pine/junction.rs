//! Build a collar on both sides of each primary insertion, before growing
//! the outer scales. Work on the original sweeps so that the order of the
//! roots cannot push the trunk farther out with every overlapping root.
use super::*;
use wood::Ring;
#[cfg(test)]
mod tests;

struct Section {
    ring: Ring,
    axis: Vec3,
    u: Vec3,
    v: Vec3,
    arc: f32,
}

struct Skin<'a> {
    rows: &'a [Section],
    points: &'a [Vertex],
    stride: usize,
}

fn sections(path: &[Ring], points: &[Vertex], stride: usize) -> Vec<Section> {
    let mut arc = 0.;
    path.iter()
        .enumerate()
        .map(|(i, &ring)| {
            let radial = |k: usize| points[i * stride + k].position - ring.p;
            let u = radial(0).normalize_or_zero();
            let axis = u.cross(radial(stride / 4)).normalize_or_zero();
            let v = axis.cross(u);
            arc += (ring.p - path[i.saturating_sub(1)].p).length();
            Section {
                ring,
                axis,
                u,
                v,
                arc,
            }
        })
        .collect()
}

struct Contact {
    distance: f32,
    normal: Vec3,
    radius: f32,
    site: [f32; 2],
    tangent: Vec3,
}

impl Skin<'_> {
    // Intersect the ray at p's azimuth with the two bracketing sections.
    // Interpolate the actual fluted surface, including knots and taper.
    fn at(&self, p: Vec3) -> Option<Contact> {
        let along = |r: &Section| (p - r.ring.p).dot(r.axis);
        let i = self.rows.partition_point(|r| along(r) >= 0.);
        if i == 0 || i == self.rows.len() {
            return None;
        }
        let a = &self.rows[i - 1];
        let b = &self.rows[i];
        let t = along(a) / (along(a) - along(b));
        let sample = |r: &Section, row: usize| {
            let d = p - r.ring.p;
            let theta = d.dot(r.v).atan2(d.dot(r.u)).rem_euclid(TAU);
            let x = theta / TAU * (self.stride - 1) as f32;
            let k = row * self.stride + x as usize % (self.stride - 1);
            let (u, v) = (&self.points[k], &self.points[k + 1]);
            (
                blend(u.position, v.position, x.fract()),
                blend(u.normal, v.normal, x.fract()),
                theta / TAU,
            )
        };
        let (p0, n0, u0) = sample(a, i - 1);
        let (p1, n1, u1) = sample(b, i);
        let normal = blend(n0, n1, t).normalize_or_zero();
        Some(Contact {
            tangent: blend(a.axis, b.axis, t).cross(normal).normalize_or_zero(),
            distance: (p - blend(p0, p1, t)).dot(normal),
            normal,
            radius: a.ring.r + (b.ring.r - a.ring.r) * t,
            site: [
                u0 + t * ((u1 - u0 + 0.5).rem_euclid(1.) - 0.5),
                a.arc + t * (b.arc - a.arc),
            ],
        })
    }
}

#[derive(Default, Clone, Copy)]
struct Fillet {
    shift: Vec3,
    weight: f32,
    normal: Vec3,
}

impl Fillet {
    fn meet(&mut self, v: &Vertex, hit: Contact, r: f32) {
        let width = (r * 0.86).clamp(0.012, 0.16);
        let t = hit.distance / width;
        if t.abs() >= 1. {
            return;
        }
        let facing = v.normal.dot(hit.normal);
        // Reduce the offset in very narrow crotches. Continue the slope
        // briefly under the skin to keep buried triangles below the join.
        let amount = ((facing + 1.) * 5.).clamp(0., 1.);
        let weight = amount * (1. - t.abs());
        if weight > self.weight {
            let sum = v.normal + hit.normal;
            let lift = 0.25 * width * weight * (1. - t.abs()) * (1. - 4. * t.min(0.));
            self.shift = sum * (lift / (1. + facing).max(1.12));
            self.weight = weight;
            self.normal =
                blend(v.normal, hit.normal, 0.5 * weight * (2. - weight)).normalize_or_zero();
        }
    }
    fn apply(self, v: &mut Vertex) {
        if self.weight > 0. {
            let [x, y, z, sign] = v.tangent;
            *v = vertex(
                v.position + self.shift,
                self.normal,
                Vec3::new(x, y, z),
                v.uv,
                sign,
            );
        }
    }
}

// In a tight crook or a cluster of crossing roots, the two local planes
// can change faster than the sampling pitch. Back off only the offending
// triangles. The zero-offset sweep is the exact fallback. Use the same
// vertex for both sides of the longitude seam throughout the solve.
fn round(points: &mut [Vertex], patches: &[Fillet], stride: usize) {
    let oriented = |[a, b, c]: [Vertex; 3]| {
        (b.position - a.position)
            .cross(c.position - a.position)
            .dot(a.normal + b.normal + c.normal)
    };
    let source = points.to_vec();
    for (v, patch) in points.iter_mut().zip(patches) {
        patch.apply(v);
    }
    let mut changed = true;
    while changed {
        changed = false;
        for row in (0..points.len() - stride).step_by(stride) {
            for i in 0..stride - 1 {
                let a = row + i;
                let b = row + (i + 1) % (stride - 1);
                if [a, b, a + stride, b + stride]
                    .iter()
                    .all(|&k| patches[k].weight == 0.)
                {
                    continue;
                }
                for tri in [[a, b, a + stride], [a + stride, b, b + stride]] {
                    let before = oriented(tri.map(|k| source[k]));
                    if before > 0. && oriented(tri.map(|k| points[k])) < 0.08 * before {
                        for k in tri {
                            let v = &mut points[k];
                            let old = source[k];
                            let d = v.position - old.position;
                            let [x, y, z, sign] = old.tangent;
                            if d.dot(d) < 1e-8 {
                                *v = old;
                            } else {
                                *v = vertex(
                                    old.position + d * 0.5,
                                    v.normal,
                                    Vec3::new(x, y, z),
                                    old.uv,
                                    sign,
                                );
                            }
                        }
                        changed = true;
                    }
                }
            }
        }
    }
    for row in points.chunks_exact_mut(stride) {
        let u = row[stride - 1].uv[0];
        row[stride - 1] = row[0];
        row[stride - 1].uv[0] = u;
    }
}

// Where buttresses overlap, the nearest growing root can change within
// a single quad. Relax the displacement around the circumference and
// along the stem before sampling the thin scales on top.
fn relax(patches: &mut [Fillet], stride: usize) {
    let sides = stride - 1;
    let mut current: Vec<_> = patches.iter().map(|p| p.shift).collect();
    // Ten short diffusion steps span about two ring spacings.
    for _ in 0..10 {
        for row in (stride..patches.len() - stride).step_by(stride) {
            for x in 0..sides {
                let i = row + x;
                if patches[i].weight == 0. {
                    continue;
                }
                let a = current[row + (x + sides - 1) % sides] + current[row + (x + 1) % sides];
                let b = current[i - stride] + current[i + stride];
                patches[i].shift = (current[i] * 4. + a + b) * 0.125;
            }
        }
        for (next, patch) in current.iter_mut().zip(&*patches) {
            *next = patch.shift;
        }
    }
}

fn refined_path(path: &[Ring]) -> Vec<Ring> {
    // Refine only the collar. The original curve still defines the
    // positions of shoots, secondary limbs and fine roots.
    let mut rings = Vec::with_capacity(path.len() + 96);
    let mut arc = 0.;
    for pair in path.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = (b.p - a.p).length();
        let steps = if arc < 1.1 {
            ((length / 0.013).ceil() as usize).clamp(1, 8)
        } else {
            1
        };
        for j in 0..steps {
            let t = j as f32 / steps as f32;
            rings.push(Ring::new(blend(a.p, b.p, t), a.r + (b.r - a.r) * t));
        }
        arc += length;
    }
    rings.push(*path.last().unwrap());
    rings
}

// Keep an integral number of wraps through a taper, with the colour
// transition anchored where this shaft first leaves the parent stem.
fn map_shaft(
    stem: &Skin<'_>,
    kind: Surface,
    path: &[Ring],
    rows: &[Section],
    points: &mut [Vertex],
    stride: usize,
) -> f32 {
    let sides = stride - 1;
    let origin = rows[0].ring.p;
    let base = rows
        .iter()
        .position(|s| stem.at(s.ring.p).is_some_and(|hit| hit.distance >= 0.))
        .unwrap_or(rows.len() - 1);
    let exit = rows[base].arc;
    let repeats = wood::map_grain(kind, points, stride, path, Some(base));
    let row = stem
        .rows
        .partition_point(|r| r.ring.p.y() < origin.y())
        .min(stem.rows.len() - 1);
    let flow = stem.rows[row].axis * if kind == Surface::Root { -1. } else { 1. };
    for (row, ring) in rows.iter().zip(points.chunks_exact_mut(stride)) {
        let start = ring[0].uv[0];
        // Bend the fibres towards the stem near the collar. The
        // azimuth perturbation is a sinusoid of amplitude < 1 radian,
        // so the chart cannot fold or open at the longitudinal seam.
        let turn = (0.50 + (exit - row.arc) / (1.65 * row.ring.r)).clamp(0., 1.);
        let bend = 0.94 * turn * turn * (3. - 2. * turn) / TAU;
        for (i, p) in ring.iter_mut().enumerate() {
            let f = i as f32 / sides as f32;
            let (sn, cs) = (f.fract() * TAU).sin_cos();
            let du = row.v * cs - row.u * sn;
            let u = f + bend * flow.dot(du);
            p.uv[0] = start + repeats * u;
        }
    }
    exit
}

pub(super) struct Collars {
    rows: Vec<Section>,
    points: Vec<Vertex>,
    patches: Vec<Fillet>,
    roots: Vec<(periderm::Bed, u64)>,
    stride: usize,
}

impl Collars {
    pub fn new(model: &Model, path: &[Ring], sides: usize) -> Self {
        let stride = sides + 1;
        let mut points = Vec::with_capacity(path.len() * stride);
        for part in model.parts.iter().filter(|p| p.surface == Surface::Bole) {
            // Adjacent chunks share a row. The last chunk also has a cap.
            let skip = if points.is_empty() { 0 } else { stride };
            let vertices = &part.mesh.vertices[skip..];
            points.extend_from_slice(
                &vertices[..vertices.len().min(path.len() * stride - points.len())],
            );
        }
        // The derivative of a narrow split can point through a sampled
        // triangle on the inside of a sharp bend. Fit the undisplaced
        // normals before the collar solve uses them as its fallback.
        let end = points.len() - stride;
        if periderm::limit_folds(&mut points, || {
            (0..end).step_by(stride).flat_map(|row| {
                (0..sides).flat_map(move |i| {
                    let a = row + i;
                    let b = row + (i + 1) % sides;
                    [[a, b, a + stride], [a + stride, b, b + stride]]
                })
            })
        }) {
            for ring in points.chunks_exact_mut(stride) {
                ring[sides].normal = ring[0].normal;
            }
            periderm::refit_tangents(&mut points);
        }
        let rows = sections(path, &points, stride);
        let patches = vec![Fillet::default(); points.len()];
        Self {
            rows,
            points,
            patches,
            stride,
            roots: Vec::new(),
        }
    }

    pub fn attach(
        &mut self,
        model: &mut Model,
        kind: Surface,
        path: &[Ring],
        sides: usize,
        id: u64,
    ) {
        let refined;
        let path = if kind == Surface::Limb {
            refined = refined_path(path);
            &refined[..]
        } else {
            path
        };
        let stride = sides + 1;
        let slot = model.topology.chart.as_ref().map(|c| c.roots.len());
        let points = wood::sweep(model, kind, path, sides, id);
        let rows = sections(path, points, stride);
        let stem = Skin {
            rows: &self.rows,
            points: &self.points,
            stride: self.stride,
        };
        fillet(&stem, &mut self.patches, &rows, points, stride);
        let exit = map_shaft(&stem, kind, path, &rows, points, stride);
        if kind != Surface::Root {
            return;
        }
        if exit < rows.last().unwrap().arc {
            let mut bed = periderm::Bed::root(exit, slot);
            for (row, ring) in rows.iter().zip(points.chunks_exact(stride)) {
                bed.add(row.arc, row.ring, &ring[..sides]);
            }
            self.roots.push((bed, id));
        }
        if let Some(slot) = slot {
            let chart = game::RootChart::fit(
                slot,
                rows.iter().map(|r| r.arc).collect(),
                stride,
                points,
                |p| {
                    let Some(hit) = stem.at(p.position) else {
                        return ([0., 0., 1.], [1., 0.]);
                    };
                    let [x, y, z, _] = p.tangent;
                    let tangent = Vec3::new(x, y, z);
                    let turn = [
                        tangent.dot(hit.tangent),
                        tangent.dot(hit.normal.cross(hit.tangent)),
                    ];
                    ([hit.site[0], hit.site[1], hit.distance], turn)
                },
            );
            model.topology.chart.as_mut().unwrap().roots.push(chart);
        }
    }

    pub fn finish(
        mut self,
        model: &mut Model,
        id: u64,
        check: &impl Fn() -> Result<(), Error>,
    ) -> Result<(), Error> {
        let last = self.patches.len() - self.stride;
        self.patches[last..].fill(Fillet::default());
        // Keep the crown and its scars outside this filter.
        let flare = self.rows.partition_point(|row| row.ring.p.y() < 1.35);
        relax(&mut self.patches[..flare * self.stride], self.stride);
        round(&mut self.points, &self.patches, self.stride);
        let mut bed = periderm::Bed::default();
        if let Some(chart) = &mut model.topology.chart {
            chart.begin(
                &self.points[..self.stride],
                self.rows
                    .iter()
                    .zip(self.points.chunks_exact(self.stride))
                    .map(|(row, ring)| [row.arc, ring[0].uv[1]]),
            );
        }
        for ((row, points), patches) in self
            .rows
            .iter()
            .zip(self.points.chunks_exact(self.stride))
            .zip(self.patches.chunks_exact(self.stride))
        {
            bed.add(row.arc, row.ring, &points[..self.stride - 1]);
            // The fillet knows the actual outline of each insertion,
            // including oblique forks. Carry it into the bark coordinates.
            bed.collar(patches[..self.stride - 1].iter().map(|p| p.weight));
        }
        let mut start = 0;
        for part in model
            .parts
            .iter_mut()
            .filter(|p| p.surface == Surface::Bole)
        {
            let dst = &mut part.mesh.vertices;
            let count = dst.len().min(self.points.len() - start);
            dst[..count].copy_from_slice(&self.points[start..start + count]);
            start += count - self.stride;
        }
        bed.grow(model, id, check)?;
        for (bed, id) in self.roots {
            bed.grow(model, id, check)?;
        }
        Ok(())
    }
}

fn fillet(
    stem: &Skin<'_>,
    patches: &mut [Fillet],
    rows: &[Section],
    points: &mut [Vertex],
    stride: usize,
) {
    let origin = rows[0].ring.p;
    // The collar is local. Retain the end ring and avoid bringing
    // a far bend of the shaft back into the stem's distance field.
    let reach = 1.35;
    let count = rows.partition_point(|r| r.arc < reach).min(rows.len() - 1);
    let child = Skin {
        rows: &rows[..=count],
        points,
        stride,
    };
    for (row, (src, dst)) in stem.rows.iter().zip(
        stem.points
            .chunks_exact(stem.stride)
            .zip(patches.chunks_exact_mut(stem.stride)),
    ) {
        if row.ring.p.distance_squared(origin) > (reach + row.ring.r).powi(2) {
            continue;
        }
        for (v, patch) in src.iter().zip(dst) {
            if v.position.distance_squared(origin) <= reach * reach
                && let Some(hit) = child.at(v.position)
            {
                let r = hit.radius;
                patch.meet(v, hit, r);
            }
        }
    }
    let mut collar = vec![Fillet::default(); (count + 1) * stride];
    for ((row, ring), patches) in rows
        .iter()
        .zip(points.chunks_exact(stride))
        .zip(collar.chunks_exact_mut(stride))
        .take(count)
    {
        for (v, patch) in ring.iter().zip(patches) {
            if let Some(hit) = stem.at(v.position) {
                patch.meet(v, hit, row.ring.r);
            }
        }
    }
    round(&mut points[..collar.len()], &collar, stride);
}
