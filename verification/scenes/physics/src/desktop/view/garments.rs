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
    fn new(
        sample: &Sample,
        meshes: &mut Meshes,
        materials: &mut Materials,
        surface: bool,
    ) -> Result<Self> {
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
        let color = if surface {
            [0.95, 0.24, 0.045]
        } else if sample.cut == Cut::Skirt {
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

    fn update(&mut self, s: &Sample, positions: &[Vec3], meshes: &mut Meshes) -> Result<()> {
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
                let next = if s.cut.strip() && i % cols == cols - 1 {
                    i - 1
                } else {
                    i / cols * cols + (i + 1) % cols
                };
                let sign = if next < i && s.cut.strip() { -1. } else { 1. };
                let along = if i + cols < positions.len() {
                    i + cols
                } else {
                    i - cols
                };
                let axis = (self.rest[next] - self.rest[i]) * sign;
                let n =
                    axis.cross(self.rest[along] - self.rest[i]) * if along > i { 1. } else { -1. };
                let old = Rotation3::from_forward_up(axis, n)?;
                let [x, y, z, w] = old.into();
                let new = Rotation3::from_forward_up(
                    (positions[next] - positions[i]) * sign,
                    self.normals[i],
                )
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

fn rod(a: Vec3, b: Vec3, radius: f32) -> Result<Transform> {
    let axis = b - a;
    let q = Rotation3::from_forward_up(
        if axis.normalize_or_zero().z().abs() > 0.95 {
            Vec3::X
        } else {
            Vec3::Z
        },
        axis,
    )?;
    Ok(model(
        Pose3::new(a, q),
        Vec3::new(radius, axis.length(), radius),
    ))
}

pub(super) struct Garments {
    ball: RenderObject,
    shaft: RenderObject,
    guide: RenderObject,
    panels: Vec<Panel>,
    surface: Panel,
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
            let panel = Panel::new(s, meshes, materials, false)?;
            prepared.push(panel.object);
            panels.push(panel);
        }
        let surface = Panel::new(&display.samples[3], meshes, materials, true)?;
        let mut guide = RenderObject::new(shaft.mesh, surface.object.material);
        guide.casts_shadow = false;
        prepared.extend([surface.object, guide]);
        Ok(Self {
            surface,
            ball,
            shaft,
            guide,
            panels,
        })
    }

    pub fn update(
        &mut self,
        display: &Display,
        meshes: &mut Meshes,
        out: &mut Vec<RenderObject>,
    ) -> Result<()> {
        let active = display.active();
        let strip = &display.samples[active.start];
        let reference = if strip.cut.strip() {
            self.surface.update(strip, &strip.targets, meshes)?;
            Some((strip, None))
        } else {
            None
        };
        let samples = display.samples[active.clone()]
            .iter()
            .zip(self.panels[active].iter_mut().map(Some));
        for (s, panel) in reference.into_iter().chain(samples) {
            let center = match s.cut {
                Cut::Sleeve => -0.89,
                Cut::Fine => 0.07,
                Cut::Skirt | Cut::Backstop => 0.92,
                Cut::Plain if panel.is_none() => -0.92,
                Cut::Plain => 0.,
            };
            let origin = if s.cut == Cut::Skirt || s.cut.strip() {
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
                out.push(
                    self.shaft
                        .with_transform(rod(c.a + offset, c.b + offset, r)?),
                );
            }
            if s.cut == Cut::Plain && panel.is_some() {
                // A solid overlay would completely hide the unconstrained hem.
                let cols = s.cut.dimensions().0;
                for (i, &p) in s.targets.iter().enumerate() {
                    let mut line = |j: usize| -> Result<()> {
                        out.push(self.guide.with_transform(rod(
                            p + offset,
                            s.targets[j] + offset,
                            0.002,
                        )?));
                        Ok(())
                    };
                    if i % cols > 0 {
                        line(i - 1)?;
                    }
                    if i >= cols {
                        line(i - cols)?;
                    }
                }
            } else if s.cut.strip() {
                // Draw the reference just behind the cloth to avoid coplanar faces.
                let surface = offset - Vec3::Z * 0.002;
                out.push(
                    self.surface
                        .object
                        .with_transform(Transform::IDENTITY.with_translation(surface.into())?),
                );
            }
            if let Some(panel) = panel {
                panel.update(s, s.cloth.positions(), meshes)?;
                out.push(
                    panel
                        .object
                        .with_transform(Transform::IDENTITY.with_translation(offset.into())?),
                );
            }
        }
        Ok(())
    }
}
