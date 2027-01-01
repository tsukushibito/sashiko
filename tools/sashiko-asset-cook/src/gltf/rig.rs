use super::Result;
use glam::{DMat3, DMat4, DQuat, DVec3, Mat4, Vec4};
use gltf::{Document, animation::Property, scene::Transform};
use sashiko_asset::motion::{RestJoint, RestSkeleton, Trs};
use std::collections::HashSet;

pub(super) fn unique(
    names: &mut HashSet<String>,
    name: Option<&str>,
    kind: &str,
    i: usize,
) -> String {
    let base = name
        .filter(|s| !s.trim().is_empty())
        .map_or_else(|| format!("{kind}_{i}"), str::to_owned);
    let mut name = base.clone();
    let mut suffix = 2;
    while !names.insert(name.clone()) {
        name = format!("{base}_{suffix}");
        suffix += 1;
    }
    name
}

#[derive(Clone, Copy)]
pub(super) struct Local {
    pub t: DVec3,
    pub r: DQuat,
    pub s: DVec3,
}
impl Local {
    fn read(transform: Transform, name: &str) -> Result<Self> {
        let Transform::Matrix { matrix } = transform else {
            let (t, r, s) = transform.decomposed();
            return Ok(Self {
                t: t.map(f64::from).into(),
                r: DQuat::from_array(r.map(f64::from)).normalize(),
                s: s.map(f64::from).into(),
            });
        };
        let m = Mat4::from_cols_array_2d(&matrix).as_dmat4();
        let linear = DMat3::from_mat4(m);
        let mut axes = [linear.x_axis, linear.y_axis, linear.z_axis];
        let mut s = DVec3::from_array(axes.map(DVec3::length));
        if linear.determinant() < 0. {
            s.x = -s.x
        }
        // Complete the basis even if one or more scales have collapsed.
        for (i, axis) in axes.iter_mut().enumerate() {
            if s[i] != 0. {
                *axis /= s[i];
            }
        }
        match axes.iter().filter(|v| **v == DVec3::ZERO).count() {
            3 => axes = [DVec3::X, DVec3::Y, DVec3::Z],
            2 => {
                let i = axes.iter().position(|v| *v != DVec3::ZERO).unwrap();
                axes[(i + 1) % 3] = axes[i].any_orthonormal_vector();
            }
            _ => (),
        }
        if let Some(i) = axes.iter().position(|v| *v == DVec3::ZERO) {
            axes[i] = axes[(i + 1) % 3].cross(axes[(i + 2) % 3]);
        }
        let r = DQuat::from_mat3(&DMat3::from_cols(axes[0], axes[1], axes[2])).normalize();
        let local = Self {
            t: m.w_axis.truncate(),
            r,
            s,
        };
        if !local
            .matrix()
            .to_cols_array()
            .into_iter()
            .zip(m.to_cols_array())
            .all(|(a, b)| (a - b).abs() <= 1e-5 * b.abs().max(1.))
        {
            return Err(format!("node {name} has shear and cannot be represented as TRS").into());
        }
        Ok(local)
    }
    fn matrix(self) -> DMat4 {
        DMat4::from_scale_rotation_translation(self.s, self.r, self.t)
    }
    fn encode(self) -> Result<Trs> {
        let t = self.t.as_vec3();
        let r = self.r.as_quat().normalize();
        let s = self.s.as_vec3();
        if !t.is_finite() || !r.is_finite() || !s.is_finite() || s.min_element() <= 0. {
            return Err("unrepresentable joint transform".into());
        }
        Ok(Trs {
            translation: t.into(),
            rotation: r.to_array(),
            scale: s.into(),
        })
    }
}

pub(super) struct Joint {
    pub local: Local,
    parent_basis: DVec3,
    unit: f64,
    pub basis: DVec3,
    pub world: DMat4,
}

impl Joint {
    // The source world transform in metres is world * diag(basis).
    fn normalize(&self, pose: Local, clamped: &mut bool) -> Local {
        let sign = self.local.s.signum();
        let rotation = DMat3::from_diagonal(self.parent_basis.signum())
            * DMat3::from_quat(pose.r)
            * DMat3::from_diagonal(sign * self.basis.signum());
        let mut s = pose.s * sign / self.unit;
        for i in 0..3 {
            if s[i] <= 0. {
                s[i] = 0.001;
                *clamped = true;
            }
        }
        Local {
            t: self.parent_basis * pose.t,
            r: DQuat::from_mat3(&rotation).normalize(),
            s,
        }
    }
    pub fn sample(&self, pose: Local, clamped: &mut bool) -> Result<Trs> {
        self.normalize(pose, clamped).encode()
    }
}

pub(super) struct Rig {
    pub rest: RestSkeleton,
    pub joints: Vec<Joint>,
    pub indices: Vec<Option<usize>>,
    pub nearest: Vec<Option<usize>>,
}
pub(super) struct Scene {
    pub order: Vec<usize>,
    pub transforms: Vec<Mat4>,
    pub rig: Rig,
}

impl Scene {
    pub fn read(document: &Document, scale: f64, notes: &mut Vec<String>) -> Result<Self> {
        let scene = document
            .default_scene()
            .or_else(|| document.scenes().next())
            .ok_or("missing scene")?;
        let nodes: Vec<_> = document.nodes().collect();
        let mut stack: Vec<_> = scene.nodes().map(|n| (n.index(), None)).collect();
        stack.reverse();
        let mut parents = vec![None; nodes.len()];
        let mut visited = vec![false; nodes.len()];
        let mut order = Vec::new();
        let mut required = vec![false; nodes.len()];
        for a in document.animations() {
            for c in a.channels() {
                if c.target().property() != Property::MorphTargetWeights {
                    required[c.target().node().index()] = true;
                }
            }
        }
        while let Some((i, parent)) = stack.pop() {
            if std::mem::replace(&mut visited[i], true) {
                return Err(format!("repeated or cyclic node {i}").into());
            }
            parents[i] = parent;
            order.push(i);
            if nodes[i].mesh().is_some()
                && let Some(skin) = nodes[i].skin()
            {
                for j in skin.joints() {
                    required[j.index()] = true
                }
            }
            let children: Vec<_> = nodes[i].children().map(|n| (n.index(), Some(i))).collect();
            stack.extend(children.into_iter().rev());
        }
        for &i in order.iter().rev() {
            if required[i]
                && let Some(p) = parents[i]
            {
                required[p] = true
            }
        }
        let mut rig = Rig {
            rest: RestSkeleton { joints: Vec::new() },
            joints: Vec::new(),
            indices: vec![None; nodes.len()],
            nearest: vec![None; nodes.len()],
        };
        let mut transforms = vec![Mat4::IDENTITY; nodes.len()];
        let mut names = HashSet::new();
        for &i in &order {
            let node = &nodes[i];
            let parent = parents[i];
            let local = Mat4::from_cols_array_2d(&node.transform().matrix());
            let transform = parent.map_or_else(
                || Mat4::from_scale(glam::Vec3::splat(scale as f32)),
                |p| transforms[p],
            ) * local;
            if !transform.is_finite() || transform.row(3) != Vec4::W {
                return Err(format!("node {i} has invalid affine transform").into());
            }
            transforms[i] = transform;
            rig.nearest[i] = parent.and_then(|p| rig.nearest[p]);
            if !required[i] {
                continue;
            }
            let name = unique(&mut names, node.name(), "node", i);
            let local = Local::read(node.transform(), &name)?;
            let parent = rig.nearest[i];
            let parent_basis = parent.map_or(DVec3::splat(scale), |p| rig.joints[p].basis);
            let abs = local.s.abs();
            let unit = if abs.min_element() > 0.
                && abs.max_element() - abs.min_element() <= 1e-5 * abs.max_element()
            {
                abs.x
            } else {
                1.
            };
            let mut basis = parent_basis.abs() * unit;
            basis.x *= parent_basis.x.signum() * local.s.signum().element_product();
            let mut joint = Joint {
                local,
                parent_basis,
                unit,
                basis,
                world: DMat4::IDENTITY,
            };
            let mut clamped = false;
            let normalized = joint.normalize(local, &mut clamped);
            if clamped {
                notes.push(format!("Clamped zero rest scale on node {name}."));
            }
            joint.world =
                parent.map_or(DMat4::IDENTITY, |p| rig.joints[p].world) * normalized.matrix();
            if !joint.world.inverse().is_finite() || !joint.world.as_mat4().inverse().is_finite() {
                return Err(format!("non-invertible rig node {name}").into());
            }
            transforms[i] = (joint.world * DMat4::from_scale(basis)).as_mat4();
            rig.indices[i] = Some(rig.joints.len());
            rig.nearest[i] = rig.indices[i];
            rig.joints.push(joint);
            rig.rest.joints.push(RestJoint {
                name,
                parent,
                local: normalized.encode()?,
            });
        }
        Ok(Self {
            order,
            transforms,
            rig,
        })
    }
}
