use super::*;

#[derive(Clone, Copy)]
pub(super) struct Ring {
    pub p: Vec3,
    pub r: f32,
}
impl Ring {
    pub fn new(p: Vec3, r: f32) -> Self {
        Self { p, r }
    }
}

pub(super) fn sample(path: &[Ring], fraction: f32) -> Ring {
    let f = fraction.clamp(0., 1.) * (path.len() - 1) as f32;
    let i = (f as usize).min(path.len() - 2);
    let (a, b) = (path[i], path[i + 1]);
    let t = f - i as f32;
    Ring::new(blend(a.p, b.p, t), a.r + (b.r - a.r) * t)
}

fn relief(surface: Surface, uv: [f32; 2], theta: f32, arc: f32, r: f32, phase: f32) -> f32 {
    let mut offset = 0.;
    let fluted = surface == Surface::Bole || surface == Surface::Root;
    if fluted || r > 0.045 {
        let angle = theta + 0.1 * arc + phase;
        offset = r
            * (0.042 * (angle * 5. + (arc * 1.7).cos()).cos()
                + 0.031 * (angle * 9. - arc).sin()
                + 0.025 * (angle * 3. + arc).sin());
        if surface == Surface::Bole {
            let toe = (1. - arc / 1.5).max(0.).powi(2);
            offset += toe * r * (0.06 + 0.15 * (angle * 8.).cos());
        }
        let height = match surface {
            // Keep just the broad undulations under the scales. Sampling
            // deep narrow grooves on this coarser grid cuts holes through
            // a thin scale when the two triangulations cross.
            Surface::Bole => 0.0018 * bark::noise(uv, 7, 3) + 0.00054 * bark::noise(uv, 24, 13),
            Surface::Root => bark::relief(uv),
            _ => 0.48 * bark::relief(uv),
        };
        offset += height * (r / 0.08).min(1.);
    }
    offset
}

// Ease the buried, vertical flare into the local direction of the stem.
fn stem_plane(axis: Vec3, height: f32) -> Vec3 {
    let f = (height / 1.35).clamp(0., 1.);
    blend(Vec3::Y, axis.normalize_or_zero(), f * f * (3. - 2. * f))
}

// In a short, thick stem a sharply turning pair of rings can cross on
// the inside of a bend. Write the plane normals as Y + tilt * slope.
// At radius r, the change in slope costs at most r * |delta slope| of
// vertical clearance. Reserve part of every rise for the bark relief.
fn stem_tilt(path: &[Ring]) -> f32 {
    let slope = |i: usize| {
        let axis = path[(i + 1).min(path.len() - 1)].p - path[i.saturating_sub(1)].p;
        let n = stem_plane(axis, path[i].p.y());
        n / n.y() - Vec3::Y
    };
    let mut tilt = 1.0_f32;
    let mut a = slope(0);
    for i in 1..path.len() {
        let b = slope(i);
        let step = path[i].p - path[i - 1].p;
        let r = 1.31 * path[i - 1].r.max(path[i].r) + 0.03;
        let loss = r * (b - a).length() - step.dot(a).min(step.dot(b));
        if loss > 0. {
            tilt = tilt.min(0.85 * step.y() / loss);
        }
        a = b;
    }
    tilt
}

// Only side roots and branchlets start on the distal part of a wood chart.
pub(super) fn tube(model: &mut Model, surface: Surface, path: &[Ring], sides: usize, id: u64) {
    let points = sweep(model, surface, path, sides, id);
    if matches!(surface, Surface::Root | Surface::Limb) {
        map_grain(surface, points, sides + 1, path, None);
    }
}

// Measure on the actual fluted rings, after rounding the junction.
// Store the running integral in the first V of each row while mapping,
// and return the integral number of wraps round the shaft.
pub(super) fn map_grain(
    kind: Surface,
    points: &mut [Vertex],
    stride: usize,
    path: &[Ring],
    collar: Option<usize>,
) -> f32 {
    let (tip, points) = points.split_last_mut().unwrap();
    let (exit, start) = match collar {
        Some(i) => (i, bark::COLLAR_END),
        None => (0, bark::DISTAL_START),
    };
    let mut girth = 0.;
    let mut last = 0.;
    let mut distance = 0.;
    for (i, ring) in points.chunks_exact_mut(stride).enumerate() {
        let span: f32 = ring
            .windows(2)
            .map(|p| (p[1].position - p[0].position).length())
            .sum();
        if i == exit {
            girth = span;
        }
        if i > 0 {
            distance += 2. * (path[i].p - path[i - 1].p).length() / (span + last).max(1e-6);
        }
        ring[0].uv[1] = distance;
        last = span;
    }
    let base = points[exit * stride].uv[1];
    for (i, ring) in points.chunks_exact_mut(stride).enumerate() {
        let d = ring[0].uv[1];
        let v = if i < exit {
            bark::SHAFT_MARGIN + (start - bark::SHAFT_MARGIN) * d / base
        } else if i == exit {
            start
        } else {
            bark::shaft_v(kind, start, (d - base) / (distance - base))
        };
        for p in ring {
            p.uv[1] = v;
        }
    }
    let last = &points[points.len() - stride..];
    let wraps = if collar.is_some() {
        // The lower stem has roughly half a metre of bark per repeat.
        (girth / 0.55).round().clamp(1., 5.)
    } else {
        last[stride - 1].uv[0] - last[0].uv[0]
    };
    // Continue a short way into the gutter. Pulling V back to zero at
    // the tip would squeeze the entire chart into a few millimetres.
    tip.uv = [
        last[0].uv[0] + 0.5 * wraps,
        last[0].uv[1] + bark::SHAFT_MARGIN / 8.,
    ];
    wraps
}

/// Rotation-minimising sweep. Every longitudinal seam duplicates position
/// and normal exactly. The bole retains its own substrate up to the tip.
/// Return the last chunk, including the tip for the shaft chart.
/// Roots and limbs fit in one chunk, including the duplicate seam.
pub(super) fn sweep<'a>(
    model: &'a mut Model,
    surface: Surface,
    path: &[Ring],
    sides: usize,
    id: u64,
) -> &'a mut [Vertex] {
    let phase = TAU * unit(id, 3);
    let start = (path[1].p - path[0].p).normalize_or_zero();
    let mut u = radial(start, phase);
    let mut tip_dir = start;
    let mut arc = 0.;
    let mut extra_v = 0.;
    let stride = (sides + 1) as u32;
    let mut part = model.mesh_index(surface);
    let mut mesh = &mut model.parts[part].mesh;
    let mut first = mesh.vertices.len() as u32;
    let mut first_row = 0;
    let repeats = if surface == Surface::Bole {
        (path[0].r * TAU / 0.72).round().clamp(2., 8.)
    } else {
        (path[0].r * TAU / 1.25).round().clamp(1., 3.)
    };
    let size = if surface == Surface::Root {
        (path.iter().map(|r| r.r).fold(0., f32::max) * TAU).clamp(0.15, 1.)
    } else if surface == Surface::Bole {
        0.46
    } else {
        (path[0].r * TAU).clamp(0.045, 1.)
    };
    let offset = unit(id, 7);
    let tilt = (surface == Surface::Bole).then(|| stem_tilt(path));
    for (k, ring) in path.iter().enumerate() {
        let p0 = path[k.saturating_sub(1)];
        let p1 = path[(k + 1).min(path.len() - 1)];
        let axis = p1.p - p0.p;
        let dir = if let Some(t) = tilt {
            let n = stem_plane(axis, ring.p.y());
            Vec3::new(n.x() * t, n.y(), n.z() * t).normalize_or_zero()
        } else {
            axis.normalize_or_zero()
        };
        tip_dir = dir;
        let slope = (p0.r - p1.r) / axis.length().max(1e-5);
        let step = (ring.p - p0.p).length();
        arc += step;
        if surface == Surface::Bole {
            // Only the upper, narrow part needs a shorter axial pitch.
            // The underlying relief and scars retain their old coordinates.
            let width = 0.5 * (ring.r + p0.r) * TAU / repeats;
            extra_v += step * (1. / (1.08 * width) - 1. / size).max(0.);
        }
        let v = dir.cross(u).normalize_or_zero();
        u = v.cross(dir);
        if surface == Surface::Bole && mesh.vertices.len() >= PART_LIMIT {
            model
                .topology
                .shaft(part, first, sides, k - first_row, false);
            first_row = k - 1;
            let shared = mesh.vertices[mesh.vertices.len() - stride as usize..].to_vec();
            part = model.mesh_index(surface);
            mesh = &mut model.parts[part].mesh;
            first = mesh.vertices.len() as u32;
            mesh.vertices.extend(shared);
        }
        let row = mesh.vertices.len() as u32;
        for i in 0..=sides {
            let f = i as f32 / sides as f32;
            let theta = if i == sides { 0. } else { f * TAU };
            let (sin, cos) = theta.sin_cos();
            let outward = u * cos + v * sin;
            let du = v * cos - u * sin;
            let uv = [offset + f * repeats, offset + arc / size];
            let r = ring.r + relief(surface, uv, theta, arc, ring.r, phase);
            let (r, n) = if surface == Surface::Bole {
                let bump = |u, s| {
                    (periderm::scar(id, u, s).rise + periderm::mantle(id, u, s).rise)
                        * (ring.r / 0.25).min(1.)
                };
                let step = 1. / sides as f32;
                let r = r + bump(f, arc);
                let side = (bump(f + step, arc) - bump(f - step, arc)) / (2. * step * TAU * r);
                let rise = (bump(f, arc + 0.009) - bump(f, arc - 0.009)) / 0.018;
                let taper = (p0.r - p1.r - outward.dot(axis)) / dir.dot(axis).max(1e-5);
                (r, outward + dir * (taper - rise) - du * side)
            } else {
                (r, outward + dir * slope)
            };
            let p = ring.p + outward * r;
            let uv = [uv[0], uv[1] + extra_v];
            mesh.vertices
                .push(vertex(p, n.normalize_or_zero(), du, uv, 1.));
            if row != first && i < sides {
                join(mesh, row - stride + i as u32, row + i as u32);
            }
        }
        let end = row as usize + sides;
        let mut last = mesh.vertices[row as usize];
        last.uv[0] += repeats;
        mesh.vertices[end] = last;
    }
    let end = mesh.vertices.len();
    let mut last = end as u32 - stride;
    let tip = path.last().unwrap().p;
    if surface == Surface::Bole {
        // End the stem on its final ring plane. The cap needs a separate
        // normal and planar UVs, particularly on a leaning tip.
        let v = tip_dir.cross(u);
        for i in last..last + stride {
            let p = mesh.vertices[i as usize].position;
            let d = (p - tip) / size;
            let uv = [offset + d.dot(u), d.dot(v)];
            mesh.vertices.push(vertex(p, tip_dir, u, uv, 1.));
        }
        last += stride;
    }
    let center = mesh.vertices.len() as u32;
    mesh.vertices
        .push(vertex(tip, tip_dir, u, [offset, 0.], 1.));
    for i in last..last + sides as u32 {
        mesh.indices.extend([center, i, i + 1]);
    }
    if matches!(surface, Surface::Root | Surface::Bole | Surface::Limb) {
        model
            .topology
            .shaft(part, first, sides, path.len() - first_row, true);
    }
    &mut model.parts[part].mesh.vertices[first as usize..]
}

// Deflections from the lean line, in metres, at successive heights from
// the first live fork to the leader. A cubic join keeps the ring normals
// continuous. A zero tangent at the fork continues the clear lower bole.
fn leader_offset(f: f32) -> f32 {
    let offsets = [0., -0.27, 0.23, 0.11, 0.75, 0.19, 0.57, 0.];
    let last = offsets.len() - 1;
    let u = f.clamp(0., 1.) * last as f32;
    let i = (u as usize).min(last - 1);
    let t = u - i as f32;
    let slope = |j: usize| {
        if j == 0 || j == last {
            0.
        } else {
            (offsets[j + 1] - offsets[j - 1]) * 0.5
        }
    };
    offsets[i]
        + (offsets[i + 1] - offsets[i]) * t * t * (3. - 2. * t)
        + (slope(i) * (1. - t) - slope(i + 1) * t) * t * (1. - t)
}

pub(super) fn stem(d: &Design, t: f32) -> Ring {
    // Successive elbows leave a recurring change of direction above each
    // year's leading branch. Keep the lower sweep independent of crown size.
    let s = d.seed;
    let y = t * d.height_m;
    // Blend the straight buried base into the first curve over 12 cm.
    // A hard stop in the flare or lean produces a ridge through the
    // sheets straddling ground level.
    let above = if y < 0.06 {
        (y + 0.06).max(0.).powi(2) / 0.24
    } else {
        y
    };
    let f = if y < 0.06 { above / d.height_m } else { t };
    let sway = |n, w: f32| {
        let phase = signed(s, n) * 1.2;
        (f * w + phase).sin() - phase.sin()
    };
    let mut p = Vec3::new(
        d.lean_m * (f * 1.54 - 0.54 * f * f)
            + d.bend * (0.31 * sway(13, 10.6) - 0.16 * sway(14, 18.5) + 0.048 * sway(15, 34.)),
        y,
        d.bend * (0.32 * sway(21, 7.5) + 0.105 * sway(22, 22.6) + 0.028 * sway(23, 46.)),
    );
    let toe = 0.68 * (-above * 3.4).exp();
    let mut taper = (1. - f).max(0.).powf(0.77) / (1. - 1.3 / d.height_m).powf(0.77);
    if d.scaffold > 0. {
        let crown = (f - d.crown_base) / (1. - d.crown_base);
        let scale = (d.height_m * (1. - d.crown_base) / 6.).min(1.);
        let x = d.lean_m * f
            + d.bend
                * (scale * leader_offset(crown) + 0.067 * sway(13, 16.4) - 0.024 * sway(14, 28.));
        p[0] += (x - p.x()) * d.scaffold;
        // Keep load-bearing wood through the first forks, with a finer
        // leader in the last third of the crown.
        let tip = ((1. - crown) * 3.).clamp(0., 1.);
        let mature =
            ((1. - f).max(0.) / (1. - 1.3 / d.height_m)).powf(0.52) * tip * tip * (3. - 2. * tip);
        taper += (mature - taper) * d.scaffold;
    }
    let knot = 0.025 * (y * 5. + 0.8).sin() + 0.018 * (y * 9.3).sin();
    let r = d.diameter_cm * 0.005 * (taper * (1. + knot + toe)).max(0.014);
    Ring::new(p, r)
}

pub(super) fn bole(model: &mut Model, d: &Design) -> junction::Collars {
    let steps = (d.height_m / 0.009).ceil() as usize;
    let path: Vec<_> = (0..=steps)
        .filter_map(|i| {
            let ring = stem(d, (i as f32 / steps as f32) * 1.026 - 0.026);
            // Preserve every ring at the root flare and healed collars.
            // Coarsen smooth wood only while the thin upper branches
            // still have enough rows for a complete collar.
            let stride = if ring.p.y() < 3.8 || ring.r < 0.055 {
                1
            } else if ring.p.y() < 6. {
                2
            } else {
                4
            };
            (i == steps || i.is_multiple_of(stride)).then_some(ring)
        })
        .collect();
    model.bark = stem(d, 1.55 / d.height_m).p;
    (model.bark_patch, model.bark_axis, _) = super::bark_view(d);
    sweep(model, Surface::Bole, &path, 192, d.seed);
    junction::Collars::new(model, &path, 192)
}
