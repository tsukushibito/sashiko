//! Each material is one draw. The same opaque triangles feed raster and GI.
use super::*;
use sashiko::math::Vec3;
use std::f32::consts::{PI, TAU};

pub(crate) const LABELS: [&str; 13] = [
    "ground", "hill", "path", "stone", "shelter", "gray18", "white", "black", "metal", "ceramic",
    "trunks", "leaves", "grass",
];
pub(crate) struct Geometry {
    pub puddles: Option<sashiko::rain::Puddles>,
    pub triangles: Vec<[[f32; 3]; 3]>,
    pub records: Vec<u8>,
    pub receivers: usize,
    pub faces: [std::ops::Range<u32>; 13],
}
#[derive(Default)]
struct Shape(Vec<[Vec3; 3]>);
impl Shape {
    fn quad(&mut self, p: [Vec3; 4]) {
        let [a, b, c, d] = p;
        self.0.extend([[a, b, c], [a, c, d]]);
    }
    fn block(&mut self, center: [f32; 3], half: [f32; 3]) {
        let axes = [Vec3::X * half[0], Vec3::Y * half[1], Vec3::Z * half[2]];
        for i in 0..3 {
            for sign in [-1., 1.] {
                let o = Vec3::from(center) + axes[i] * sign;
                let u = axes[(i + 1) % 3] * sign;
                let v = axes[(i + 2) % 3];
                self.quad([o - u - v, o + u - v, o + u + v, o - u + v]);
            }
        }
    }
    fn ball(&mut self, center: [f32; 3], r: [f32; 3], n: i32) {
        let p = |x: i32, y: i32| {
            let (s, c) = (TAU * x as f32 / (2 * n) as f32).sin_cos();
            let (v, h) = (PI * (y as f32 / n as f32 - 0.5)).sin_cos();
            Vec3::from(center) + Vec3::new(r[0] * s * h, r[1] * v, r[2] * c * h)
        };
        for x in 0..2 * n {
            for y in 0..n {
                self.quad([p(x, y), p(x + 1, y), p(x + 1, y + 1), p(x, y + 1)]);
            }
        }
    }
}
pub(crate) fn create(
    meshes: &mut Meshes,
    materials: &mut Materials,
    objects: &mut Vec<RenderObject>,
    rain: bool,
) -> Result<Geometry> {
    let mut shapes: [Shape; 13] = Default::default();
    shapes[0].block([0., -0.32, -20.], [62., 0.32, 64.]);
    for i in -4..=4 {
        let x = i as f32;
        shapes[1].ball(
            [x * 24., -5., -84. + x.sin() * 13.],
            [32., 13. + 5. * (x * 3.3).cos(), 26.],
            5,
        );
    }
    shapes[2].block([0., 0., -4.], [1.1, 0.018, 14.]);
    shapes[2].quad(
        [
            [-1.1, 0.02, -18.],
            [1.1, 0.02, -18.],
            [1.1, 2.4, -28.],
            [-1.1, 2.4, -28.],
        ]
        .map(Vec3::from),
    );
    for i in 0..12 {
        let t = i as f32;
        shapes[3].ball([2.6 * t.sin(), 0.1, -4. - t * 1.3], [0.55, 0.4, 0.6], 3);
    }
    if rain {
        shapes[3].ball([-2.1, 0.15, 0.95], [0.74, 0.6, 0.52], 8);
        shapes[3].ball([3.55, 0.12, 0.12], [0.6, 0.55, 0.54], 7);
    }
    shapes[4].block([-4., 1.4, -3.], [2., 1.4, 0.22]);
    shapes[4].block([-4., 2.9, -1.6], [2.3, 0.14, 2.1]);
    for x in [-5.8, -2.2] {
        shapes[4].block([x, 1.4, 0.], [0.12, 1.4, 0.12]);
    }
    for i in 0..3 {
        shapes[5 + i].block([-0.62 + i as f32 * 0.62, 0.43, 0.], [0.28, 0.41, 0.1]);
    }
    for i in 0..2 {
        shapes[8 + i].ball([1.55 + i as f32 * 1.18, 0.54, 1.3], [0.54; 3], 14);
    }
    if rain {
        // A striped gauge next to the basin gives SSR a nearby, unambiguous
        // target. Keep the color references dry, like the swatches on the path.
        for i in 0..5 {
            shapes[if i % 2 == 0 { 9 } else { 6 }]
                .block([3.52, 0.11 + 0.22 * i as f32, 1.65], [0.13, 0.11, 0.09]);
        }
    }
    for (x, z, h) in [
        (4., -2., 4.),
        (6., -5., 5.),
        (2.8, -7., 3.6),
        (-7., -6., 6.),
        (-2., -9., 5.),
    ] {
        shapes[10].block([x, h * 0.36, z], [0.16, h * 0.36, 0.16]);
        for (dx, dy, dz) in [(0., 0., 0.), (-0.65, -0.9, 0.4), (0.65, -0.65, -0.3)] {
            shapes[11].ball([x + dx, h + dy, z + dz], [1.1, 1.5, 1.1], 4);
        }
    }
    for i in 0..480 {
        let f = i as f32;
        let root = Vec3::new(
            (1.28 + 4. * (f * 38.91).sin().abs()) * if i % 2 == 0 { 1. } else { -1. },
            0.,
            4. - (f * 13.6).cos().abs() * 9.,
        );
        if rain
            && (rain::basin(Vec2::new(root.x(), root.z())) > 0.03
                || rain::covered(Vec2::new(root.x(), root.z())))
        {
            continue;
        }
        shapes[12].0.push([
            root - Vec3::X * 0.035,
            root + Vec3::X * 0.035,
            root + Vec3::new(0.09 * f.sin(), 0.23 + 0.13 * f.cos(), 0.),
        ]);
    }
    let colors = [
        if rain {
            [0.26, 0.194, 0.12]
        } else {
            [0.135, 0.19, 0.07]
        },
        [0.065, 0.11, 0.08],
        [0.35, 0.28, 0.17],
        [0.22; 3],
        [0.49, 0.36, 0.23],
        [0.18; 3],
        [0.86; 3],
        [0.012; 3],
        [0.8; 3],
        [0.62, 0.23, 0.06],
        [0.18, 0.09, 0.035],
        [0.055, 0.21, 0.045],
        [0.16, 0.31, 0.04],
    ];
    let mut geometry = Geometry {
        puddles: None,
        triangles: vec![],
        records: vec![],
        receivers: 0,
        faces: Default::default(),
    };
    for (i, shape) in shapes.into_iter().enumerate() {
        let first = geometry.triangles.len() as u32;
        let mut vertices = Vec::new();
        let [r, g, b] = colors[i];
        for face in shape.0 {
            let normal = (face[1] - face[0]).cross(face[2] - face[0]);
            if normal.length() < 1e-6 {
                continue;
            }
            let n = normal.normalize_or_zero();
            let tangent = n
                .cross(if n.y().abs() < 0.97 { Vec3::Y } else { Vec3::Z })
                .normalize_or_zero();
            for point in face {
                vertices.push(PbrVertex::new(
                    point.to_array(),
                    n.to_array(),
                    [tangent.x(), tangent.y(), tangent.z(), 1.],
                    if i == 0 && rain {
                        rain::GROUND.uv(Vec2::new(point.x(), point.z()))
                    } else {
                        [0.; 2]
                    },
                )?);
            }
            if i != 12 && i != 1 {
                geometry.triangles.push(face.map(Vec3::to_array));
                geometry.records.extend(
                    [n.x(), n.y(), n.z(), 0., r, g, b, 0.]
                        .into_iter()
                        .flat_map(f32::to_le_bytes),
                );
            }
        }
        geometry.faces[i] = first..geometry.triangles.len() as u32;
        if i == 7 {
            geometry.receivers = geometry.triangles.len()
        }
        let indices: Vec<u32> = (0..vertices.len() as u32).collect();
        let mesh = meshes.create(MeshData::surface(&vertices, &indices)?)?;
        let mat = ir::Material::dielectric()
            .base_color(colors[i])
            .roughness(if i == 8 { 0.15 } else { 0.72 })
            .metallic(if i == 8 { 1. } else { 0. })
            .with_coverage(ir::Coverage {
                double_sided: true,
                ..Default::default()
            });
        let handle = if rain && i == 0 {
            let p = sashiko::rain::Puddles::new(
                materials,
                rain::surface(i, colors[i]),
                rain::GROUND,
                rain::NORMAL_EXTENT,
                256,
            )?;
            let handle = p.material();
            geometry.puddles = Some(p);
            handle
        } else if rain && rain::RECEIVERS.contains(&i) {
            rain::surface(i, colors[i]).create(materials)?
        } else {
            materials.create_pbr(mat, &[])?
        };
        objects.push(RenderObject::new(mesh, handle).with_motion(MotionId {
            instance: i as u64,
            generation: 0,
        }));
    }
    Ok(geometry)
}
