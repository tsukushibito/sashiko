use super::{
    Result,
    accessor::{self, Reader},
    material::SourceMaterial,
};
use crate::geometry::{Surface, Tangents};
use glam::Vec3;
use gltf::{
    Primitive, Semantic,
    accessor::{DataType, Dimensions},
    mesh::Mode,
};
use sashiko_asset::skin::Influence;
use sha2::{Digest, Sha256};

pub(super) fn hash_inputs(
    primitive: Primitive<'_>,
    buffers: &[Vec<u8>],
    hash: &mut Sha256,
) -> Result<()> {
    hash.update([primitive.mode() as u8]);
    for (semantic, a) in primitive.attributes() {
        hash.update(format!("{semantic:?}").as_bytes());
        Reader::new(a, buffers)?.hash(hash);
    }
    if let Some(a) = primitive.indices() {
        Reader::new(a, buffers)?.hash(hash);
    }
    for target in primitive.morph_targets() {
        for a in [target.positions(), target.normals(), target.tangents()] {
            hash.update([a.is_some().into()]);
            if let Some(a) = a {
                Reader::new(a, buffers)?.hash(hash);
            }
        }
    }
    Ok(())
}

pub(super) fn indices(p: &Primitive<'_>, buffers: &[Vec<u8>], count: usize) -> Result<Vec<u32>> {
    let raw: Vec<u32> = if let Some(a) = p.indices() {
        if !matches!(a.data_type(), DataType::U8 | DataType::U16 | DataType::U32) || a.normalized()
        {
            return Err("invalid triangle index accessor".into());
        }
        accessor::read::<1>(a, buffers, Dimensions::Scalar)?
            .into_iter()
            .map(|[v]| v as u32)
            .collect()
    } else {
        (0..u32::try_from(count)?).collect()
    };
    if raw.len() < 3 || raw.iter().any(|&i| i as usize >= count) {
        return Err("incomplete or out-of-range triangle indices".into());
    }
    match p.mode() {
        Mode::Triangles if raw.len().is_multiple_of(3) => Ok(raw),
        Mode::TriangleFan => Ok(raw[1..]
            .windows(2)
            .flat_map(|w| [raw[0], w[0], w[1]])
            .collect()),
        Mode::TriangleStrip => Ok(raw
            .windows(3)
            .enumerate()
            .flat_map(|(i, w)| [w[i % 2], w[1 - i % 2], w[2]])
            .collect()),
        _ => Err("expected complete triangles".into()),
    }
}

fn floats<const N: usize>(
    a: gltf::Accessor<'_>,
    buffers: &[Vec<u8>],
    dims: Dimensions,
) -> Result<Vec<[f32; N]>> {
    Ok(accessor::read::<N>(a, buffers, dims)?
        .into_iter()
        .map(|v| v.map(|x| x as f32))
        .collect())
}

fn corners<T: Copy>(values: &[T], indices: &[u32]) -> Vec<T> {
    indices.iter().map(|&i| values[i as usize]).collect()
}

fn add_delta<const N: usize>(
    values: &mut [[f32; N]],
    a: gltf::Accessor<'_>,
    buffers: &[Vec<u8>],
    weight: f32,
) -> Result<()> {
    if a.count() != values.len() {
        return Err("mismatched morph target count".into());
    }
    for (value, delta) in values
        .iter_mut()
        .zip(floats::<3>(a, buffers, Dimensions::Vec3)?)
    {
        for (v, d) in value.iter_mut().zip(delta) {
            *v += weight * d;
        }
    }
    Ok(())
}

pub(super) fn read(
    p: &Primitive<'_>,
    buffers: &[Vec<u8>],
    material: &SourceMaterial,
    morph: &[f32],
    mut influences: Vec<Influence>,
    notes: &mut Vec<String>,
) -> Result<Surface> {
    let mut positions = floats::<3>(
        p.get(&Semantic::Positions).ok_or("missing POSITION")?,
        buffers,
        Dimensions::Vec3,
    )?;
    let count = positions.len();
    let mut indices = indices(p, buffers, count)?;
    for (semantic, a) in p.attributes() {
        if a.count() != count {
            return Err(format!("mismatched {semantic:?} count").into());
        }
        match semantic {
            Semantic::Colors(set) => {
                let white = match a.dimensions() {
                    Dimensions::Vec3 => accessor::read::<3>(a, buffers, Dimensions::Vec3)?
                        .iter()
                        .all(|v| *v == [1.; 3]),
                    Dimensions::Vec4 => accessor::read::<4>(a, buffers, Dimensions::Vec4)?
                        .iter()
                        .all(|v| *v == [1.; 4]),
                    _ => return Err("invalid color dimensions".into()),
                };
                if !white {
                    notes.push(format!("Ignored non-white COLOR_{set}."));
                }
            }
            Semantic::TexCoords(set)
                if set != material.sets[0] && (!material.uv1 || set != material.sets[1]) =>
            {
                notes.push(format!("Ignored TEXCOORD_{set}."));
            }
            Semantic::Extras(name) => notes.push(format!("Ignored attribute _{name}.")),
            _ => (),
        }
    }
    let uv = |set| {
        p.get(&Semantic::TexCoords(set))
            .map(|a| floats::<2>(a, buffers, Dimensions::Vec2))
            .transpose()
            .map(|v| v.unwrap_or_else(|| vec![[0.; 2]; count]))
    };
    let mut uvs = uv(material.sets[0])?;
    let mut secondary = material.uv1.then(|| uv(material.sets[1])).transpose()?;
    let mut normals = p
        .get(&Semantic::Normals)
        .map(|a| floats::<3>(a, buffers, Dimensions::Vec3))
        .transpose()?;
    let mut tangents = match p.get(&Semantic::Tangents) {
        Some(_) if normals.is_none() => {
            notes.push("Ignored tangents without NORMAL.".into());
            None
        }
        Some(a) => Some(floats::<4>(a, buffers, Dimensions::Vec4)?),
        None => None,
    };
    for (i, target) in p.morph_targets().enumerate() {
        let weight = morph.get(i).copied().unwrap_or(0.);
        if weight == 0. {
            continue;
        }
        if let Some(a) = target.positions() {
            add_delta(&mut positions, a, buffers, weight)?;
        }
        if let (Some(v), Some(a)) = (&mut normals, target.normals()) {
            add_delta(v, a, buffers, weight)?;
        }
        if let (Some(v), Some(a)) = (&mut tangents, target.tangents()) {
            add_delta(v, a, buffers, weight)?;
        }
    }
    let missing = normals.is_none();
    let mut normals: Vec<_> = normals
        .unwrap_or_else(|| vec![[0.; 3]; count])
        .into_iter()
        .map(|n| Vec3::from(n).normalize_or_zero())
        .collect();
    let bad = normals.iter().filter(|&&n| n == Vec3::ZERO).count();
    if bad != 0 {
        if missing {
            notes.push("Generated flat normals for missing NORMAL.".into());
        } else {
            notes.push(format!("Rebuilt {bad} degenerate normals."));
        }
        // Split only at corners with different final attributes during deduplication.
        positions = corners(&positions, &indices);
        normals = corners(&normals, &indices);
        uvs = corners(&uvs, &indices);
        secondary = secondary.map(|v| corners(&v, &indices));
        tangents = tangents.map(|v| corners(&v, &indices));
        if !influences.is_empty() {
            influences = corners(&influences, &indices);
        }
        for (p, n) in positions
            .as_chunks::<3>()
            .0
            .iter()
            .zip(normals.as_chunks_mut::<3>().0)
        {
            let a = Vec3::from(p[0]);
            let face = (Vec3::from(p[1]) - a)
                .cross(Vec3::from(p[2]) - a)
                .try_normalize()
                .unwrap_or(Vec3::Z);
            for v in n {
                if *v == Vec3::ZERO {
                    *v = face;
                }
            }
        }
        indices = (0..u32::try_from(positions.len())?).collect();
    }
    if let Some(t) = &tangents {
        let invalid = t
            .iter()
            .zip(&normals)
            .filter(|(a, n)| {
                let v = Vec3::new(a[0], a[1], a[2]);
                a[3].abs() != 1. || v.cross(**n).length_squared() < 1e-12
            })
            .count();
        if invalid > 0 {
            notes.push(format!(
                "Regenerated tangents for {invalid} degenerate values."
            ));
            tangents = None;
        }
    }
    let generated = if material.tangent_uv1 {
        Tangents::GenerateGltfUv1
    } else {
        Tangents::GenerateGltf
    };
    Ok(Surface {
        positions,
        normals,
        uvs,
        secondary,
        tangents: tangents.map_or(generated, Tangents::Authored),
        indices,
        influences,
    })
}
