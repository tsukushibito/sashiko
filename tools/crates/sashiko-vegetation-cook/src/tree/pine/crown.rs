//! Open, irregular scaffold limbs support successively finer sunlit fans.
//! Fork identities are independent of how many needles a previous bud bore.
use super::*;
use wood::{Ring, sample, stem, tube};

#[derive(Clone, Copy)]
struct Limb {
    base: Ring,
    bearing: f32,
    reach: f32,
    rise: f32,
    id: u64,
}

impl Limb {
    fn path(self, order: usize, bend: f32) -> Vec<Ring> {
        let Limb {
            base,
            bearing,
            reach,
            rise,
            id,
        } = self;
        let n = [9, 6, 4, 3][order];
        let across = flat(bearing);
        let side = Vec3::Y.cross(across);
        let mut points = Vec::with_capacity(n + 1);
        let mut p = base.p;
        points.push(Ring::new(p, base.r * 1.26));
        let sweep = signed(id, 76) * 0.40;
        let head = 0.29 + 0.18 * unit(id, 14);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let s = seed(id, i);
            let collar = if i == 1 { 0.44 } else { 0. };
            let crook = (sweep * (2. * t - 1.) + 0.33 * signed(s, 4)) * bend;
            let lift = collar + head * (t * TAU + 0.31).cos() + signed(s, 5) * 0.34 * bend;
            p += (across + side * crook + Vec3::Y * lift) * (reach / n as f32)
                + Vec3::Y * (rise / n as f32);
            let r = base.r * (1. - t * 0.96).powf(0.74) * (1. + 0.08 * signed(s, 1));
            points.push(Ring::new(p, r.max(0.0022)));
        }
        // Interpolate the centre line, keeping a little swelling at collars.
        let mut rings = Vec::new();
        for i in 0..n {
            let a = points[i];
            let b = points[i + 1];
            let v = (b.p - points[i.saturating_sub(1)].p) * 0.43;
            let w = (points[(i + 2).min(n)].p - a.p) * 0.43;
            let steps = [9, 4, 3, 2][order];
            for j in 0..steps {
                let t = j as f32 / steps as f32;
                let h = t * (1. - t);
                let p = blend(a.p, b.p, t * t * (3. - 2. * t)) + (v * (1. - t) - w * t) * h;
                let r = (a.r + (b.r - a.r) * t) * (1. - 0.16 * h);
                rings.push(Ring::new(p, r));
            }
        }
        rings.push(points[n]);
        rings
    }
}

fn dead(model: &mut Model, a: Limb, collars: Option<&mut junction::Collars>) {
    let path = a.path(2, 1.27);
    if let Some(collars) = collars {
        collars.attach(model, Surface::Limb, &path, 18, a.id);
    } else {
        tube(model, Surface::Limb, &path, 9, a.id);
    }
    model.counts.dead_limbs += 1;
    let parent = model.topology.descend();
    for i in 0..2 {
        let s = seed(a.id, i);
        let mut from = sample(&path, 0.45 + i as f32 * 0.24);
        from.r *= 0.43;
        let stub = Limb {
            base: from,
            bearing: a.bearing + signed(s, 3) * 1.27,
            reach: a.reach * (0.23 + unit(s, 4) * 0.18),
            rise: a.reach * signed(s, 5) * 0.19,
            id: s,
        };
        tube(model, Surface::Limb, &stub.path(3, 1.), 5, s);
    }
    model.topology.parent = parent;
}

fn fan(model: &mut Model, d: &Design, a: Limb, order: usize, collars: &mut junction::Collars) {
    let path = a.path(order, d.bend);
    model.topology.branch(path[0].p, order);
    if order == 0 {
        collars.attach(model, Surface::Limb, &path, 40, a.id);
    } else {
        tube(model, Surface::Limb, &path, [14, 8][order - 1], a.id);
    }
    let parent = model.topology.descend();
    if order < 2 && unit(a.id, 142) < 0.76 {
        let mut base = sample(&path, 0.19 + unit(a.id, 143) * 0.2);
        base.r *= 0.23;
        dead(
            model,
            Limb {
                base,
                bearing: a.bearing + signed(a.id, 55).signum() * 0.93,
                reach: a.reach * 0.31,
                rise: -a.reach * 0.12,
                id: seed(a.id, 777),
            },
            None,
        );
    }
    // Mature, light-seeking boughs carry more independent terminal fans
    // than a short leader. Let real shoot area fill their silhouette.
    let count = [6.3, 4.3, 3.15][order]
        + signed(a.id, 12) * 1.15
        + (a.reach * [0.47, 0.82, 1.35][order]).min(1.9);
    let count = (count * d.ramification.powf(0.58)).round().max(2.) as usize;
    let sign = if unit(a.id, 33) > 0.5 { 1. } else { -1. };
    for j in 0..count {
        let id = seed(a.id, j + 81);
        let leader = j + 1 == count;
        let t = if leader {
            1.
        } else {
            let f = (j as f32 + 0.5 * unit(id, 41)) / (count - 1) as f32;
            0.29 + 0.66 * f
        };
        let mut base = sample(&path, t);
        let turn = if leader {
            0.18 * signed(id, 6)
        } else {
            let side = if j % 2 == 0 { sign } else { -sign };
            side * (0.49 + unit(id, 5) * 0.99)
        };
        let bearing = a.bearing + turn;
        let reach =
            a.reach * [0.45, 0.48, 0.4][order] * (1.0 + 0.34 * signed(id, 99)) * (1.17 - t * 0.35);
        base.r = (base.r
            * if leader {
                0.95
            } else {
                0.52 + signed(id, 8) * 0.12
            })
        .max([0.016, 0.007, 0.003][order] * (1.1 - t * 0.26));
        let mut rise = reach * (0.22 + signed(id, 11) * 0.43) + (order as f32 * 0.039);
        // Heavy lateral extensions form shelves. Keep the short terminal
        // growth above the branch so the tips can turn back towards light.
        rise -= d.layering * reach * [0.30, 0.19, 0.18][order];
        let child = Limb {
            base,
            bearing,
            reach,
            rise,
            id,
        };
        if order < 2 {
            fan(model, d, child, order + 1, collars);
        } else {
            let support = child.path(3, d.bend);
            tube(model, Surface::Limb, &support, 5, id);
            shoot::spray(model, d, &support, bearing, id);
        }
    }
    model.topology.parent = parent;
}

pub(super) fn build(
    model: &mut Model,
    d: &Design,
    collars: &mut junction::Collars,
    check: &impl Fn() -> Result<(), Error>,
) -> Result<(), Error> {
    let start = TAU * unit(d.seed, 160);
    for k in 0..6 {
        let s = seed(d.seed, 210 + k);
        let mut base = stem(d, (0.49 + k as f32 * 0.088) * d.crown_base);
        base.r *= 0.11 + 0.14 * unit(s, 2);
        let bearing = start + k as f32 * 2.4;
        let reach = base.r * (5. + 8. * unit(s, 8));
        dead(
            model,
            Limb {
                base,
                bearing,
                reach,
                rise: reach * signed(s, 1) * 0.65,
                id: s,
            },
            Some(collars),
        );
    }
    for k in 0..17 {
        check()?;
        let id = seed(d.seed, k + 31);
        let f = ((k as f32 + signed(id, 200) * 0.35) / 17.).max(0.);
        let t = d.crown_base + (1. - d.crown_base) * (1. - (1. - f).powf(1.24));
        let mut base = stem(d, t);
        let mut bearing = start + k as f32 * 2.39996 + signed(id, 49) * 0.41;
        // Radial growth is strongest at the exposed edges of each shelf.
        // Leave a little extra space between successive whorls.
        bearing -= d.layering * 0.22 * (2. * bearing).sin();
        let spread = d.spread_m
            * 0.5
            * (1. - f.powf(7.1) * 0.78)
            * (0.98 + 0.18 * signed(id, 42) + 0.085 * (bearing - 0.24).cos());
        let reach = spread * (0.56 + 0.08 * signed(id, 17));
        // The heavy lower branches bend below their crotches, with the
        // new growth turning up towards the sky. The crown spreads above.
        let rise = (0.047 + signed(id, 85) * 0.115) * (1. - f) * d.height_m - reach * 0.18
            + d.layering * (0.29 * (f * TAU * 3.).sin() - (0.04 + 0.15 * f) * reach);
        base.r *= (0.55 + unit(id, 4) * 0.14) * (1. - 0.18 * f);
        fan(
            model,
            d,
            Limb {
                base,
                bearing,
                reach,
                rise,
                id,
            },
            0,
            collars,
        );
    }
    let top = stem(d, 1.);
    for k in 0..4 {
        let id = seed(d.seed, 879 + k);
        fan(
            model,
            d,
            Limb {
                base: top,
                bearing: start + k as f32 * 1.57,
                reach: 0.42,
                rise: 0.19,
                id,
            },
            1,
            collars,
        );
    }
    Ok(())
}
