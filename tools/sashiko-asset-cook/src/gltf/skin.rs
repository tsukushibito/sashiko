use super::{Result, accessor, rig::Rig};
use crate::geometry::{Cooked, Surface};
use glam::{DMat4, Mat4};
use gltf::{
    Primitive, Semantic,
    accessor::{DataType, Dimensions},
};
use sashiko_asset::{Digest, MeshBlob, SkinBlob, skin::Influence};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

const LIMIT: usize = 128;
const FIRST: Influence = Influence {
    joints: [0; 4],
    weights: [1., 0., 0., 0.],
};

pub(super) fn influences(
    p: &Primitive<'_>,
    buffers: &[Vec<u8>],
    count: usize,
    joints: usize,
    notes: &mut Vec<String>,
) -> Result<Vec<Influence>> {
    let mut sets = Vec::new();
    for (semantic, a) in p.attributes() {
        if let Semantic::Weights(n) = semantic
            && p.get(&Semantic::Joints(n)).is_none()
        {
            return Err(format!("missing JOINTS_{n}").into());
        }
        let Semantic::Joints(n) = semantic else {
            continue;
        };
        let w = p
            .get(&Semantic::Weights(n))
            .ok_or_else(|| format!("missing WEIGHTS_{n}"))?;
        if a.count() != count
            || w.count() != count
            || a.normalized()
            || !matches!(a.data_type(), DataType::U8 | DataType::U16)
        {
            return Err(format!("invalid skin attributes for set {n}").into());
        }
        sets.push((
            n,
            accessor::read::<4>(a, buffers, Dimensions::Vec4)?,
            accessor::read::<4>(w, buffers, Dimensions::Vec4)?,
        ));
    }
    sets.sort_by_key(|s| s.0);
    let mut empty = 0;
    let mut reduced = 0;
    let mut merged: Vec<(u16, f64)> = Vec::new();
    let mut out = Vec::new();
    out.try_reserve_exact(count)?;
    for i in 0..count {
        merged.clear();
        for (_, indices, weights) in &sets {
            for (index, w) in indices[i].into_iter().zip(weights[i]) {
                if w == 0. {
                    continue;
                }
                let j = index as u16;
                if w < 0. || usize::from(j) >= joints {
                    return Err("invalid joint index or weight".into());
                }
                if let Some((_, value)) = merged.iter_mut().find(|v| v.0 == j) {
                    *value += w
                } else {
                    merged.push((j, w))
                }
            }
        }
        if merged.is_empty() {
            empty += 1;
            out.push(FIRST);
            continue;
        }
        merged.sort_by(|a, b| b.1.total_cmp(&a.1));
        if merged.len() > 4 {
            reduced += 1;
            merged.truncate(4);
        }
        let total = merged.iter().map(|v| v.1).sum::<f64>();
        let mut influence = Influence::default();
        for (k, &(j, w)) in merged.iter().enumerate() {
            influence.joints[k] = j;
            influence.weights[k] = (w / total) as f32;
        }
        out.push(influence);
    }
    if empty > 0 {
        notes.push(format!(
            "Attached {empty} vertices without weights to the first joint."
        ));
    }
    if reduced > 0 {
        notes.push(format!("Reduced {reduced} vertices to four influences."));
    }
    Ok(out)
}

fn used(v: &Influence) -> impl Iterator<Item = u16> {
    v.joints
        .into_iter()
        .zip(v.weights)
        .filter_map(|(j, w)| (w > 0.).then_some(j))
}

pub(super) struct Binding {
    pub transform: Mat4,
    palette: Vec<(usize, DMat4)>,
}

impl Binding {
    pub fn read(
        node: gltf::Node<'_>,
        rig: &Rig,
        buffers: &[Vec<u8>],
        surface: &mut Surface,
        transform: Mat4,
    ) -> Result<Self> {
        let Some(skin) = node.skin() else {
            let mut palette = Vec::new();
            if let Some(j) = rig.nearest[node.index()] {
                palette.push((j, rig.joints[j].world.inverse()));
                surface.influences = vec![FIRST; surface.positions.len()];
            }
            return Ok(Self { transform, palette });
        };
        let joints: Vec<_> = skin
            .joints()
            .map(|n| rig.indices[n.index()].ok_or("skin joint outside selected scene"))
            .collect::<std::result::Result<_, _>>()?;
        if joints.is_empty() {
            return Err("empty skin".into());
        }
        let binds = skin
            .inverse_bind_matrices()
            .map(|a| accessor::read::<16>(a, buffers, Dimensions::Mat4))
            .transpose()?;
        if binds.as_ref().is_some_and(|v| v.len() < joints.len()) {
            return Err("missing inverse bind matrices".into());
        }
        let mut palette = Vec::new();
        let mut transform = None;
        let slots: BTreeSet<_> = surface
            .indices
            .iter()
            .flat_map(|&i| used(&surface.influences[i as usize]))
            .map(usize::from)
            .collect();
        for (i, j) in joints.into_iter().enumerate() {
            let ibm = binds
                .as_ref()
                .map_or(DMat4::IDENTITY, |m| DMat4::from_cols_array(&m[i]));
            let joint = &rig.joints[j];
            let bind = DMat4::from_scale(joint.basis) * ibm;
            if transform.is_none() && slots.contains(&i) {
                let b = joint.world * bind;
                if b.inverse().is_finite() {
                    transform = Some(b);
                }
            }
            palette.push((j, bind));
        }
        let b = transform.ok_or("no invertible used bind transform")?;
        let inverse = b.inverse();
        for (_, bind) in &mut palette {
            *bind *= inverse;
        }
        Ok(Self {
            transform: b.as_mat4(),
            palette,
        })
    }

    pub fn draws(&self, surface: &Surface) -> Vec<Draw> {
        let mut draws = Vec::new();
        let mut slots = BTreeSet::new();
        let mut start = 0;
        if !self.palette.is_empty() {
            for (t, triangle) in surface.indices.as_chunks::<3>().0.iter().enumerate() {
                let joints = || {
                    triangle
                        .iter()
                        .flat_map(|&i| used(&surface.influences[i as usize]))
                };
                if slots.len() + 12 > LIMIT {
                    let extra: BTreeSet<_> = joints().filter(|j| !slots.contains(j)).collect();
                    if slots.len() + extra.len() > LIMIT {
                        draws.push(Draw {
                            range: start..3 * t,
                            slots: std::mem::take(&mut slots),
                        });
                        start = 3 * t;
                    }
                }
                slots.extend(joints());
            }
        }
        draws.push(Draw {
            range: start..surface.indices.len(),
            slots,
        });
        draws
    }
}
pub(super) struct Draw {
    range: Range<usize>,
    slots: BTreeSet<u16>,
}
impl Draw {
    pub fn palette(&self, binding: &Binding, skeleton: Digest) -> Result<SkinBlob> {
        let mut joints = Vec::new();
        let mut inverse_bind = Vec::new();
        for &slot in &self.slots {
            let (j, m) = binding.palette[usize::from(slot)];
            let matrix = m.as_mat4();
            if !matrix.row(3).abs_diff_eq(glam::Vec4::W, 1e-6) || !matrix.inverse().is_finite() {
                return Err(format!("invalid inverse bind at joint {j}").into());
            }
            joints.push(u32::try_from(j)?);
            inverse_bind.push(std::array::from_fn(|i| matrix.row(i).to_array()));
        }
        Ok(SkinBlob {
            skeleton,
            influences: Vec::new(),
            joints,
            inverse_bind,
        })
    }

    pub fn extract(&self, cooked: &Cooked) -> Result<Cooked> {
        let mut vertices = Vec::new();
        let mut influences = Vec::new();
        let mut indices = Vec::new();
        let mut remap = HashMap::new();
        let slots: HashMap<_, _> = self
            .slots
            .iter()
            .enumerate()
            .map(|(i, &slot)| (slot, i as u16))
            .collect();
        for &index in &cooked.mesh.indices[self.range.clone()] {
            let next = u32::try_from(vertices.len())?;
            indices.push(*remap.entry(index).or_insert_with(|| {
                vertices.push(cooked.mesh.vertices[index as usize]);
                let mut v = cooked.influences[index as usize];
                for k in 0..4 {
                    v.joints[k] = if v.weights[k] > 0. {
                        slots[&v.joints[k]]
                    } else {
                        0
                    };
                }
                influences.push(v);
                next
            }));
        }
        Ok(Cooked {
            mesh: MeshBlob { vertices, indices },
            influences,
        })
    }
}
