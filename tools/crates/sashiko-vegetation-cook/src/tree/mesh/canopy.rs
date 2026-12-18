//! Fit one shared envelope from live, unsimplified shoots. All transfers are
//! offline. A card never searches a neighbouring limb for its nearest surface.
use crate::{
    Vec3,
    geometry::radial,
    tree::{Bud, LeafNormals, TreeSkeleton},
};

#[derive(Default)]
struct Bounds {
    count: usize,
    min: Vec3,
    max: Vec3,
}

impl Bounds {
    fn add(&mut self, p: Vec3) {
        if self.count == 0 {
            self.min = p;
            self.max = p;
        }
        for i in 0..3 {
            self.min[i] = self.min[i].min(p[i]);
            self.max[i] = self.max[i].max(p[i]);
        }
        self.count += 1;
    }

    fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    fn radii(&self, pad: f32) -> Vec3 {
        (self.max - self.min) * 0.5 + Vec3::ONE * pad
    }
}

/// An elliptical dome with straight sides below its shoulder. Fit the offset
/// and taper to the upper and lower shoots instead of centring it on the trunk.
struct Crown {
    shoulder: Vec3,
    radii: Vec3,
    drift: Vec3,
    taper: f32,
}

impl Crown {
    fn fit(all: &Bounds, low: &Bounds, high: &Bounds, pad: f32) -> Self {
        let radii = all.radii(pad);
        let mut shoulder = all.center() - Vec3::Y * (0.24 * radii.y());
        let mut drift = Vec3::ZERO;
        let mut taper = 0.;
        if low.count >= 3 && high.count >= 3 {
            let a = low.radii(pad);
            let b = high.radii(pad);
            // Only taper towards the apex. Spreading crowns retain the dome.
            taper = ((a.x() + a.z() - b.x() - b.z()) / (a.x() + a.z())).clamp(0., 0.72);
            let offset = high.center() - low.center();
            drift = Vec3::new(offset.x(), 0., offset.z()) * 0.5;
            shoulder = shoulder - drift * 0.24;
        }
        Self {
            shoulder,
            radii: Vec3::new(radii.x(), radii.y() * 1.24, radii.z()),
            drift,
            taper,
        }
    }

    fn normal(&self, point: Vec3) -> Vec3 {
        let p = point - self.shoulder;
        let h = (p.y() / self.radii.y()).clamp(0., 1.);
        let q = p - self.drift * (h * h);
        // Gradient of (x/rx)^2 + (z/rz)^2 - (1-h^2)(1-taper*h^2)^2.
        let x = q.x() / self.radii.x().powi(2);
        let z = q.z() / self.radii.z().powi(2);
        let scale = 1. - self.taper * h * h;
        let slope = h * scale * scale + 2. * h * self.taper * scale * (1. - h * h);
        let y = (slope - 2. * h * (x * self.drift.x() + z * self.drift.z())) / self.radii.y();
        let n = Vec3::new(x, y.max(0.), z);
        if n.dot(n) < 1e-12 {
            Vec3::Y
        } else {
            n.normalize_or_zero()
        }
    }
}

struct Lobe {
    axes: [Vec3; 3],
    bounds: Bounds,
}

impl Lobe {
    fn new(axis: Vec3) -> Self {
        let side = radial(axis, 0.);
        Self {
            axes: [axis, side, axis.cross(side)],
            bounds: Bounds::default(),
        }
    }

    fn project(&self, p: Vec3) -> Vec3 {
        self.axes.map(|a| a.dot(p)).into()
    }

    fn normal(&self, p: Vec3, pad: f32, fallback: Vec3) -> Vec3 {
        if self.bounds.count < 2 {
            return fallback;
        }
        // The gradient at the radial projection on an ellipsoid is q/r²,
        // transformed back through the branch frame. Fade at its singularity.
        let r = self.bounds.radii(pad);
        let q = self.project(p) - self.bounds.center();
        let mut n = Vec3::ZERO;
        for i in 0..3 {
            n += self.axes[i] * (q[i] / r[i].powi(2));
        }
        let weight = (q.length() / pad).min(1.);
        blend(fallback, n.normalize_or_zero(), weight)
    }
}

fn blend(a: Vec3, b: Vec3, weight: f32) -> Vec3 {
    let n = a * (1. - weight) + b * weight;
    if n.dot(n) < 1e-8 {
        a
    } else {
        n.normalize_or_zero()
    }
}

pub(super) struct Canopy {
    pad: f32,
    crown: Crown,
    lobes: Vec<Lobe>,
    owners: Vec<Option<usize>>,
}

impl Canopy {
    pub(super) fn fit(tree: &TreeSkeleton, terminal: &[bool]) -> Self {
        let pad = tree.species.leaf_span_m * 0.75;
        let mut all = Bounds::default();
        let mut lobes = Vec::new();
        let mut owners = Vec::with_capacity(tree.segments.len());
        let live = |i: usize| terminal[i] && tree.segments[i].bud != Bud::Dead;
        for (i, (base, s)) in tree.axes().enumerate() {
            let owner = if s.order == 1 && s.parent.is_some_and(|p| tree.segments[p].order == 0) {
                lobes.push(Lobe::new((s.tip - base).normalize_or_zero()));
                Some(lobes.len() - 1)
            } else {
                s.parent.and_then(|p| owners[p])
            };
            owners.push(owner);
            if live(i) {
                all.add(s.tip);
                if let Some(k) = owner {
                    let lobe = &mut lobes[k];
                    lobe.bounds.add(lobe.project(s.tip));
                }
            }
        }
        let (mut low, mut high) = (Bounds::default(), Bounds::default());
        for (_, s) in tree.segments.iter().enumerate().filter(|(i, _)| live(*i)) {
            if s.tip.y() < all.center().y() {
                low.add(s.tip);
            } else {
                high.add(s.tip);
            }
        }
        let crown = Crown::fit(&all, &low, &high, pad);
        Self {
            pad,
            crown,
            lobes,
            owners,
        }
    }

    fn transfer(&self, mode: LeafNormals, source: usize, point: Vec3) -> Vec3 {
        let crown = self.crown.normal(point);
        let Some(owner) = self.owners[source] else {
            return crown;
        };
        let branch = self.lobes[owner].normal(point, self.pad, crown);
        match mode {
            LeafNormals::Branch => branch,
            LeafNormals::Hybrid => blend(branch, crown, 0.38),
            _ => crown,
        }
    }

    pub(super) fn card(
        &self,
        mode: LeafNormals,
        source: usize,
        center: Vec3,
        face: Vec3,
    ) -> Card<'_> {
        let target = if mode == LeafNormals::Face {
            face
        } else {
            self.transfer(mode, source, center)
        };
        let reversed = face.dot(target) < 0.;
        Card {
            canopy: self,
            mode,
            source,
            target,
            reversed,
        }
    }
}

pub(super) struct Card<'a> {
    canopy: &'a Canopy,
    mode: LeafNormals,
    source: usize,
    target: Vec3,
    pub(super) reversed: bool,
}

impl Card<'_> {
    pub(super) fn normal(&self, p: Vec3, face: Vec3) -> Vec3 {
        if self.mode == LeafNormals::Face {
            return face;
        }
        // A large collapsed spray can straddle the centre of a lobe. Keep a
        // consistent hemisphere on both triangles without flattening its tips.
        let n = self.canopy.transfer(self.mode, self.source, p);
        let target = blend(
            self.target,
            n,
            0.72 * (1. + n.dot(self.target)).clamp(0., 1.),
        );
        blend(if self.reversed { -face } else { face }, target, 0.77)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broad_crown_transfers_ellipse_gradient_and_avoids_downward_skirt_normals() {
        let crown = Crown {
            shoulder: Vec3::ZERO,
            radii: Vec3::new(4., 3., 2.),
            drift: Vec3::ZERO,
            taper: 0.,
        };
        let n = crown.normal(Vec3::new(2., -2., 1.));
        assert_eq!(n.y(), 0.);
        assert!((n.z() - 2. * n.x()).abs() < 1e-5);
        assert_eq!(crown.normal(Vec3::Y * 3.), Vec3::Y);
    }

    #[test]
    fn branch_uses_its_inclined_axis_and_sparse_lobes_fall_back() {
        let axis = (Vec3::X + Vec3::Y).normalize_or_zero();
        let mut lobe = Lobe::new(axis);
        lobe.bounds.add(lobe.project(axis * -3.));
        assert_eq!(lobe.normal(Vec3::X, 1., Vec3::Z), Vec3::Z);
        lobe.bounds.add(lobe.project(axis * 3.));
        assert!(lobe.normal(axis * 2., 1., Vec3::Z).dot(axis) > 0.999);
        assert!(lobe.normal(Vec3::X * 2., 1., Vec3::Z).y() < -0.5);
    }
}
