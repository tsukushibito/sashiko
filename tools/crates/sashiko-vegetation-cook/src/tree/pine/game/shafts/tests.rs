use super::*;

#[test]
fn forks_stay_attached_after_resampling_their_parent() {
    let model = generate(&Design::meadow(), || false).unwrap();
    let (wood, axes) = build(&model);
    for fan in &model.topology.fans {
        let parent = fan.parent.expect("fan grows on a supporting bough");
        assert!(axes[2].shafts[parent].len() >= 2);
    }
    for (level, links) in axes.iter().enumerate() {
        let mut offset = 0;
        let mut forks = 0;
        for shaft in &model.topology.shafts {
            if model.parts[shaft.part].surface != Surface::Limb {
                continue;
            }
            let Some((sides, steps)) = sampling(Surface::Limb, shaft, level) else {
                continue;
            };
            if let Some(parent) = shaft.parent {
                let first = &wood[2][level].vertices[offset..offset + sides];
                let center = first.iter().fold(Vec3::ZERO, |p, v| p + v.position) / sides as f32;
                let axis = &links.points[links.shafts[parent].clone()];
                // A point on a segment splits it into two lengths that
                // add up to the original length, including at a fork tip.
                assert!(
                    axis.windows(2).any(|p| {
                        (p[0] - center).length() + (p[1] - center).length()
                            < (p[0] - p[1]).length() + 1e-5
                    }),
                    "floating branch at level {level}"
                );
                forks += 1;
            }
            offset += (sides + 1) * (steps + 1)
                + usize::from(shaft.cap && (level == 0 || shaft.sides >= 14));
        }
        assert_eq!(offset, wood[2][level].vertices.len());
        if level < 2 {
            assert!(forks > 900);
        }
    }
}

#[test]
fn protecting_a_long_thin_span_preserves_centres_taper_and_seams() {
    for length in [0.15, 1.2] {
        let axis = [Vec3::ZERO, Vec3::Y * (0.5 * length), Vec3::Y * length];
        let mut vertices = Vec::new();
        for (center, radius) in axis.into_iter().zip([0.012, 0.006, 0.004]) {
            for n in [Vec3::X, Vec3::Z, -Vec3::X, -Vec3::Z, Vec3::X] {
                vertices.push(vertex(center + n * radius, n, Vec3::Y, [0.; 2], 1.));
            }
        }
        support_spray(&mut vertices, &axis, 4);
        let mut radii = Vec::new();
        for (ring, pivot) in vertices.as_chunks::<5>().0.iter().zip(axis) {
            assert_eq!(ring[0].position, ring[4].position);
            let actual = ring[..4].iter().fold(Vec3::ZERO, |a, v| a + v.position) / 4.;
            assert!((actual - pivot).length() < 1e-6);
            radii.push((ring[0].position - pivot).length());
        }
        assert!(radii.windows(2).all(|pair| pair[0] > pair[1]));
        let expected = if length < 1. { 0.004 } else { 0.009 };
        assert!((radii[2] - expected).abs() < 1e-6);
    }
}
