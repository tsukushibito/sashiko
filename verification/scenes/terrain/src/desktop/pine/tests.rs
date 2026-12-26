//! Independent silhouette oracle for --pine canopy. The master has no
//! alpha maps. Test subpixel centre samples against the actual triangles,
//! including overlaps between paired needles and between different shoots.
use super::*;
use sashiko_vegetation_cook::tree::pine::{self, Surface};

const W: usize = 1920 * 2;
const H: usize = 432 * 2;

fn triangle(mask: &mut [bool], [a, b, c]: [Vec3; 3]) {
    let e = b - a;
    let f = c - a;
    let det = e.x() * f.y() - e.y() * f.x();
    if det.abs() < 1e-10 {
        return;
    }
    let bounds = |x: f32, y: f32, z: f32, n: usize| {
        x.min(y).min(z).ceil() as usize..((x.max(y).max(z).floor() + 1.) as usize).min(n)
    };
    for y in bounds(a.y(), b.y(), c.y(), H) {
        for x in bounds(a.x(), b.x(), c.x(), W) {
            let dx = x as f32 - a.x();
            let dy = y as f32 - a.y();
            let s = (dx * f.y() - dy * f.x()) / det;
            let t = (dy * e.x() - dx * e.y()) / det;
            if s >= 0. && t >= 0. && s + t <= 1. {
                mask[y * W + x] = true;
            }
        }
    }
}

#[test]
#[ignore = "rasterize the entire authoring master for the native crown comparison"]
fn master_canopy_coverage() {
    compare(
        Lens::look(CANOPY[0], CANOPY[1]),
        "SASHIKO_PINE_CANOPY",
        &[0, W - 768 * 2],
    );
}

#[test]
#[ignore = "compare the middle LOD with the master, above the other trees"]
fn master_whole_coverage() {
    compare(
        Lens::look(WHOLE[0], WHOLE[1]),
        "SASHIKO_PINE_WHOLE",
        &[576 * 2],
    );
}

fn compare(lens: Lens, capture_var: &str, starts: &[usize]) {
    let model = pine::generate(&Design::meadow(), || false).unwrap();
    let [right, up, front] = lens.axes();
    let mut mask = vec![false; W * H];
    let mut points = Vec::new();
    let mut draw = |part: &pine::Part, transform: Option<pine::Placement>| {
        if matches!(part.surface, Surface::Soil | Surface::Granite) {
            return;
        }
        points.clear();
        points.extend(part.mesh.vertices.iter().map(|v| {
            let d = transform.map_or(v.position, |p| p.point(v.position)) - lens.eye;
            let z = d.dot(front);
            let scale = 1080. * camera::FOCAL / z.max(0.075);
            Vec3::new(1919.5 + d.dot(right) * scale, 1079.5 - d.dot(up) * scale, z)
        }));
        for tri in part.mesh.indices.as_chunks::<3>().0 {
            let p = tri.map(|i| points[i as usize]);
            if p.iter().all(|q| q.z() > 0.075) {
                triangle(&mut mask, p);
            }
        }
    };
    for part in &model.parts {
        draw(part, None);
    }
    for shoot in &model.shoots {
        for &placement in &shoot.placements {
            for part in &shoot.parts {
                draw(part, Some(placement));
            }
        }
    }
    // Optional inspection image at native resolution. White is sky.
    if let Some(path) = std::env::var_os("SASHIKO_PINE_MASK") {
        let mut pixels = vec![0_u8; W * H / 4];
        for (i, pixel) in pixels.iter_mut().enumerate() {
            let j = (i / (W / 2)) * 2 * W + i % (W / 2) * 2;
            let hits = [0, 1, W, W + 1]
                .into_iter()
                .filter(|offset| mask[j + offset])
                .count();
            *pixel = ((4 - hits) * 255 / 4) as u8;
        }
        let file = std::io::BufWriter::new(std::fs::File::create_new(path).unwrap());
        let mut writer = png::Encoder::new(file, (W / 2) as u32, (H / 2) as u32)
            .write_header()
            .unwrap();
        writer.write_image_data(&pixels).unwrap();
        writer.finish().unwrap();
    }
    let capture = std::env::var_os(capture_var).map(|path| {
        let file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
        let mut reader = png::Decoder::new(file).read_info().unwrap();
        assert_eq!(reader.info().size(), (1920, 1080));
        let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
        let frame = reader.next_frame(&mut bytes).unwrap();
        assert_eq!(frame.bit_depth, png::BitDepth::Eight);
        assert!(matches!(
            frame.color_type,
            png::ColorType::Rgb | png::ColorType::Rgba
        ));
        (bytes, frame.color_type.samples())
    });
    let width = 768 * 2;
    for &start in starts {
        let hits = mask
            .as_chunks::<W>()
            .0
            .iter()
            .map(|row| row[start..start + width].iter().filter(|&&b| b).count())
            .sum::<usize>();
        let coverage = hits as f32 / (width * H) as f32;
        println!(
            "master x={}..{} sky band coverage {coverage:.5}",
            start / 2,
            (start + width) / 2
        );
        assert!((0.05..0.95).contains(&coverage));
        if let Some((bytes, stride)) = &capture {
            // Fixed sky, exposure and weather per the Terrain Lab recipe.
            let sky = bytes
                .chunks_exact(1920 * stride)
                .take(H / 2)
                .map(|row| {
                    row.chunks_exact(*stride)
                        .skip(start / 2)
                        .take(width / 2)
                        .filter(|rgb| {
                            let [r, g, b] = [0, 1, 2].map(|k| i16::from(rgb[k]));
                            b > r + 10 && b > g + 10 && b > 75
                        })
                        .count()
                })
                .sum::<usize>();
            let actual = 1. - sky as f32 / (width * H / 4) as f32;
            println!("game coverage {actual:.5}");
            assert!(
                (actual - coverage).abs() <= 0.04,
                "crown outside four percentage points"
            );
        }
    }
}
