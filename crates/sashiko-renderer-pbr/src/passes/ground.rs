//! Native compute pass for the material graph's four-plane ground cover.
use crate::{
    PipelineResult,
    core::{
        ImageFormat,
        capacity::{GraphRequirements, Preparation},
        graph::{
            Binding, BindingResource, BufferDesc, Graph, GraphError, ImageHandle, ImportImage,
        },
        program::{
            BindingLayout, BindingType, ComputeProgramDescriptor, DispatchContract,
            DispatchWorkgroups, ManagedProgram, SamplerDescriptor, ShaderStages,
        },
    },
    shader_assets::{self, ShaderFormat},
};

const BYTES: u64 = 32;
const NAME: &str = "terrain cover";
pub const MODULE: &str = "ground_page.comp";
pub const PLANES: u8 = 4;

pub struct CoverProgram(ManagedProgram);

/// Immutable revision inputs. The host retains their registrations.
pub struct CoverSources {
    pub color: ImportImage,
    pub relief: ImportImage,
    pub weights: ImportImage,
    pub details: ImportImage,
    pub lattice: ImportImage,
    pub cells: [u32; 2],
}

impl CoverProgram {
    #[allow(unsafe_code)]
    pub fn import(format: ShaderFormat, bytes: &[u8]) -> PipelineResult<Self> {
        use BindingType::*;
        let shaders = shader_assets::module(format, MODULE, bytes, &[])?;
        let binding = |group, binding, kind, min_size| BindingLayout {
            group,
            binding,
            kind,
            stages: ShaderStages::COMPUTE,
            min_size,
        };
        let bindings = [
            binding(0, 0, Uniform, BYTES),
            binding(0, 1, SampledImage, 0),
            binding(0, 2, SampledImage, 0),
            binding(0, 3, SampledImage, 0),
            binding(0, 4, SampledImage, 0),
            binding(0, 5, SampledImage, 0),
            binding(0, 6, Sampler, 0),
            binding(1, 0, StorageImageWrite(ImageFormat::Rgba8Unorm), 0),
        ];
        // SAFETY: verified native module. Eight u32 constants, five sampled
        // views and a sampler. The shader checks the lattice and palette
        // before loads, bounds local references, and partitions the entire
        // output into disjoint vertical planes including partial groups.
        let program = unsafe {
            ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
                entry: "main",
                workgroup_size: [8, 8, 1],
                bindings: &bindings,
                dispatch: DispatchContract {
                    workgroups: DispatchWorkgroups::Image2d {
                        group: 1,
                        binding: 0,
                    },
                    bytes: &bindings.map(|b| b.min_size),
                },
                shaders,
            })?
        };
        Ok(Self(program))
    }

    pub fn prepare(&self, prep: &mut Preparation) -> Result<(), GraphError> {
        prep.reserve_sampler(SamplerDescriptor::LinearClamp);
        prep.reserve_buffer(BufferDesc { size: BYTES }, 1)?;
        prep.add_graph_requirements(GraphRequirements::imports(NAME, 5, 7)?)?;
        prep.add_graph_requirements(GraphRequirements {
            resources: 1,
            passes: 1,
            // Two seven-level inputs in addition to the base views.
            accesses: 1 + 12,
            name_bytes: 2 * NAME.len(),
            upload_bytes: BYTES as usize,
            ..Default::default()
        })?;
        prep.reserve_dispatch(NAME, &self.0)
    }

    pub fn record(
        &self,
        g: &mut Graph,
        sources: &CoverSources,
        page: [u32; 2],
        pixels: [u32; 2],
        output: ImageHandle,
    ) -> Result<(), GraphError> {
        let desc = g.image_desc(output)?;
        if !matches!(desc.width, 128 | 256) || desc.height != desc.width * u32::from(PLANES) {
            return Err(GraphError::invalid_input(
                "expected a four-plane ground page",
            ));
        }
        let params = [
            page[0],
            page[1],
            pixels[0],
            pixels[1],
            sources.cells[0],
            sources.cells[1],
            4,
            desc.width - 8,
        ];
        let buf = g.buffer(NAME, BufferDesc { size: BYTES })?;
        g.upload_buffer(NAME, buf, 0, params.map(u32::to_le_bytes).as_flattened())?;
        let mut slots = [Binding {
            group: 0,
            binding: 0,
            resource: BindingResource::Buffer {
                buffer: buf,
                offset: 0,
                size: BYTES,
            },
        }; 8];
        for (i, image) in [
            &sources.color,
            &sources.relief,
            &sources.weights,
            &sources.details,
            &sources.lattice,
        ]
        .into_iter()
        .enumerate()
        {
            let input = g.import_image(NAME, image)?;
            let view = g.sampled_image_view(input, 0, image.desc().mip_levels)?;
            slots[i + 1] = Binding {
                group: 0,
                binding: (i + 1) as u32,
                resource: BindingResource::ImageView(view),
            };
        }
        slots[6] = Binding {
            group: 0,
            binding: 6,
            resource: BindingResource::Sampler(SamplerDescriptor::LinearClamp),
        };
        slots[7] = Binding {
            group: 1,
            binding: 0,
            resource: BindingResource::ImageView(g.image_view(output, 0, 0)?),
        };
        g.dispatch(NAME, &self.0, &slots)?;
        Ok(())
    }
}
