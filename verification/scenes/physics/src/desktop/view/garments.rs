use super::*;
use crate::cloth::{Cut, Display, Rig, Sample};
use sashiko::math::Rotation3;
use sashiko_renderer_pbr::mesh::JointWeights;
use std::f32::consts::{PI, TAU};

fn round(sphere: bool) -> Result<MeshData> {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let rows = if sphere { 16 } else { 1 };
    for row in 0..=rows {
        let y = row as f32 / rows as f32;
        let (h, r) = if sphere {
            ((y - 0.5) * PI).sin_cos()
        } else {
            (0., 1.)
        };
        for i in 0..32 {
            let (s, c) = (TAU * i as f32 / 32.).sin_cos();
            let n = Vec3::new(r * c, h, r * s);
            let p = if sphere { n } else { Vec3::new(c, y, s) };
            vertices.push(PbrVertex::new(
                p.into(),
                n.into(),
                [-s, 0., c, 1.],
                [0.; 2],
            )?);
            if row > 0 {
                let a = (row - 1) * 32 + i;
                let b = (row - 1) * 32 + (i + 1) % 32;
                indices.extend([a, a + 32, b, b, a + 32, b + 32]);
            }
        }
    }
    Ok(MeshData::surface(&vertices, &indices)?)
}

struct Panel {
    object: RenderObject,
    rest: Vec<Vec3>,
    palette: Vec<Transform>,

    normals: Vec<Vec3>,
}

impl Panel {
    fn new(sample: &Sample, meshes: &mut Meshes, materials: &mut Materials) -> Result<Self> {
        let asset = sample.cloth.asset();
        let rest: Vec<_> = asset.particles().iter().map(|p| p.rest).collect();
        let (cols, rows) = sample.cut.dimensions();
        let coarse = sample.cut == Cut::Sleeve;
        let joints = if coarse {
            cols * (rows - 1)
        } else {
            rest.len()
        };

        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut influences = Vec::new();
        // Separate front and reverse faces so the inside of an open cuff is lit.
        for &[a, b, c] in asset.triangles() {
            let tangent = (rest[b] - rest[a]).normalize_or_zero();
            let normal = tangent.cross(rest[c] - rest[a]).normalize_or_zero();
            for (tri, n) in [([a, b, c], normal), ([a, c, b], -normal)] {
                for i in tri {
                    indices.push(vertices.len() as u32);
                    vertices.push(PbrVertex::new(
                        rest[i].into(),
                        n.into(),
                        [tangent.x(), tangent.y(), tangent.z(), 1.],
                        [0.; 2],
                    )?);
                    let ([a, b], [wa, wb]) = if coarse {
                        Rig::weights(i)
                    } else {
                        ([i, 0], [1., 0.])
                    };
                    influences.push(JointWeights {
                        joints: [a as u16, b as u16, 0, 0],
                        weights: [wa, wb, 0., 0.],
                    });
                }
            }
        }
        let data = MeshData::skinned_surface(&vertices, &indices, joints, &influences)?;
        let mesh = meshes.create(data)?;
        let color = if sample.cut == Cut::Skirt {
            [0.14, 0.28, 0.65]
        } else {
            [0.018, 0.48, 0.49]
        };
        let material = materials.create_pbr(
            ir::Material::dielectric()
                .base_color(color)
                .roughness(0.85)
                .emission_nits(color.map(|v| v * 0.14)),
            &[],
        )?;
        let mut object = RenderObject::new(mesh, material);
        // A two-sided, zero-thickness sheet casts a stippled shadow onto
        // itself at the box lab's metre-scale shadow resolution.
        object.casts_shadow = false;
        object.pose = Some(meshes.create_pose(mesh)?);
        Ok(Self {
            object,
            rest,
            palette: vec![Transform::IDENTITY; joints],
            normals: vec![Vec3::ZERO; joints],
        })
    }

    fn update(&mut self, s: &Sample, meshes: &mut Meshes) -> Result<()> {
        let positions = s.cloth.positions();
        if let Some(rig) = &s.rig {
            for (j, t) in self.palette.iter_mut().enumerate() {
                let m = rig.pose.joint(j).unwrap();
                *t = Transform::new(std::array::from_fn(|i| m.map(|col| col[i])))?;
            }
        } else {
            // The fine mesh follows particles directly. One transform per
            // vertex moves its centre exactly and turns the shading normal.
            self.normals.fill(Vec3::ZERO);
            for &[a, b, c] in s.cloth.asset().triangles() {
                let n = (positions[b] - positions[a]).cross(positions[c] - positions[a]);
                for i in [a, b, c] {
                    self.normals[i] += n;
                }
            }
            let cols = s.cut.dimensions().0;
            for (i, t) in self.palette.iter_mut().enumerate() {
                let next = i / cols * cols + (i + 1) % cols;
                let along = if i + cols < positions.len() {
                    i + cols
                } else {
                    i - cols
                };
                let axis = self.rest[next] - self.rest[i];
                let n =
                    axis.cross(self.rest[along] - self.rest[i]) * if along > i { 1. } else { -1. };
                let old = Rotation3::from_forward_up(axis, n)?;
                let [x, y, z, w] = old.into();
                let new =
                    Rotation3::from_forward_up(positions[next] - positions[i], self.normals[i])
                        .unwrap_or(old);
                let q = new.compose(Rotation3::from_unit_components([-x, -y, -z, w])?);
                *t = model(
                    Pose3::new(positions[i] - q.rotate_vector(self.rest[i]), q),
                    Vec3::ONE,
                );
            }
        }
        meshes.set_joint_transforms(self.object.pose.unwrap(), &self.palette)?;
        Ok(())
    }
}

pub(super) struct Garments {
    ball: RenderObject,
    shaft: RenderObject,
    panels: Vec<Panel>,
}
impl Garments {
    pub fn new(
        display: &Display,
        meshes: &mut Meshes,
        materials: &mut Materials,
        prepared: &mut Vec<RenderObject>,
    ) -> Result<Self> {
        let material = materials.create_pbr(
            ir::Material::dielectric()
                .base_color([0.75, 0.61, 0.46])
                .roughness(0.76)
                .emission_nits([0.11, 0.085, 0.067]),
            &[],
        )?;
        let ball = RenderObject::new(meshes.create(round(true)?)?, material);
        let shaft = RenderObject::new(meshes.create(round(false)?)?, material);
        prepared.extend([ball, shaft]);
        let mut panels = Vec::new();
        for s in &display.samples {
            let panel = Panel::new(s, meshes, materials)?;
            prepared.push(panel.object);
            panels.push(panel);
        }
        Ok(Self {
            ball,
            shaft,
            panels,
        })
    }

    pub fn update(
        &mut self,
        display: &Display,
        meshes: &mut Meshes,
        out: &mut Vec<RenderObject>,
    ) -> Result<()> {
        for (s, panel) in display.samples.iter().zip(&mut self.panels) {
            let center = match s.cut {
                Cut::Sleeve => -0.89,
                Cut::Fine => 0.07,
                Cut::Skirt => 0.92,
            };
            let origin = if s.cut == Cut::Skirt {
                Vec3::ZERO
            } else {
                display.root.transform_vector(Vec3::X * 0.245)
            };
            let offset = Vec3::X * center - display.root.translation - origin;
            for c in s.body {
                let r = c.radii[0];
                for p in [c.a, c.b] {
                    out.push(
                        self.ball.with_transform(model(
                            Pose3::from_translation(p + offset),
                            Vec3::ONE * r,
                        )),
                    );
                }
                let axis = c.b - c.a;
                let q = Rotation3::from_forward_up(
                    if axis.normalize_or_zero().z().abs() > 0.95 {
                        Vec3::X
                    } else {
                        Vec3::Z
                    },
                    axis,
                )?;
                out.push(self.shaft.with_transform(model(
                    Pose3::new(c.a + offset, q),
                    Vec3::new(r, axis.length(), r),
                )));
            }
            panel.update(s, meshes)?;
            out.push(
                panel
                    .object
                    .with_transform(Transform::IDENTITY.with_translation(offset.into())?),
            );
        }
        Ok(())
    }
}
