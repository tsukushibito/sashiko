//! Offline conversion of reviewed SPIR-V. No runtime compiler or SDK lookup.
use anyhow::{Context, Result, ensure};
use naga::valid::{ValidationFlags, Validator};
use rspirv::{binary::Assemble, dr, spirv::Op};
use std::collections::{BTreeMap, BTreeSet};

mod adjust;
mod ddgi;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Standard,
    Decal,
    Ddgi,
}

#[derive(Debug, PartialEq, Eq)]
struct Interface {
    stage: rspirv::spirv::ExecutionModel,
    size: Option<Vec<u32>>,
    slots: BTreeSet<(u32, u32)>,
}

const INLINE: (u32, u32) = (0, 255);

fn interface(m: &dr::Module) -> Result<Interface> {
    use dr::Operand::*;
    let [entry] = m.entry_points.as_slice() else {
        anyhow::bail!("expected one entry point")
    };
    let stage = entry.operands[0].unwrap_execution_model();
    let mut size = None;
    for mode in &m.execution_modes {
        if let [
            _,
            ExecutionMode(rspirv::spirv::ExecutionMode::LocalSize),
            dims @ ..,
        ] = &mode.operands[..]
        {
            size = Some(dims.iter().map(|d| d.unwrap_literal_bit32()).collect());
        }
    }
    let mut groups = BTreeMap::new();
    let mut bindings = BTreeMap::new();
    for a in &m.annotations {
        if let [IdRef(id), Decoration(d), LiteralBit32(n)] = &a.operands[..] {
            match d {
                rspirv::spirv::Decoration::DescriptorSet => {
                    groups.insert(id, *n);
                }
                rspirv::spirv::Decoration::Binding => {
                    bindings.insert(id, *n);
                }
                _ => {}
            }
        }
    }
    let mut slots = BTreeSet::new();
    for (id, binding) in bindings {
        let group = *groups.get(id).context("missing descriptor set")?;
        ensure!(
            slots.insert((group, binding)),
            "duplicate binding {group}:{binding}"
        );
    }
    for i in &m.types_global_values {
        if i.class.opcode == Op::Variable
            && i.operands[0] == dr::Operand::StorageClass(rspirv::spirv::StorageClass::PushConstant)
        {
            ensure!(slots.insert(INLINE), "inline binding 0:255 already used");
        }
    }
    Ok(Interface { stage, size, slots })
}

fn validate_wgsl(expected: Interface, source: &str) -> Result<()> {
    let module = naga::front::wgsl::parse_str(source)
        .map_err(|e| anyhow::anyhow!("{}", e.emit_to_string(source)))?;
    let info = Validator::new(
        ValidationFlags::all(),
        naga::back::spv::supported_capabilities(),
    )
    .validate(&module)?;
    let words = naga::back::spv::write_vec(&module, &info, &Default::default(), None)?;
    let actual = interface(&dr::load_words(words)?)?;
    ensure!(
        expected == actual,
        "WGSL interface {actual:?} differs from SPIR-V {expected:?}"
    );
    Ok(())
}

/// Verify packaged assets without the compiler SDK.
pub fn validate(native: &[u8], source: &str) -> Result<()> {
    validate_wgsl(interface(&dr::load_bytes(native)?)?, source)
}

/// Translate compiler-validated SPIR-V. Each worker supplies a private scratch directory.
pub fn translate(
    native: &[u8],
    profile: Profile,
    validator: &std::path::Path,
    work: &std::path::Path,
) -> Result<String> {
    let input = dr::load_bytes(native)?;
    let abi = interface(&input)?;
    let words = adjust::normalize(input, profile)?.assemble();
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    check_spirv(validator, work, &bytes)?;
    let module = naga::front::spv::parse_u8_slice(&bytes, &Default::default())?;
    let info = Validator::new(
        ValidationFlags::all(),
        naga::back::wgsl::supported_capabilities(),
    )
    .validate(&module)?;
    let mut text =
        naga::back::wgsl::write_string(&module, &info, naga::back::wgsl::WriterFlags::empty())?;
    if profile == Profile::Ddgi {
        text = ddgi::normalize(&text)?;
    }
    let source = text
        .trim_end()
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    validate_wgsl(abi, &source)?;
    Ok(source)
}

fn check_spirv(validator: &std::path::Path, work: &std::path::Path, bytes: &[u8]) -> Result<()> {
    let file = work.join("webgpu-adjusted.spv");
    std::fs::write(&file, bytes)?;
    ensure!(
        std::process::Command::new(validator)
            .args(["--target-env", "vulkan1.1"])
            .arg(file)
            .status()?
            .success(),
        "spirv-val rejected WebGPU input"
    );
    Ok(())
}

impl Profile {
    pub fn standard(module: &str) -> Self {
        if module == "vfx.frag" {
            Self::Decal
        } else {
            Self::Standard
        }
    }
}

#[cfg(test)]
mod tests;
