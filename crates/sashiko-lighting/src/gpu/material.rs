//! Compact records for the diffuse transport projection in scene_access.hlsli.
//! Graph programs follow the pixel table. Offsets are relative to texels and
//! split into exact 16-bit halves on the float image and storage-buffer paths.
use super::{Result, texel};
use crate::{BakeMaterial, Material, SamplerDescriptor, surface::Source};
use sashiko_renderer::material::{
    graph::{self as ir, Operation},
    graph_sampler,
};
type Row = [f32; 4];

fn sampler(s: SamplerDescriptor) -> u32 {
    let axis = |mode| match mode {
        crate::AddressMode::Repeat => 0u32,
        crate::AddressMode::ClampToEdge => 1,
        crate::AddressMode::MirroredRepeat => 2,
    };
    axis(s.wrap_u)
        | (axis(s.wrap_v) << 2)
        | (u32::from(s.mag_filter == crate::FilterMode::Nearest) << 4)
}

fn standard(m: &Material, ao: f32) -> [Row; 4] {
    [
        texel(m.diffuse, m.base_texture.map_or(-1., |i| i as f32)),
        texel(m.emissive_nits, m.alpha_cutoff.unwrap_or(-1.)),
        [
            m.opacity,
            m.metallic,
            m.orm_texture.map_or(-1., |i| i as f32),
            m.emission_texture.map_or(-1., |i| i as f32),
        ],
        [
            sampler(m.samplers.base_color) as f32,
            sampler(m.samplers.orm) as f32,
            sampler(m.samplers.emissive) as f32,
            ao,
        ],
    ]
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
        }
    }
    let mut free = [0; 8];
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
) -> Result<[Row; 4]> {
    let (instance, images) = match &material.0 {
        Source::Standard(m, strength) => return Ok(standard(m, *strength)),
        Source::Graph { instance, images } => (instance, images),
    };
    let start = u32::try_from(pixels + data.len())?;
    let t = instance.template();
    let n = t.operations().len();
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
    for (binding, id) in t.maps().iter().zip(images) {
        let uv = binding.texture.uv;
        let [x, y] = uv.rows();
        data.push(texel(x, id.map_or(-1., |i| i as f32)));
        data.push(texel(
            y,
            (sampler(graph_sampler(binding.texture.sampler)) | (u32::from(uv.set) << 5)) as f32,
        ));
    }
    let regs = registers(t.operations())?;
    for (i, op) in t.operations().iter().enumerate() {
        let out = regs[i] as f32;
        let r = |j: usize| regs[j] as f32;
        match op {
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
    Ok([
        scalar(c.opacity),
        [
            0.,
            0.,
            0.,
            if material.masked() {
                scalar(c.cutoff)[0]
            } else {
                -1.
            },
        ],
        [
            t.maps().len() as f32,
            n as f32,
            (start & 65535) as f32,
            (start >> 16) as f32,
        ],
        [0., 0., 0., -1.],
    ])
}
