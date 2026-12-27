//! One procedural still life and one camera path for every rendering technique.
use glam::{Mat4, Vec3, vec3};
use sashiko_renderer::{
    PipelineResult,
    camera::{Camera, Projection},
    geometry::{SurfaceVertex, Transform},
    instance::{Instance, MaterialSlot},
    mesh::{ComputeSkinProgram, JointWeights, MeshCapacity, MeshData, Meshes},
};
use std::f32::consts::{PI, TAU};

mod flowers;
mod table;

#[cfg(feature = "pbr-compare")]
pub type Extras = sashiko_renderer_pbr::scene::SurfaceInstance;
#[cfg(not(feature = "pbr-compare"))]
pub type Extras = ();

pub const SUN: [f32; 3] = [-0.68, 0.73, 0.43];
pub const VASE: Vec3 = vec3(-0.58, 0., -0.12);
pub const TARGET: Vec3 = vec3(0., 1.505, 0.);

pub fn camera([w, h]: [u32; 2], orbit: [f32; 3]) -> PipelineResult<Camera> {
    let [yaw, elev, radius] = orbit;
    let eye = TARGET + radius * vec3(yaw.sin() * elev.cos(), elev.sin(), yaw.cos() * elev.cos());
    let aspect = w as f32 / h as f32;
    let fov = 30_f32;
    let mut projection = Mat4::perspective_rh(fov.to_radians(), aspect, 0.1, 32.);
    projection.y_axis.y *= -1.;
    let clip = projection * Mat4::look_at_rh(eye, TARGET, Vec3::Y);
    Ok(Camera::new(
        clip.to_cols_array_2d(),
        eye.to_array(),
        (TARGET - eye).as_dvec3().normalize().to_array(),
        [0.1, 32.],
        Projection::SymmetricPerspective {
            vertical_fov_degrees: fov,
            aspect,
        },
    )?)
}

pub const ORBIT: [f32; 3] = [0.04, 0.215, 7.88];

pub struct Paint {
    pub name: &'static str,
    pub color: [f32; 3],
    pub slot: MaterialSlot,
}

pub struct Still {
    pub meshes: Meshes,
    pub objects: Vec<Instance<Extras>>,
    pub paints: Vec<Paint>,
}

impl Still {
    pub fn new(skin: Option<&ComputeSkinProgram>) -> PipelineResult<Self> {
        let mut model = Model::default();
        table::make(&mut model);
        flowers::bouquet(&mut model);
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: model.parts.len(),
            retired_mesh_versions: 1,
        })?;
        let mut objects = Vec::new();
        let mut paints = Vec::new();
        for p in model.parts {
            let data = if p.moving {
                let mesh =
                    MeshData::skinned_surface(&p.points, &p.indices, flowers::JOINTS, &p.weights)?;
                match skin {
                    Some(program) => mesh.with_compute_skin(program)?,
                    None => mesh,
                }
            } else {
                MeshData::surface(&p.points, &p.indices)?
            };
            let mesh = meshes.create(data)?;
            let slot = MaterialSlot::fresh();
            let mut obj = Instance::<Extras>::new(mesh, slot);
            if p.moving {
                obj.pose = Some(meshes.create_pose(mesh)?);
            }
            if p.name == "backdrop" {
                obj.casts_shadow = false;
            }
            objects.push(obj);
            paints.push(Paint {
                name: p.name,
                slot,
                color: p.color,
            });
        }
        let mut still = Self {
            meshes,
            objects,
            paints,
        };
        still.animate(0.)?;
        Ok(still)
    }

    pub fn animate(&mut self, t: f32) -> PipelineResult<()> {
        let pose = flowers::wind(t)?;
        for o in &self.objects {
            if let Some(id) = o.pose {
                self.meshes.set_joint_transforms(id, &pose)?;
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct Model {
    parts: Vec<Part>,
}
struct Part {
    name: &'static str,
    color: [f32; 3],
    moving: bool,
    points: Vec<SurfaceVertex>,
    indices: Vec<u32>,
    weights: Vec<JointWeights>,
    stem: usize,
}
impl Model {
    fn paint(&mut self, name: &'static str, srgb: u32) -> &mut Part {
        let k = self
            .parts
            .iter()
            .position(|p| p.name == name)
            .unwrap_or_else(|| {
                let color = [16, 8, 0].map(|s| {
                    let a = ((srgb >> s) & 255u32) as f32 / 255.;
                    if a <= 0.04045 {
                        a / 12.92
                    } else {
                        ((a + 0.055) / 1.055).powf(2.4)
                    }
                });
                self.parts.push(Part {
                    name,
                    color,
                    moving: false,
                    points: Vec::new(),
                    indices: Vec::new(),
                    weights: Vec::new(),
                    stem: 0,
                });
                self.parts.len() - 1
            });
        &mut self.parts[k]
    }
    fn bloom(&mut self, stem: usize, name: &'static str, color: u32) -> &mut Part {
        let p = self.paint(name, color);
        p.moving = true;
        p.stem = stem;
        p
    }
}

impl Part {
    /// A parametric patch. Normals use centered differences, one-sided at borders.
    fn patch(&mut self, nu: u32, nv: u32, f: impl Fn(f32, f32) -> Vec3) {
        self.mapped(nu, nv, f, |u, v, _| [u, v]);
    }

    fn mapped(
        &mut self,
        nu: u32,
        nv: u32,
        f: impl Fn(f32, f32) -> Vec3,
        uv: impl Fn(f32, f32, Vec3) -> [f32; 2],
    ) {
        let base = self.points.len() as u32;
        for j in 0..=nv {
            for i in 0..=nu {
                let u = i as f32 / nu as f32;
                let v = j as f32 / nv as f32;
                let pos = f(u, v);
                let du = f((u + 0.0005).min(1.), v) - f((u - 0.0005).max(0.), v);
                let dv = f(u, (v + 0.0005).min(1.)) - f(u, (v - 0.0005).max(0.));
                let tangent = du.try_normalize().unwrap_or(Vec3::X);
                let n = du.cross(dv).try_normalize().unwrap_or(Vec3::Y);
                self.points.push(
                    SurfaceVertex::new(
                        pos.to_array(),
                        n.to_array(),
                        tangent.extend(1.).to_array(),
                        uv(u, v, pos),
                    )
                    .expect("finite procedural patch"),
                );
                if self.moving {
                    self.weights.push(flowers::weights(self.stem, pos));
                }
                if i < nu && j < nv {
                    let a = base + j * (nu + 1) + i;
                    let b = a + nu + 1;
                    self.indices.extend([a, a + 1, b, b, a + 1, b + 1]);
                }
            }
        }
    }

    fn bead(&mut self, center: Vec3, r: Vec3, n: u32) {
        self.patch(n, n / 2, |u, v| {
            let a = u * TAU;
            let b = (v - 0.5) * (PI - 0.002);
            center + r * vec3(a.sin() * b.cos(), b.sin(), a.cos() * b.cos())
        })
    }

    fn stalk(&mut self, a: Vec3, b: Vec3, bow: Vec3, r: f32) {
        let n = (b - a).normalize();
        let x = n.any_orthonormal_vector();
        let z = x.cross(n);
        self.patch(7, 10, |u, v| {
            let p = a.lerp(b, v) + bow * (4. * v * (1. - v));
            p + r * (1. - 0.25 * v) * (x * (TAU * u).sin() + z * (TAU * u).cos())
        })
    }
}
