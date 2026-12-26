//! Reviewed verification kernels. Neither is included in a game shader set.
use super::*;
use sashiko_renderer_pbr::{
    core::{
        ImageFormat,
        capacity::GraphRequirements,
        graph::{Binding, BindingResource, BufferDesc},
        program::{
            BindingLayout, BindingType, ComputeProgramDescriptor, DispatchContract,
            DispatchWorkgroups, ManagedProgram, ShaderStages,
        },
    },
    shader_assets::{self, ShaderFormat},
};
use std::path::Path;

pub(super) struct Kernel {
    name: &'static str,
    program: ManagedProgram,
}
const SIZE: u64 = 32;
impl Kernel {
    #[allow(unsafe_code)]
    pub(super) fn load(format: ShaderFormat, probe: bool) -> PipelineResult<Self> {
        let name = if probe {
            "vt_probe.comp"
        } else {
            "vt_generate.comp"
        };
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../crates/sashiko-renderer-pbr/tests/fixtures/shaders")
            .join(format.asset_directory())
            .join(format!("{name}.{}", format.extension()));
        let raw = std::fs::read(file)?;
        let shaders = shader_assets::module(format, name, &raw, &[])?;
        let slot = |group, binding, kind, min_size| BindingLayout {
            group,
            binding,
            kind,
            stages: ShaderStages::COMPUTE,
            min_size,
        };
        let mut bindings = vec![slot(0, 0, BindingType::Uniform, SIZE)];
        if probe {
            bindings.push(slot(0, 1, BindingType::SampledImage, 0));
            bindings.push(slot(0, 2, BindingType::SampledUint, 0));
        }
        bindings.push(slot(
            1,
            0,
            BindingType::StorageImageWrite(ImageFormat::Rgba8Unorm),
            0,
        ));
        let sizes = bindings.iter().map(|b| b.min_size).collect::<Vec<_>>();
        // SAFETY: verified fixture names select the matching 32-byte cbuffer
        // and optional sampled pair. Both shaders guard writes against the
        // actual output bounds, one independent RGBA8 texel per invocation.
        let program = unsafe {
            ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
                entry: "main",
                workgroup_size: [8, 8, 1],
                bindings: &bindings,
                shaders,
                dispatch: DispatchContract {
                    workgroups: DispatchWorkgroups::Image2d {
                        group: 1,
                        binding: 0,
                    },
                    bytes: &sizes,
                },
            })?
        };
        Ok(Self { name, program })
    }
    pub(super) fn prepare(&self, p: &mut Preparation) -> PipelineResult<()> {
        p.reserve_buffer(BufferDesc { size: SIZE }, 1)?;
        p.add_graph_requirements(GraphRequirements {
            resources: 1,
            passes: 1,
            accesses: 1,
            upload_bytes: SIZE as usize,
            name_bytes: self.name.len() * 2,
            ..Default::default()
        })?;
        p.reserve_dispatch(self.name, &self.program)?;
        Ok(())
    }
    pub(super) fn record(
        &self,
        g: &mut Graph,
        params: [u32; 8],
        inputs: &[ImageHandle],
        output: ImageHandle,
    ) -> PipelineResult<()> {
        let buf = g.buffer(self.name, BufferDesc { size: SIZE })?;
        g.upload_buffer(
            "VT params",
            buf,
            0,
            params.map(u32::to_le_bytes).as_flattened(),
        )?;
        let mut slots = [Binding {
            group: 0,
            binding: 0,
            resource: BindingResource::Buffer {
                buffer: buf,
                offset: 0,
                size: SIZE,
            },
        }; 4];
        for (i, &img) in inputs.iter().enumerate() {
            slots[i + 1] = Binding {
                group: 0,
                binding: 1 + i as u32,
                resource: BindingResource::ImageView(g.image_view(img, 0, 0)?),
            };
        }
        slots[1 + inputs.len()] = Binding {
            group: 1,
            binding: 0,
            resource: BindingResource::ImageView(g.image_view(output, 0, 0)?),
        };
        g.dispatch(self.name, &self.program, &slots[..inputs.len() + 2])?;
        Ok(())
    }
}
