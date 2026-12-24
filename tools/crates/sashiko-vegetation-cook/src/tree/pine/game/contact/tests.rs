use super::*;

fn quad(a: Vec3, u: Vec3, v: Vec3) -> Mesh {
    let n = u.cross(v).normalize_or_zero();
    let vertices = [[0., 0.], [1., 0.], [0., 1.], [1., 1.]]
        .map(|uv| vertex(a + u * uv[0] + v * uv[1], n, u, uv, 1.));
    Mesh {
        vertices: vertices.into(),
        indices: vec![0, 1, 2, 2, 1, 3],
    }
}

#[test]
fn the_same_lip_shades_only_the_facing_sector_and_nearby_receivers() {
    let sample = Sample {
        p: Vec3::ZERO,
        n: Vec3::Z,
        t: Vec3::X,
    };
    let wall = |x| quad(Vec3::new(x, -0.03, 0.), Vec3::Y * 0.06, Vec3::Z * 0.018);
    let at = |x| integrate(sample, &Occluders::new(&[&wall(x)]), &rays());
    let [right, left, _, _] = at(0.002);
    assert!(right < 100 && left == 255);
    assert_eq!(at(-0.002)[1], right);
    let a = opening(at(0.002));
    let b = opening(at(-0.002));
    assert!(a[0] < 110 && b[0] > 145);
    assert_eq!(a[3], b[3]);
    assert_eq!(opening([255; 4]), [128, 128, 0, 255]);
    assert_eq!(at(REACH + 0.001), [255; 4]);
}

#[test]
fn undersides_receive_less_light_than_the_outside_without_self_shadowing() {
    let sheet = |z| quad(Vec3::new(-0.04, -0.04, z), Vec3::X * 0.08, Vec3::Y * 0.08);
    let scene = Occluders::new(&[&sheet(0.), &sheet(0.003)]);
    let surface = |z, n| {
        integrate(
            Sample {
                p: Vec3::Z * z,
                n,
                t: Vec3::X,
            },
            &scene,
            &rays(),
        )
    };
    assert_eq!(surface(0.003, Vec3::Z), [255; 4]);
    assert_eq!(surface(0.003, -Vec3::Z), [0; 4]);
    assert_eq!(surface(0., Vec3::Z), [0; 4]);
}

#[test]
fn the_contact_chart_samples_both_sides_of_the_seam_at_texel_centres() {
    let bed = unwrap(&quad(Vec3::ZERO, Vec3::X, Vec3::Y));
    for (x, y) in [(0, 0), (Chart::WIDTH - 1, Chart::HEIGHT - 1), (215, 550)] {
        let s = bed[y * Chart::WIDTH + x];
        assert_eq!(s.n, Vec3::Z);
        assert!((s.p.x() * Chart::WIDTH as f32 - x as f32 - 0.5).abs() < 0.001);
        assert!((s.p.y() * Chart::HEIGHT as f32 - y as f32 - 0.5).abs() < 0.001);
    }
}
