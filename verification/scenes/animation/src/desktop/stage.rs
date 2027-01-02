//! Study floor, live rig overlay and authoring guides, all ordinary PBR instances.
use super::{Mode, Player, Result};
use crate::{
    lab::{Actor, Bank, WALL_CENTER, WALL_HALF},
    trial,
};
use sashiko::{
    math::{Pose3, Rotation3, Vec3},
    space::OrbitView,
};
use sashiko_renderer_pbr::{
    material::{Materials, graph as ir},
    mesh::{MeshData, Meshes},
    pbr::{PbrVertex, Transform},
    scene::RenderObject,
    view::{CameraView, ViewId},
};
use std::f32::consts::TAU;

/// 51 floor pieces plus the larger of a pair of rigs and a warp trial.
/// The latter needs room for both trajectories, a target and an obstacle.
pub fn capacity(bank: &Bank) -> usize {
    let joints = bank
        .sets
        .each_ref()
        .map(|set| set.rig().skeleton().joint_count());
    let pair = (joints[0] + joints[1]).max(joints[2] + joints[3]);
    51 + (pair * 2 + 2 * (1 + 2 + 4)).max(2 * joints[1] + 2 * bank.path_capacity + 16)
}

struct Joint {
    parent: Option<usize>,
    mapped: bool,
}
type Draws = Vec<RenderObject>;

pub(super) fn view(player: &Player<'_>, extent: [u32; 2]) -> Result<CameraView> {
    let (target, d, yaw, pitch, range) = if let Some(p) = &player.preview {
        let d = p.distance(extent);
        // The renderer caps cascades at the far plane. Refit on every wheel
        // step, allowing for a target joint on the front of the model.
        let range = if p.distance.is_some() {
            [(d * 0.01).min(0.02), d + 2. * p.radius]
        } else {
            [d * 0.01, d * 4.]
        };
        (p.target(), d, player.yaw, player.pitch, range)
    } else {
        let (target, distance, yaw, pitch) = match player.lab.mode {
            Mode::Human => (Vec3::Y * 0.87, 6.43, 0., 0.12),
            Mode::Quadruped => (Vec3::Y * 0.48, 5.94, 0., 0.16),
            Mode::Target => {
                let z = if player.lab.index == 2 { 0. } else { 1.04 };
                (Vec3::new(0., 0.77, z), 6.66, 2.08 + player.yaw, 0.26)
            }
        };
        let d = distance * (16. / 9. * extent[1] as f32 / extent[0] as f32).max(1.);
        (target, d, yaw, pitch + player.pitch, [0.06, 50.])
    };
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let forward = Vec3::new(-sy * cp, -sp, -cy * cp);
    let orbit = OrbitView {
        eye: target - forward * d,
        forward,
    };
    let fov = player
        .preview
        .as_ref()
        .map_or(super::DEFAULT_FOV, |p| p.fov);
    orbit.view(ViewId(0), extent, fov, range)
}

fn basis(p: Vec3, x: Vec3, y: Vec3, z: Vec3) -> Transform {
    let cols = [x, y, z, p].map(Vec3::to_array);
    Transform::new(std::array::from_fn(|i| cols.map(|v| v[i]))).unwrap()
}

fn model(pose: Pose3, scale: Vec3) -> Transform {
    let r = pose.rotation;
    basis(
        pose.translation,
        r.rotate_vector(Vec3::X) * scale.x(),
        r.rotate_vector(Vec3::Y) * scale.y(),
        r.rotate_vector(Vec3::Z) * scale.z(),
    )
}

fn cube() -> Result<MeshData> {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for (normal, u) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::Z, Vec3::X)] {
        for n in [normal, -normal] {
            let v = n.cross(u);
            let i = vertices.len() as u32;
            let [x, y, z] = u.to_array();
            for (a, b) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
                vertices.push(PbrVertex::new(
                    (n + u * a + v * b).into(),
                    n.into(),
                    [x, y, z, 1.],
                    [0.; 2],
                )?);
            }
            indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
        }
    }
    Ok(MeshData::surface(&vertices, &indices)?)
}

fn ring(inner: f32) -> Result<MeshData> {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for i in 0..=80 {
        let (x, z) = (TAU * i as f32 / 80.).sin_cos();
        for r in [inner, 1.] {
            vertices.push(PbrVertex::new(
                [x * r, 0., z * r],
                [0., 1., 0.],
                [1., 0., 0., 1.],
                [0.; 2],
            )?);
        }
        if i < 80 {
            let j = 2 * i;
            indices.extend([j, j + 1, j + 2, j + 1, j + 3, j + 2]);
        }
    }
    Ok(MeshData::surface(&vertices, &indices)?)
}

pub(super) struct Stage {
    links: [Vec<Joint>; 4],
    floor: RenderObject,
    grid: RenderObject,
    stand: RenderObject,
    rim: [RenderObject; 2],
    lines: [RenderObject; 3],
    contact: RenderObject,
    stone: RenderObject,
    wall: RenderObject,
}

fn block(out: &mut Draws, object: RenderObject, p: Vec3, size: Vec3) {
    out.push(object.with_transform(model(Pose3::from_translation(p), size)));
}

fn line(out: &mut Draws, object: RenderObject, a: Vec3, b: Vec3, radius: f32) {
    let z = (b - a) * 0.5;
    if z.length() < 0.00001 {
        return;
    }
    let up = if z.y().abs() < z.length() * 0.95 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let x = up.cross(z).normalize_or_zero();
    let y = z.cross(x).normalize_or_zero();
    out.push(object.with_transform(basis((a + b) * 0.5, x * radius, y * radius, z)));
}

impl Stage {
    pub fn new(
        bank: &Bank,
        meshes: &mut Meshes,
        materials: &mut Materials,
        prepared: &mut Draws,
    ) -> Result<Self> {
        let mut links = std::array::from_fn(|_| Vec::new());
        for (set, skeleton) in bank.sets.iter().zip(&mut links) {
            let body = set.chain("body")?[0];
            for (i, &parent) in set.rig().skeleton().parents().iter().enumerate() {
                skeleton.push(Joint {
                    parent: parent.filter(|_| i != body),
                    mapped: set.chains().any(|(_, joints)| joints.contains(&i)),
                });
            }
        }
        let unit = meshes.create(cube()?)?;
        let disc = meshes.create(ring(0.001)?)?;
        let ring = meshes.create(ring(0.992)?)?;
        let mut paint = |mesh, [r, g, b]: [f32; 3], glow, shadow| -> Result<_> {
            let p = ir::Material::dielectric()
                .base_color([r, g, b])
                .roughness(0.85)
                .emission_nits([r * glow, g * glow, b * glow])
                .with_coverage(ir::Coverage {
                    double_sided: true,
                    ..Default::default()
                });
            let mut object = RenderObject::new(mesh, materials.create_pbr(p, &[])?);
            object.casts_shadow = shadow;
            prepared.push(object);
            Ok(object)
        };
        let gold = [0.89, 0.45, 0.09];
        let mint = [0.04, 0.77, 0.69];
        Ok(Self {
            links,
            floor: paint(unit, [0.038, 0.058, 0.085], 0.49, false)?,
            grid: paint(unit, [0.064, 0.091, 0.124], 0.64, false)?,
            stand: paint(disc, [0.10, 0.135, 0.17], 0.24, false)?,
            rim: [
                paint(ring, gold, 0.9, false)?,
                paint(ring, mint, 0.9, false)?,
            ],
            lines: [
                paint(unit, gold, 1.3, false)?,
                paint(unit, mint, 1.3, false)?,
                paint(unit, [0.74, 0.81, 0.9], 0.65, false)?,
            ],
            contact: paint(disc, [0.45, 0.93, 0.12], 0.85, false)?,
            stone: paint(unit, [0.22, 0.28, 0.34], 0.15, true)?,
            wall: paint(unit, [0.74, 0.095, 0.045], 0.25, true)?,
        })
    }

    pub fn floor(&self, out: &mut Draws) {
        block(out, self.floor, -Vec3::Y * 0.062, Vec3::new(10., 0.05, 10.));
        for k in -12..=12 {
            let d = k as f32 * 0.5;
            block(
                out,
                self.grid,
                Vec3::new(d, -0.012, 0.),
                Vec3::new(0.0016, 0.001, 6.),
            );
            block(
                out,
                self.grid,
                Vec3::new(0., -0.012, d),
                Vec3::new(6., 0.001, 0.0016),
            );
        }
    }

    pub fn actor(
        &self,
        player: &Player<'_>,
        view: CameraView,
        index: usize,
        out: &mut Draws,
    ) -> Result<Transform> {
        let actor = &player.lab.actors[index];
        let side = index % 2;
        let pose = if let Some(t) = &player.lab.trial {
            for path in player.lab.paths.windows(2) {
                for (i, (from, to)) in path[0].into_iter().zip(path[1]).enumerate() {
                    let lift = Vec3::Y * (0.005 + 0.004 * i as f32);
                    line(out, self.lines[i], from + lift, to + lift, 0.009);
                }
            }
            self.target(out, t, player.lab.wall);
            actor.root
        } else {
            let (space, yaw, radius) = if player.lab.mode == Mode::Quadruped {
                (1.23, 1.18, 1.08)
            } else {
                (1.23, 0.44, 0.79)
            };
            let p = Vec3::X * (if side == 0 { -space } else { space });
            let pose = Pose3::new(p, Rotation3::from_axis_angle(Vec3::Y, yaw + player.yaw)?);
            block(out, self.stand, p - Vec3::Y * 0.006, Vec3::ONE * radius);
            block(out, self.rim[side], p - Vec3::Y * 0.004, Vec3::ONE * radius);
            for foot in actor.feet.feet().filter(|f| f.target.is_some()) {
                let point = pose.transform_point(foot.sole - actor.root.translation);
                block(
                    out,
                    self.contact,
                    point + Vec3::Y * 0.002,
                    Vec3::ONE * 0.065,
                );
            }
            pose
        };
        if player.bones {
            self.skeleton(out, actor, pose, view.camera.eye().into(), index);
        }
        Ok(model(pose, Vec3::ONE))
    }

    fn skeleton(&self, out: &mut Draws, actor: &Actor<'_>, pose: Pose3, eye: Vec3, index: usize) {
        // Move the diagnostics along camera rays, keeping the projected shape
        // while allowing bones inside the skin to remain visible.
        let point = |i| eye + (pose.transform_point(actor.joint(i)) - eye) * 0.42;
        for (i, &Joint { parent, mapped }) in self.links[index].iter().enumerate() {
            let size = if mapped { 0.0045 } else { 0.0016 };
            let color = if mapped { index % 2 } else { 2 };
            if let Some(parent) = parent {
                line(out, self.lines[color], point(parent), point(i), size);
            }
            if mapped {
                block(out, self.lines[2], point(i), Vec3::ONE * 0.007);
            }
        }
    }

    fn target(&self, out: &mut Draws, t: &trial::Trial<'_>, wall: bool) {
        let goal = trial::frame(t.goal);
        let center = goal.translation;
        let facing = goal.rotation.rotate_vector(Vec3::Z);
        let left = goal.rotation.rotate_vector(Vec3::X);
        block(out, self.rim[1], center, Vec3::ONE * 0.29);
        let tip = center + facing * 0.50;
        for k in [-1., 1.] {
            line(
                out,
                self.lines[1],
                tip,
                tip - facing * 0.12 + left * (k * 0.065),
                0.012,
            );
        }
        line(out, self.lines[1], center, tip, 0.008);
        if let Some(stone) = t.stone {
            let origin = Vec3::new(stone.x(), 0.72, stone.z()) + facing * 0.17;
            out.push(self.stone.with_transform(model(
                Pose3::new(origin, goal.rotation),
                Vec3::new(0.24, 0.72, 0.14),
            )));
            for (y, size) in [
                (0.08, Vec3::new(0.35, 0.08, 0.25)),
                (0.19, Vec3::new(0.29, 0.04, 0.19)),
                (1.46, Vec3::new(0.27, 0.03, 0.17)),
            ] {
                let p = Vec3::new(origin.x(), y, origin.z());
                out.push(
                    self.stone
                        .with_transform(model(Pose3::new(p, goal.rotation), size)),
                );
            }
            out.push(self.lines[1].with_transform(model(
                Pose3::new(origin + Vec3::Y * 0.33, goal.rotation),
                Vec3::new(0.243, 0.011, 0.143),
            )));
            out.push(self.lines[1].with_transform(model(
                Pose3::new(stone, goal.rotation),
                Vec3::new(0.075, 0.075, 0.035),
            )));
        }
        if wall {
            block(out, self.wall, WALL_CENTER, WALL_HALF);
        }
        for (i, root) in [t.nominal, t.actual].into_iter().enumerate() {
            let frame = trial::frame(root);
            let base = frame.translation + Vec3::Y * 0.014;
            let size = if i == 0 { 0.016 } else { 0.01 };
            line(
                out,
                self.lines[i],
                base,
                base + frame.rotation.rotate_vector(Vec3::Z) * 0.36,
                size,
            );
            if i == 0 {
                block(out, self.rim[i], base, Vec3::ONE * 0.21);
            }
        }
    }
}
