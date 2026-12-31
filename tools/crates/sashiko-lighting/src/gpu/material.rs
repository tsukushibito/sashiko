//! Compact records for the diffuse transport projection in scene_access.hlsli.
//! Graph programs follow the pixel table. Offsets are relative to texels and
//! split into exact 16-bit halves on the float image and storage-buffer paths.
use super::{Result, texel};
use crate::BakeMaterial;
use sashiko_material::{self as ir, Operation};
type Row = [f32; 4];

// Samples::value and Bounce live in transport/projection.hlsli. These
// limits belong to the transport interpreter, not to portable materials.
const MAP_LIMIT: usize = 12;
const LIVE_LIMIT: usize = 8;

fn sampler(s: ir::Sampler) -> u32 {
    let axis = |mode| match mode {
        ir::Address::Repeat => 0u32,
        ir::Address::Clamp => 1,
        ir::Address::Mirror => 2,
    };
    axis(s.u) | (axis(s.v) << 2) | (u32::from(s.mag == ir::Filter::Nearest) << 4)
}

/// Allocate a slot until the last dependent op. Long layer chains need only
/// one slot. Explicit GPU requests report exhaustion, Auto can select CPU.
fn registers(ops: &[Operation]) -> Result<Vec<usize>> {
    let mut last = vec![0; ops.len()];
    for (i, op) in ops.iter().enumerate() {
        match *op {
            Operation::Mix { a, b, .. } | Operation::Blend { a, b, .. } => {
                last[a] = i;
                last[b] = i;
            }
            Operation::Coat { base, .. } | Operation::Sheen { base, .. } => last[base] = i,
            Operation::Surface(_) => (),
            Operation::MicroVisibility { .. } => {
                return Err("the bake interpreter has no local visibility cone".into());
            }
            Operation::GroundCover { .. }
            | Operation::GroundPages { .. }
            | Operation::Decals { .. }
            | Operation::Mineral { .. } => {
                return Err("terrain layers and decals require live world-space projection".into());
            }
        }
    }
    let mut free = [0; LIVE_LIMIT];
    last.into_iter()
        .enumerate()
        .map(|(i, end)| {
            let r = free
                .iter()
                .position(|v| *v <= i)
                .ok_or("GPU transport needs more than 8 simultaneous surface results")?;
            free[r] = end;
            Ok(r)
        })
        .collect()
}

pub(super) fn encode(
    material: &BakeMaterial,
    pixels: usize,
    data: &mut Vec<Row>,
) -> Result<[Row; 2]> {
    let BakeMaterial { instance, images } = material;
    let start = u32::try_from(
        pixels
            .checked_add(data.len())
            .ok_or("GPU material offset overflow")?,
    )?;
    let t = instance.template();
    // The shader derives the instruction start from the map count. Truncating
    // it would interpret an affine transform as the first instruction.
    if t.maps().len() > MAP_LIMIT {
        return Err("GPU transport supports at most 12 material maps".into());
    }
    // Fold any texture-independent opaque DAG through the shared reference
    // projection. A constant is a single two-texel transport instruction.
    let constant = material.constant();
    let n = if constant.is_some() {
        1
    } else {
        t.operations().len()
    };
    if n > 0xffffff {
        return Err("GPU transport instruction count overflow".into());
    }
    let c = t.coverage();
    let value = |v: ir::Value, width: usize| {
        let rgb = match v.factor {
            ir::ValueRef::Uniform(i) => std::array::from_fn(|j| instance.values()[i + j % width]),
            ir::ValueRef::Literal(rgb) => rgb,
        };
        texel(
            rgb,
            v.sample.map_or(-1., |(i, ch)| (i * 4 + ch as usize) as f32),
        )
    };
    let scalar = |v| value(v, 1);
    let rgb = |v| value(v, 3);
    for (binding, image) in t.maps().iter().zip(images) {
        let uv = binding.texture.uv;
        let [x, y] = uv.rows();
        data.push(texel(x, image.map_or(-1., |i| i as f32)));
        data.push(texel(
            y,
            (sampler(binding.texture.sampler) | (u32::from(uv.set) << 5)) as f32,
        ));
    }
    if let Some(response) = constant {
        let [r, g, b] = response.emission_nits;
        data.extend([[4., r, g, b], texel(response.diffuse, response.ao)]);
    } else {
        let regs = registers(t.operations())?;
        for (i, op) in t.operations().iter().enumerate() {
            let out = regs[i] as f32;
            let r = |j: usize| regs[j] as f32;
            match op {
                Operation::MicroVisibility { .. } => {
                    return Err("the bake interpreter has no local visibility cone".into());
                }
                Operation::GroundCover { .. }
                | Operation::GroundPages { .. }
                | Operation::Decals { .. }
                | Operation::Mineral { .. } => {
                    return Err("cannot bake live terrain layers or decals".into());
                }
                Operation::Surface(s) => {
                    data.extend([
                        [0., out, 0., 0.],
                        rgb(s.base_color),
                        scalar(s.metallic),
                        rgb(s.emission_nits),
                        scalar(s.ao),
                        scalar(s.ao_strength),
                        rgb(s.detail_color.unwrap_or(ir::Value::ONE)),
                        scalar(if s.detail_color.is_some() {
                            s.detail_weight
                        } else {
                            ir::Value::ZERO
                        }),
                    ]);
                }
                Operation::Mix { a, b, weight } | Operation::Blend { a, b, weight } => {
                    data.extend([[1., out, r(*a), r(*b)], scalar(*weight)]);
                }
                Operation::Coat { base, weight, .. } => {
                    data.extend([[2., out, r(*base), 0.], scalar(*weight)]);
                }
                Operation::Sheen { base, color, .. } => {
                    data.extend([[3., out, r(*base), 0.], rgb(*color)]);
                }
            }
        }
    }
    // Coverage and the instruction stream address each occupy a single texel.
    let mut coverage = scalar(c.opacity);
    coverage[1] = if material.masked() {
        scalar(c.cutoff)[0]
    } else {
        -1.
    };
    Ok([
        coverage,
        [
            t.maps().len() as f32,
            n as f32,
            (start & 65535) as f32,
            (start >> 16) as f32,
        ],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_a_texture_independent_stack_into_one_transport_instruction() {
        let g = ir::Material::dielectric()
            .base_color([0.3, 0.2, 0.5])
            .coat(ir::Coat::new());
        let m = BakeMaterial::from_template(&g.compile().unwrap(), vec![]).unwrap();
        let reference = m.constant().unwrap();
        let mut data = Vec::new();
        let header = encode(&m, 65537, &mut data).unwrap();
        assert_eq!(header[1], [0., 1., 1., 1.]);
        assert_eq!(data.len(), 2);
        assert_eq!(data[0][0], 4.);
        assert_eq!(data[1], texel(reference.diffuse, reference.ao));
    }

    #[test]
    fn gpu_map_limit_is_checked_before_appending_an_instruction_stream() {
        let layer = |i| ir::Material::dielectric().base_color(ir::texture(format!("layer{i}")));
        let mut graph = ir::MaterialGraph::from(layer(0));
        for i in 1..MAP_LIMIT {
            graph = graph.mix(layer(i), 0.5);
        }
        let bake = |g: &ir::MaterialGraph| {
            let t = g.compile().unwrap();
            BakeMaterial::from_template(&t, vec![Some(0); t.maps().len()]).unwrap()
        };
        let mut data = Vec::new();
        let meta = encode(&bake(&graph), 0, &mut data).unwrap();
        assert_eq!(meta[1][0], MAP_LIMIT as f32);
        assert_eq!(data[2 * MAP_LIMIT], [0.; 4]);
        let before = data.clone();
        let too_many = bake(&graph.mix(layer(MAP_LIMIT), 0.5));
        assert!(encode(&too_many, 0, &mut data).is_err());
        assert_eq!(data, before);
    }
}
