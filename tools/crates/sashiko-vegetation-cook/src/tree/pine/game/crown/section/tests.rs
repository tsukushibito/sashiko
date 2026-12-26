use super::*;
const SS: usize = 4;
const N: usize = SS * CELL;

fn frame() -> Frame {
    Frame {
        origin: Vec3::ZERO,
        axis: Vec3::Y,
        right: Vec3::X,
        front: Vec3::Z,
        radius: 0.12,
        length: 0.22,
    }
}
fn needle(id: usize) -> Facet {
    Facet::needle(&frame(), id, [88.; 3], Vec3::Y, Vec3::X + Vec3::Z)
}
#[test]
fn count_needles_not_triangles_and_keep_the_foremost_section() {
    let mut p = Pixel::EMPTY;
    p.add(0.1, needle(1));
    p.add(0.09, needle(1));
    let one = p.transmission();
    assert_eq!(p.layers, 1);
    p.add(0.08, needle(2));
    assert_eq!(p.top.id, 1);
    assert!(p.transmission() > 0. && p.transmission() < one);
    p.add(0.0, Facet::WOOD);
    assert_eq!(p.transmission(), 0.);
}

#[test]
fn geometry_sets_relief_and_ambient_visibility_independently_of_colour() {
    let mut pixels = vec![Pixel::EMPTY; N * N];
    let i = SS * 16 * (N + 1);
    pixels[i].add(0., needle(1));
    let [color, detail, axes] = resolve::<SS>(&pixels, &frame(), 16, 16).unwrap().0;
    assert_eq!(color, [88, 88, 88, 16]);
    assert_eq!(axes, [128, 0, 128, 255]);
    assert!(detail[0] > 200 && detail[1] == 128 && detail[2] == 255);
    pixels[i + 2].add(0.01, needle(2));
    let mut f = needle(1);
    f.rgb = [0.; 3];
    pixels[i].add(0.001, f);
    let [_, shaded, _] = resolve::<SS>(&pixels, &frame(), 16, 16).unwrap().0;
    assert!(shaded[2] < detail[2]);
    assert_eq!(&detail[..2], &shaded[..2]);
    assert_eq!(shaded[3], detail[3]);
    assert!(resolve::<SS>(&pixels, &frame(), 2, 2).is_none());
}

#[test]
fn guide_tracks_a_whole_visible_needle_and_never_a_stem() {
    let mut pixels = vec![Pixel::EMPTY; N * N];
    let id = (1..1024usize)
        .find(|&id| super::super::mix(id as u64).is_multiple_of(Atlas::STRAND_STEP as u64))
        .unwrap();
    let first = SS * 16 * (N + 1);
    for x in 0..SS * 2 {
        pixels[first + x].add(0., needle(id));
    }
    for x in [16, 17] {
        let (maps, guide) = resolve::<SS>(&pixels, &frame(), x, 16).unwrap();
        assert_eq!(guide, 64);
        assert_eq!(guide, maps[0][3]);
    }
    for x in 0..SS {
        pixels[first + x].add(0.1, Facet::WOOD);
    }
    let (maps, guide) = resolve::<SS>(&pixels, &frame(), 16, 16).unwrap();
    assert_eq!(guide, 0);
    assert_eq!(maps[0][3], 64);
}
