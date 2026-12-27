//! Clip depth for virtual page demand only. Both surface requests and
//! froxel rays stop at the light's range. A box wholly beyond the
//! perpendicular plane at that range cannot hide an in-range sample.
//! A radial centre test would be wrong for straddling boxes, and fog
//! samples its ray at the tile centre, not the exact depth texel.
use super::{Bounds, PreparedView};

pub(super) fn in_range(view: &PreparedView, bounds: Option<Bounds>) -> bool {
    let (Some(b), Some((camera, _, _, settings))) = (bounds, &view.virtual_input) else {
        return true;
    };
    overlaps(
        camera.eye(),
        camera.forward(),
        camera.near_far()[0],
        settings.distance,
        b,
    )
}

fn overlaps(eye: [f32; 3], forward: [f64; 3], near: f32, distance: f32, b: Bounds) -> bool {
    let (lo, hi) = (b.min(), b.max());
    let mut front = 0.;
    let mut scale = f64::from(distance);
    for i in 0..3 {
        let p = if forward[i] >= 0. { lo[i] } else { hi[i] };
        front += (f64::from(p) - f64::from(eye[i])) * forward[i];
        scale += f64::from(lo[i].abs().max(hi[i].abs()).max(eye[i].abs()));
    }
    // Allow for rounding in the single precision depth reconstruction,
    // including amplification at small near planes or distant origins.
    // Keep the draw if a safe separation becomes impractically large.
    let range = f64::from(distance);
    let slack = 32. * f64::from(f32::EPSILON) * scale * (1. + range / f64::from(near));
    front <= range + slack.max(0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retain_straddling_grazing_and_numerically_distant_receivers() {
        let eye = [2., 3., -4.];
        let ray = [-0.6, 0., -0.8];
        let b = |x, z| Bounds::new([x, -1., z], [x + 4., 0., z + 5.]).unwrap();
        let keep = |b| overlaps(eye, ray, 0.075, 70., b);
        assert!(keep(b(-44., -65.)));
        assert!(keep(b(-38., -60.)));
        assert!(keep(b(-84., -12.)));
        assert!(!keep(b(-54., -71.)));
        assert!(overlaps(eye, ray, 1e-5, 70., b(-54., -71.)));
    }
}
