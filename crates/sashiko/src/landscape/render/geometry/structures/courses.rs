//! Rubble has wide bearing surfaces and broken, interlocking shoulders.
//! The span of each course follows the tapered survey envelope.
use super::*;

const N: usize = 14;
// Four sides per radial step, plus the two capped rings.
pub(super) const CAPACITY: (usize, usize) = (4 * 4 * N + 2 * (N + 1), (4 * 6 + 2 * 3) * N);
pub(super) fn stone(mesh: &mut Buffer, m: &Member, top: [f32; 2]) -> Result<()> {
    let [w, h, d] = m.size;
    let mut ring = [[Vec3::ZERO; 5]; N];
    let skew = m.variation(48) * 0.18;
    for (j, column) in ring.iter_mut().enumerate() {
        let a = j as u32 * 79;
        let phase = (j as f32 + m.variation(a) * 0.23) * TAU / N as f32;
        let (s, c) = phase.sin_cos();
        // Squared-off field stones with chipped corners and a different
        // rake on the upper and lower lips.
        let square = 1. / (s.powi(6) + c.powi(6)).powf(1. / 6.);
        let x = s * square;
        let z = c * square;
        let radius = 1. + 0.091 * m.variation(a + 1);
        for (i, (v, k)) in [
            (
                0.018 + 0.022 * m.variation(a + 32),
                0.72 + 0.11 * m.variation(a + 5),
            ),
            (
                0.16 + 0.09 * m.variation(a + 8),
                0.946 + 0.06 * m.variation(a + 6),
            ),
            (0.50 + 0.18 * m.variation(a + 2), 1.01),
            (
                0.82 + 0.078 * m.variation(a + 9),
                0.945 + 0.073 * m.variation(a + 3),
            ),
            (
                0.983 + 0.031 * m.variation(a + 4),
                0.68 + 0.15 * m.variation(a + 7),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let dx = (w + (top[0] - w) * v) * 0.5;
            let dz = (d + (top[1] - d) * v) * 0.5;
            column[i] = m.base
                + m.x * (dx * (x * radius * k + skew * (v - 0.5)))
                + Vec3::Y * (v * h)
                + m.z * (dz * (z * radius * k + 0.05 * m.variation(a + 22 + i as u32)));
        }
    }
    // Split at pronounced fractures. The smaller facets retain some
    // continuity so their silhouette catches light without a hard grid.
    for i in 0..4 {
        for j in 0..N {
            let q = (j + 1) % N;
            let a = ring[j][i];
            let b = ring[q][i];
            let c = ring[q][i + 1];
            let d = ring[j][i + 1];
            let face = (c - a).cross(d - b).normalize_or_zero();
            let start = mesh.vertices.len() as u32;
            for (k, l) in [(j, i), (j + 1, i), (j + 1, i + 1), (j, i + 1)] {
                let tangent = ring[(k + 1) % N][l] - ring[(k + N - 1) % N][l];
                let col = &ring[k % N];
                let up = col[(l + 1).min(4)] - col[l.saturating_sub(1)];
                let n = tangent.cross(up).normalize_or_zero() + face * 0.71;
                let u = (k % (N / 2)) as f32 / (N / 2) as f32;
                let u = if k != j && u == 0. { 1. } else { u };
                let st = uv_at(m.cut.face, u, [0., 0.15, 0.5, 0.84, 1.][l]);
                vertex(mesh, col[l], n, b - a, st)?;
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|k| start + k));
        }
    }
    for (i, normal, w, d) in [(0, -Vec3::Y, w, d), (4, Vec3::Y, top[0], top[1])] {
        cap(
            mesh,
            &ring.map(|column| column[i]),
            m.base + Vec3::Y * (h * i as f32 * 0.25),
            normal,
            [m.x * (w * 0.5), m.z * (d * 0.5)],
            m.cut.face,
        )?;
    }
    Ok(())
}
