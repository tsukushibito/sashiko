use super::*;
use dr::{
    Builder, Instruction,
    Operand::{self, IdRef, LiteralBit32},
};
use rspirv::spirv::{Decoration, Dim, ExecutionModel, ImageFormat, StorageClass};

fn kernel() -> Builder {
    let mut b = Builder::new();
    let void = b.type_void();
    let ty = b.type_function(void, []);
    let main = b
        .begin_function(void, None, rspirv::spirv::FunctionControl::NONE, ty)
        .unwrap();
    b.entry_point(ExecutionModel::GLCompute, main, "main", []);
    b.begin_block(None).unwrap();
    b
}

#[test]
fn invalid_module_and_inline_collision_fail() {
    assert!(validate(&[0; 20], "").is_err());
    let mut b = kernel();
    let ty = b.type_int(32, 0);
    for class in [StorageClass::PushConstant, StorageClass::Uniform] {
        let ptr = b.type_pointer(None, class, ty);
        let id = b.variable(ptr, None, class, None);
        if class == StorageClass::Uniform {
            b.decorate(id, Decoration::DescriptorSet, [LiteralBit32(0)]);
            b.decorate(id, Decoration::Binding, [LiteralBit32(255)]);
        }
    }
    let mut m = b.module();
    // Builder emits variables in the selected block. Test the global interface.
    m.types_global_values
        .append(&mut m.functions[0].blocks[0].instructions);
    assert!(interface(&m).unwrap_err().to_string().contains("0:255"));
}

#[test]
fn depth_loads_keep_color_texture_separate() {
    let mut b = Builder::new();
    let float = b.type_float(32, None);
    let image = b.type_image(float, Dim::Dim2D, 2, 0, 0, 1, ImageFormat::Unknown, None);
    let ptr = b.type_pointer(None, StorageClass::UniformConstant, image);
    let color = b.variable(ptr, None, StorageClass::UniformConstant, None);
    let shadow = b.variable(ptr, None, StorageClass::UniformConstant, None);
    let sampled = b.type_sampled_image(image);
    let mut function = dr::Function::new();
    let mut block = dr::Block::new();
    let mut emit = |op, ty, args: Vec<Operand>| {
        let id = b.id();
        block
            .instructions
            .push(Instruction::new(op, Some(ty), Some(id), args));
        id
    };
    emit(Op::Load, image, vec![IdRef(color)]);
    let load = emit(Op::Load, image, vec![IdRef(shadow)]);
    let pair = emit(Op::SampledImage, sampled, vec![IdRef(load), IdRef(90)]);
    emit(
        Op::ImageSampleDrefImplicitLod,
        float,
        vec![IdRef(pair), IdRef(91), IdRef(92)],
    );
    function.blocks.push(block);
    b.module_mut().functions.push(function);
    let m = adjust::normalize(b.module(), Profile::Standard).unwrap();
    let code = &m.functions[0].blocks[0].instructions;
    assert_eq!(code[0].result_type, Some(image));
    assert_ne!(code[1].result_type, Some(image));
    assert_ne!(code[2].result_type, Some(sampled));
}

#[test]
fn classify_binary32_boundaries() {
    let mut b = kernel();
    let float = b.type_float(32, None);
    let boolean = b.type_bool();
    let x = b.constant_bit32(float, 0);
    b.is_nan(boolean, None, x).unwrap();
    b.is_inf(boolean, None, x).unwrap();
    let m = adjust::normalize(b.module(), Profile::Standard).unwrap();
    let code = &m.functions[0].blocks[0].instructions;
    let literal = |i: &Instruction| {
        let id = i.operands[1].unwrap_id_ref();
        m.types_global_values
            .iter()
            .find(|v| v.result_id == Some(id))
            .unwrap()
            .operands[0]
            .unwrap_literal_bit32()
    };
    assert_eq!(code[2].class.opcode, Op::UGreaterThan);
    assert_eq!(code[5].class.opcode, Op::IEqual);
    for f in [
        0.,
        -0.,
        f32::MAX,
        f32::MIN,
        f32::from_bits(1),
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
        -f32::NAN,
    ] {
        assert_eq!(
            f.to_bits() & literal(&code[1]) > literal(&code[2]),
            f.is_nan()
        );
        assert_eq!(
            f.to_bits() & literal(&code[4]) == literal(&code[5]),
            f.is_infinite()
        );
    }
}

#[test]
fn reject_unexpected_decal_control_flow() {
    assert!(adjust::normalize(kernel().module(), Profile::Decal).is_err());
}
