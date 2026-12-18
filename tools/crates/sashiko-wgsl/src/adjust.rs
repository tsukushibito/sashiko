//! Narrow adaptations for the SPIR-V emitted by the reviewed shader recipes.
use super::{INLINE, Profile};
use anyhow::{Context, Result, ensure};
use rspirv::{
    dr::{
        Builder, Instruction, Module,
        Operand::{self, IdRef, LiteralBit32},
    },
    spirv::{Decoration, Op, StorageClass},
};
use std::collections::{HashMap, HashSet};

pub(super) fn normalize(mut m: Module, profile: Profile) -> Result<Module> {
    if profile == Profile::Decal {
        derivatives(&mut m)?;
    }
    resources(&mut m);
    let mut b = Builder::new_from_module(m);
    depth(&mut b)?;
    finite(&mut b)?;
    Ok(b.module())
}

// WGSL has read_write storage buffers. Keep storage image access decorations.
fn resources(m: &mut Module) {
    let mut buffers = HashSet::new();
    for i in &mut m.types_global_values {
        if !matches!(i.class.opcode, Op::TypePointer | Op::Variable) {
            continue;
        }
        match i.operands[0] {
            Operand::StorageClass(StorageClass::PushConstant) => {
                i.operands[0] = Operand::StorageClass(StorageClass::Uniform);
                if i.class.opcode == Op::Variable {
                    for (d, v) in [
                        (Decoration::DescriptorSet, INLINE.0),
                        (Decoration::Binding, INLINE.1),
                    ] {
                        m.annotations.push(Instruction::new(
                            Op::Decorate,
                            None,
                            None,
                            vec![
                                IdRef(i.result_id.unwrap()),
                                Operand::Decoration(d),
                                LiteralBit32(v),
                            ],
                        ));
                    }
                }
            }
            Operand::StorageClass(StorageClass::Uniform | StorageClass::StorageBuffer) => {
                buffers.insert(i.result_id.unwrap());
                if i.class.opcode == Op::TypePointer {
                    buffers.insert(i.operands[1].unwrap_id_ref());
                }
            }
            _ => {}
        }
    }
    m.annotations.retain(|i| {
        !matches!(i.operands.as_slice(),
            [IdRef(id), Operand::Decoration(Decoration::NonReadable)] |
            [IdRef(id), _, Operand::Decoration(Decoration::NonReadable)] if buffers.contains(id))
    });
}

// A Dref sampler and a color sampler can share a DXC Depth=Unknown type.
// Trace Dref -> SampledImage -> Load -> Variable. Split the type before Naga
// lowers non-comparison loads, which must produce a scalar for depth images.
fn depth(b: &mut Builder) -> Result<()> {
    let mut vars = HashSet::new();
    let mut loads = HashMap::new();
    let mut pairs = HashMap::new();
    for i in b.module_ref().all_inst_iter() {
        match i.class.opcode {
            Op::Load => {
                loads.insert(i.result_id.unwrap(), i.operands[0].unwrap_id_ref());
            }
            Op::SampledImage => {
                pairs.insert(i.result_id.unwrap(), i.operands[0].unwrap_id_ref());
            }
            Op::ImageSampleDrefImplicitLod
            | Op::ImageSampleDrefExplicitLod
            | Op::ImageDrefGather
            | Op::ImageSampleProjDrefImplicitLod
            | Op::ImageSampleProjDrefExplicitLod => {
                let image = pairs
                    .get(&i.operands[0].unwrap_id_ref())
                    .context("unsupported Dref sampler")?;
                vars.insert(*loads.get(image).context("unsupported depth image load")?);
            }
            _ => {}
        }
    }
    if vars.is_empty() {
        return Ok(());
    }
    let mut images = HashMap::new();
    let mut ptrs = HashMap::new();
    let mut split = HashMap::new();
    let mut types = HashMap::new();
    for mut i in std::mem::take(&mut b.module_mut().types_global_values) {
        match i.class.opcode {
            Op::TypeImage => {
                images.insert(i.result_id.unwrap(), i.clone());
            }
            Op::TypePointer => {
                ptrs.insert(i.result_id.unwrap(), i.operands[1].unwrap_id_ref());
            }
            Op::Variable if vars.remove(&i.result_id.unwrap()) => {
                let old = *ptrs
                    .get(&i.result_type.context("untyped shadow variable")?)
                    .context("missing shadow pointer type")?;
                let mut image = images
                    .get(&old)
                    .context("expected direct depth texture")?
                    .clone();
                if image.operands[2] == LiteralBit32(2) {
                    let (ty, ptr, sampled) = *split.entry(old).or_insert_with(|| {
                        let ty = b.id();
                        image.operands[2] = LiteralBit32(1);
                        image.result_id = Some(ty);
                        b.module_mut().types_global_values.push(image);
                        (
                            ty,
                            b.type_pointer(None, StorageClass::UniformConstant, ty),
                            b.type_sampled_image(ty),
                        )
                    });
                    i.result_type = Some(ptr);
                    types.insert(i.result_id.unwrap(), (ty, sampled));
                } else {
                    ensure!(
                        image.operands[2] == LiteralBit32(1),
                        "invalid Dref image type"
                    );
                }
            }
            _ => {}
        }
        b.module_mut().types_global_values.push(i);
    }
    ensure!(vars.is_empty(), "indirect Dref image");
    for i in b.module_mut().all_inst_iter_mut() {
        let Some(id) = i.result_id else { continue };
        if let Some((ty, _)) = loads.get(&id).and_then(|v| types.get(v)) {
            i.result_type = Some(*ty);
        } else if let Some((_, ty)) = pairs
            .get(&id)
            .and_then(|p| loads.get(p))
            .and_then(|v| types.get(v))
        {
            i.result_type = Some(*ty);
        }
    }
    Ok(())
}

// The magnitude bits of a binary32 are ordered: finite < infinity < NaN.
// DXC also combines the two tests with a vector logical OR for isfinite.
fn finite(b: &mut Builder) -> Result<()> {
    let mut tests = HashMap::new();
    let mut widths = HashMap::new();
    let mut floats = HashSet::new();
    let mut value_types = HashMap::new();
    if !b
        .module_ref()
        .all_inst_iter()
        .any(|i| matches!(i.class.opcode, Op::IsInf | Op::IsNan))
    {
        return Ok(());
    }
    for i in b.module_ref().all_inst_iter() {
        if let (Some(id), Some(ty)) = (i.result_id, i.result_type) {
            value_types.insert(id, ty);
        }
        match i.class.opcode {
            Op::TypeFloat if i.operands[0] == LiteralBit32(32) => {
                floats.insert(i.result_id.unwrap());
            }
            Op::TypeVector => {
                let id = i.result_id.unwrap();
                if floats.contains(&i.operands[0].unwrap_id_ref()) {
                    floats.insert(id);
                }
                widths.insert(id, i.operands[1].unwrap_literal_bit32());
            }
            Op::IsNan | Op::IsInf => {
                tests.insert(
                    i.result_id.unwrap(),
                    (i.class.opcode, i.operands[0].unwrap_id_ref()),
                );
            }
            _ => {}
        }
    }
    let uint = b.type_int(32, 0);
    let mask = b.constant_bit32(uint, 0x7fff_ffff);
    let infinity = b.constant_bit32(uint, 0x7f80_0000);
    let mut constants = HashMap::from([(1, (uint, mask, infinity))]);
    let mut functions = std::mem::take(&mut b.module_mut().functions);
    for block in functions.iter_mut().flat_map(|f| &mut f.blocks) {
        let out = &mut block.instructions;
        for i in std::mem::take(out) {
            let width = i
                .result_type
                .and_then(|t| widths.get(&t))
                .copied()
                .unwrap_or(1);
            let (op, x) = match i.class.opcode {
                Op::IsNan => (Op::UGreaterThan, i.operands[0].unwrap_id_ref()),
                Op::IsInf => (Op::IEqual, i.operands[0].unwrap_id_ref()),
                Op::LogicalOr if width > 1 => {
                    let test = |n: usize| {
                        tests
                            .get(&i.operands[n].unwrap_id_ref())
                            .context("unexpected vector OR")
                    };
                    let (&(a, x), &(c, y)) = (test(0)?, test(1)?);
                    ensure!(a != c && x == y, "expected isfinite operands");
                    (Op::UGreaterThanEqual, x)
                }
                _ => {
                    out.push(i);
                    continue;
                }
            };
            ensure!(
                value_types.get(&x).is_some_and(|t| floats.contains(t)),
                "expected binary32 operand"
            );
            let (ty, m, inf) = *constants.entry(width).or_insert_with(|| {
                let ty = b.type_vector(uint, width);
                (
                    ty,
                    b.constant_composite(ty, vec![mask; width as usize]),
                    b.constant_composite(ty, vec![infinity; width as usize]),
                )
            });
            let bits = b.id();
            let mag = b.id();
            out.push(Instruction::new(
                Op::Bitcast,
                Some(ty),
                Some(bits),
                vec![IdRef(x)],
            ));
            out.push(Instruction::new(
                Op::BitwiseAnd,
                Some(ty),
                Some(mag),
                vec![IdRef(bits), IdRef(m)],
            ));
            out.push(Instruction::new(
                op,
                i.result_type,
                i.result_id,
                vec![IdRef(mag), IdRef(inf)],
            ));
        }
    }
    b.module_mut().functions = functions;
    Ok(())
}

// Only the world decal recipe: move the two pure derivatives of the reconstructed
// position to the selection header, immediately before its selection.
fn derivatives(m: &mut Module) -> Result<()> {
    let mut found = false;
    for f in &mut m.functions {
        for n in 0..f.blocks.len() {
            let (before, rest) = f.blocks.split_at_mut(n + 1);
            let entry = &mut before[n];
            let code = &mut entry.instructions;
            let [.., merge, branch] = code.as_slice() else {
                continue;
            };
            if merge.class.opcode != Op::SelectionMerge
                || branch.class.opcode != Op::BranchConditional
            {
                continue;
            }
            let Some(body) = rest.iter_mut().find(|b| {
                b.label.as_ref().and_then(|l| l.result_id)
                    == Some(branch.operands[1].unwrap_id_ref())
            }) else {
                continue;
            };
            let grad = |i: &Instruction| matches!(i.class.opcode, Op::DPdx | Op::DPdy);
            let pair: Vec<_> = body
                .instructions
                .iter()
                .filter(|i| grad(i))
                .cloned()
                .collect();
            let [dx, dy] = pair.as_slice() else { continue };
            ensure!(
                !found
                    && dx.class.opcode != dy.class.opcode
                    && dx.operands == dy.operands
                    && code
                        .iter()
                        .any(|i| i.result_id == Some(dx.operands[0].unwrap_id_ref())),
                "unexpected decal derivatives"
            );
            body.instructions.retain(|i| !grad(i));
            let pos = code.len() - 2;
            code.splice(pos..pos, pair);
            found = true;
        }
    }
    ensure!(found, "missing decal derivative pair");
    Ok(())
}
