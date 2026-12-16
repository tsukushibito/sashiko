//! Geometry shared by the test camera draws, ray-query fixture and witness rays.
use super::{DisplayScene, SceneLoad};
use sashiko_renderer::{
    PipelineResult,
    material::PbrParams,
    mesh::MeshData,
    pbr::{LocalLight, PbrVertex, PointLight, Transform},
    scene::RenderObject,
};

const RED: [f32; 3] = [0.90, 0.015, 0.015];
const GRAY: [f32; 3] = [0.203151; 3]; // Rec.709 Y of RED
const WHITE: [f32; 3] = [0.8; 3];
const HALF_X: f32 = 0.78;
const HALF_Z: f32 = 0.55;
const TRIS: [[usize; 3]; 2] = [[0, 1, 2], [0, 2, 3]];

pub struct Boards {
    x: f32,
    y: f32,
    z: f32,
    moving: bool,
    phase: String,
}

impl Boards {
    pub fn new() -> PipelineResult<Self> {
        let x = std::env::var("BOARD_X")?.parse::<f32>()?;
        let y = std::env::var("BOARD_Y")?.parse::<f32>()?;
        let z = std::env::var("BOARD_Z")?.parse::<f32>()?;
        if ![x, y, z].into_iter().all(f32::is_finite) {
            return Err("invalid board centre".into());
        }
        let moving = match std::env::var("BOARD_EVENT")?.as_str() {
            "move" => true,
            "swap" => false,
            _ => return Err("unknown board event".into()),
        };
        let phase = std::env::var("BOARD_PHASE")?;
        if !["before", "after", "track", "control"].contains(&phase.as_str()) {
            return Err("unknown board phase".into());
        }
        Ok(Self {
            x,
            y,
            z,
            moving,
            phase,
        })
    }

    pub fn center(&self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }

    fn wall(&self) -> [[f32; 3]; 4] {
        let x = self.x + HALF_X + 0.12;
        let lo = self.y - 0.32;
        let hi = self.y + 2.35;
        let lower = x - 0.5 * (lo - self.y);
        let upper = x - 0.5 * (hi - self.y);
        [
            [lower, lo, self.z - 2.1],
            [lower, lo, self.z + 2.1],
            [upper, hi, self.z + 2.1],
            [upper, hi, self.z - 2.1],
        ]
    }

    fn geometry(&self, frame: u32) -> [f32; 4] {
        let progress = match self.phase.as_str() {
            "after" => 1.,
            "track" if self.moving => (frame.saturating_sub(4096) as f32 / 120.).min(1.),
            "track" if frame >= 4096 => 1.,
            _ => 0.,
        };
        let red = self.z - 1. + 2. * progress;
        let gray = if self.moving {
            10000.
        } else {
            2. * self.z - red
        };
        [self.x, self.y, red, gray]
    }

    pub fn light(&self) -> PipelineResult<LocalLight> {
        Ok(LocalLight::Point(PointLight::from_candela(
            [self.x - 0.588, self.y + 3.0, self.z],
            6.0,
            [1.; 3],
            36.,
        )?))
    }

    pub fn extend_world(&self, triangles: &mut Vec<[[f32; 3]; 3]>, world: &mut Vec<u8>) {
        let wall = self.wall();
        for tri in TRIS {
            triangles.push(tri.map(|i| wall[i]));
        }
        // Two wall triangles in the TLAS, two finite analytic board hit materials,
        // and one vec4 giving the current board centres.
        let wall_normal = [-2.0 / 5.0_f32.sqrt(), -1.0 / 5.0_f32.sqrt(), 0.];
        for (normal, color) in [
            (wall_normal, WHITE),
            (wall_normal, WHITE),
            ([0., 1., 0.], RED),
            ([0., 1., 0.], GRAY),
        ] {
            for value in [
                normal[0], normal[1], normal[2], 2., color[0], color[1], color[2], 0.,
            ] {
                world.extend_from_slice(&value.to_le_bytes());
            }
        }
        world.extend_from_slice(&[0u8; 16]);
    }

    pub fn prepare(&self, load: &mut SceneLoad) -> PipelineResult<()> {
        let display = &mut load.scene;
        let x = self.x;
        let y = self.y;
        let plate = [
            [x - HALF_X, y, -HALF_Z],
            [x - HALF_X, y, HALF_Z],
            [x + HALF_X, y, HALF_Z],
            [x + HALF_X, y, -HALF_Z],
        ];
        for (corners, normal, tangent, color) in [
            (
                self.wall(),
                [-2.0 / 5.0_f32.sqrt(), -1.0 / 5.0_f32.sqrt(), 0.],
                [0., 0., 1., 1.],
                WHITE,
            ),
            (plate, [0., 1., 0.], [1., 0., 0., 1.], RED),
            (plate, [0., 1., 0.], [1., 0., 0., 1.], GRAY),
        ]
        .into_iter()
        .take(if self.moving { 2 } else { 3 })
        {
            let vertices = corners.map(|p| PbrVertex::new(p, normal, tangent, [0., 0.]).unwrap());
            let mesh = display
                .meshes
                .create(MeshData::pbr(&vertices, &[0, 1, 2, 0, 2, 3])?)?;
            let mut params = PbrParams::color([color[0], color[1], color[2], 1.]);
            params.factors.roughness = 1.;
            params.factors.metallic = 0.;
            params.factors.double_sided = true;
            let paint = display.materials.create_pbr(params)?;
            display.objects.push(RenderObject::new(mesh, paint));
        }
        self.position(display, 0)?;
        Ok(())
    }

    pub fn position(&self, display: &mut DisplayScene, frame: u32) -> PipelineResult<[u8; 16]> {
        let g = self.geometry(frame);
        let count = if self.moving { 1 } else { 2 };
        let start = display.objects.len() - count;
        for (obj, z) in display.objects[start..].iter_mut().zip(&g[2..]) {
            obj.transform = Transform::new([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., *z]])?;
        }
        Ok(std::array::from_fn(|i| g[i / 4].to_le_bytes()[i % 4]))
    }
}
