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
        let amplitude = match surface {
            // The edges and relief of the old plates are separate shells.
            Surface::Bole => 0.22,
            Surface::Root => 1.,
            _ => 0.48,
        };
        offset += bark::plate(uv).height_m * amplitude * (r / 0.08).min(1.);
    }
    offset
}

/// Rotation-minimising sweep. Every longitudinal seam duplicates position
/// and normal exactly. The bole retains its own substrate up to the tip.
pub(super) fn tube(model: &mut Model, surface: Surface, path: &[Ring], sides: usize, id: u64) {
    let phase = TAU * unit(id, 3);
    let start = (path[1].p - path[0].p).normalize_or_zero();
    let mut u = radial(start, phase);
    let mut arc = 0.;
    let stride = (sides + 1) as u32;
    let mut mesh = model.mesh(surface);
    let mut first = mesh.vertices.len() as u32;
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
    let mut bed = periderm::Bed::default();
    for (k, ring) in path.iter().enumerate() {
        let p0 = path[k.saturating_sub(1)];
        let p1 = path[(k + 1).min(path.len() - 1)];
        let axis = p1.p - p0.p;
        let mut dir = axis.normalize_or_zero();
        if surface == Surface::Bole {
            // The buried centreline is vertical. Rotating the entire root
            // flare into the lean in one row would fold the inside of the bend.
            let f = (ring.p.y() / 1.35).clamp(0., 1.);
            dir = blend(Vec3::Y, dir, f * f * (3. - 2. * f)).normalize_or_zero();
        }
        let slope = (p0.r - p1.r) / axis.length().max(1e-5);
        arc += (ring.p - p0.p).length();
        let v = dir.cross(u).normalize_or_zero();
        u = v.cross(dir);
        if surface == Surface::Bole && mesh.vertices.len() >= PART_LIMIT {
            let shared = mesh.vertices[mesh.vertices.len() - stride as usize..].to_vec();
            mesh = model.mesh(surface);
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
                let bump = |u, s| periderm::scar(id, u, s).rise * (ring.r / 0.25).min(1.);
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
        if surface == Surface::Bole {
            bed.add(arc, *ring, &mesh.vertices[row as usize..end]);
        }
    }
    let last = mesh.vertices.len() as u32 - stride;
    let tip = path.last().unwrap().p;
    let dir = (tip - path[path.len() - 2].p).normalize_or_zero();
    let center = mesh.vertices.len() as u32;
    mesh.vertices.push(vertex(tip, dir, u, [offset, 0.], 1.));
    for i in last..last + sides as u32 {
        mesh.indices.extend([center, i, i + 1]);
    }
    if surface == Surface::Bole {
        bed.grow(model, id);
    }
}

pub(super) fn stem(d: &Design, t: f32) -> Ring {
    // Successive elbows leave a recurring change of direction above each
    // year's leading branch. Keep the lower sweep independent of crown size.
    let s = d.seed;
    let f = t.max(0.);
    let y = t * d.height_m;
    let sway = |n, w: f32| {
        let phase = signed(s, n) * 1.2;
        (f * w + phase).sin() - phase.sin()
    };
    let p = Vec3::new(
        d.lean_m * (f * 1.54 - 0.54 * f * f)
            + d.bend * (0.31 * sway(13, 10.6) - 0.16 * sway(14, 18.5) + 0.048 * sway(15, 34.)),
        y,
        d.bend * (0.32 * sway(21, 7.5) + 0.105 * sway(22, 22.6) + 0.028 * sway(23, 46.)),
    );
    let toe = 0.68 * (-y.max(0.) * 3.4).exp();
    let taper = (1. - f).max(0.).powf(0.77) / (1. - 1.3 / d.height_m).powf(0.77);
    let knot = 0.025 * (y * 5. + 0.8).sin() + 0.018 * (y * 9.3).sin();
    let r = d.diameter_cm * 0.005 * (taper * (1. + knot + toe)).max(0.014);
    Ring::new(p, r)
}

pub(super) fn bole(model: &mut Model, d: &Design) {
    let steps = (d.height_m / 0.009).ceil() as usize;
    let path: Vec<_> = (0..=steps)
        .filter_map(|i| {
            let ring = stem(d, (i as f32 / steps as f32) * 1.026 - 0.026);
            // Preserve every ring at the root flare and healed collars.
            // Above them the smoother wood needs fewer longitudinal rows.
            let stride = if ring.p.y() < 3.8 {
                1
            } else if ring.p.y() < 6. {
                2
            } else {
                4
            };
            (i == steps || i.is_multiple_of(stride)).then_some(ring)
        })
        .collect();
    let section = stem(d, 1.55 / d.height_m);
    model.bark = section.p;
    let axis = (stem(d, 1.57 / d.height_m).p - stem(d, 1.53 / d.height_m).p).normalize_or_zero();
    let toward_sun = Vec3::new(-0.45, 0., 1.);
    let outward = (toward_sun - axis * axis.dot(toward_sun)).normalize_or_zero();
    model.bark_patch = section.p + outward * section.r;
    model.bark_axis = axis;
    tube(model, Surface::Bole, &path, 192, d.seed);
}
