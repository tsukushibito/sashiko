use super::*;
use std::collections::HashMap;

#[test]
fn fracture_shells_are_closed_and_oriented_at_every_level() {
    for i in 0..RIVER_STONES.end {
        let rock = prototype(426781, i, 0.43).unwrap();
        assert_eq!(rock, prototype(426781, i, 0.43).unwrap());
        assert!(rock.error[1] > 0. && rock.error[2] < 0.42);
        let mut detailed_volume = 0.;
        for mesh in rock.lods.iter().chain([&rock.collision, &rock.indirect]) {
            let mut edges = HashMap::new();
            let mut volume = 0.;
            for &[a, b, c] in &mesh.triangles {
                for (k, l) in [(a, b), (b, c), (c, a)] {
                    assert!(edges.insert((k, l), ()).is_none());
                }
                let [p, q, r] = [a, b, c].map(|idx| mesh.positions[idx as usize]);
                volume += p.dot(q.cross(r)) / 6.;
            }
            assert!(edges.keys().all(|&(x, y)| edges.contains_key(&(y, x))));
            assert!(
                mesh.normals()
                    .iter()
                    .all(|n| (n.length() - 1.).abs() < 1e-5)
            );
            if detailed_volume == 0. {
                detailed_volume = volume;
            }
            assert!(
                volume > 0.07 && (volume / detailed_volume - 1.).abs() < 0.40,
                "{i} {volume} / {detailed_volume}"
            );
        }
    }
}

#[test]
fn material_and_shape_change_independently_with_seed_and_age() {
    let a = prototype(1, 1, 0.35).unwrap();
    let b = prototype(1, 1, 0.9).unwrap();
    assert_ne!(a.lods[0].positions, b.lods[0].positions);
    assert_eq!(a.lods[0].triangles, b.lods[0].triangles);
    assert!(prototype(13, 0, f32::NAN).is_err());
    assert!(material(1, 63).is_err());
    let map = material(1, 128).unwrap();
    assert_eq!(map, material(1, 128).unwrap());
    assert_ne!(map.color, material(2, 128).unwrap().color);
    for plane in [&map.color, &map.relief, &map.weather] {
        for c in 0..4 {
            let values = plane.as_chunks::<4>().0.iter().map(|p| p[c]);
            assert!(values.clone().max().unwrap() - values.min().unwrap() > 6);
        }
    }
}
