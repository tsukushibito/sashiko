//! The only shader import boundary. Neither the ABI nor the hash list
//! comes from the host's asset directory.
use crate::frame::{LIT_BYTES, PAINT_BYTES, SHADOW_BYTES, VIEW_BYTES};
use sashiko_renderer::{
    PipelineResult,
    core::{
        ImageFormat,
        program::{
            BindingLayout, BindingType, BlendState, CompareOp, D3D12InlineConstantBinding,
            D3D12RasterShaders, DepthState, ManagedRasterProgram, RasterParameterLayout,
            RasterProgramDescriptor, RasterShaderStages, SampledImageSamplerPair, ShaderBinaries,
            ShaderFormat, ShaderStages, fullscreen_triangle_shaders,
        },
    },
    geometry::SurfaceVertex,
};
use sha2::{Digest, Sha256};
use std::path::Path;

const REVIEW: &str = include_str!("../shaders.sha256");
const BOTH: ShaderStages = ShaderStages::VERTEX.union(ShaderStages::FRAGMENT);
const PS: ShaderStages = ShaderStages::FRAGMENT;
const UNIFORM: u64 = VIEW_BYTES as u64;
const DEPTH: DepthState = DepthState::Required {
    compare: CompareOp::Less,
    write: true,
    require_load: false,
};

const fn slot(binding: u32, kind: BindingType, stages: ShaderStages) -> BindingLayout {
    BindingLayout {
        group: 0,
        binding,
        kind,
        min_size: if matches!(kind, BindingType::Uniform) {
            UNIFORM
        } else {
            0
        },
        stages,
    }
}
const fn pair(image_binding: u32, sampler_binding: u32) -> SampledImageSamplerPair {
    SampledImageSamplerPair {
        image_group: 0,
        image_binding,
        sampler_group: 0,
        sampler_binding,
    }
}
use BindingType::{SampledDepth, SampledImage, Sampler, Uniform};
use ImageFormat::{Rgba8Unorm, Rgba16Float};
const POST: RasterProgramDescriptor<'static> = RasterProgramDescriptor {
    entry: "main",
    vertex_stride: 0,
    secondary_vertex_stride: 0,
    vertex_attributes: &[],
    parameters: RasterParameterLayout {
        size: 0,
        stages: ShaderStages::EMPTY,
    },
    color_outputs: &[Rgba16Float, Rgba16Float],
    bindings: &[
        slot(0, Uniform, PS),
        slot(1, SampledImage, PS),
        slot(2, SampledImage, PS),
        slot(3, SampledDepth, PS),
        slot(4, Sampler, PS),
    ],
    binding_bytes: &[UNIFORM, 0, 0, 0, 0],
    sampling_pairs: &[pair(1, 4), pair(2, 4), pair(3, 4)],
    blend: BlendState::Replace,
    depth: DepthState::Disabled,
    shaders: ShaderBinaries::metadata_only(),
};

const COMPOSITE: RasterProgramDescriptor<'static> = RasterProgramDescriptor {
    color_outputs: &[Rgba16Float],
    bindings: &[
        slot(0, Uniform, PS),
        slot(1, SampledImage, PS),
        slot(2, SampledImage, PS),
        slot(3, SampledDepth, PS),
        slot(4, SampledImage, PS),
        slot(5, SampledImage, PS),
        slot(6, Sampler, PS),
        slot(7, Sampler, PS),
        slot(8, SampledImage, PS),
    ],
    binding_bytes: &[UNIFORM, 0, 0, 0, 0, 0, 0, 0, 0],
    sampling_pairs: &[
        pair(1, 6),
        pair(2, 7),
        pair(3, 7),
        pair(4, 6),
        pair(4, 7),
        pair(5, 7),
        pair(8, 7),
    ],
    ..POST
};
const SHADOW: RasterProgramDescriptor<'static> = RasterProgramDescriptor {
    vertex_stride: SurfaceVertex::STRIDE,
    vertex_attributes: &[SurfaceVertex::ATTRIBUTES[0]],
    parameters: RasterParameterLayout {
        size: SHADOW_BYTES,
        stages: ShaderStages::VERTEX,
    },
    color_outputs: &[],
    bindings: &[],
    binding_bytes: &[],
    sampling_pairs: &[],
    depth: DEPTH,
    ..POST
};
const WASH: RasterProgramDescriptor<'static> = RasterProgramDescriptor {
    vertex_stride: SurfaceVertex::STRIDE,
    vertex_attributes: SurfaceVertex::ATTRIBUTES,
    parameters: RasterParameterLayout {
        size: PAINT_BYTES,
        stages: BOTH,
    },
    color_outputs: &[Rgba16Float, Rgba8Unorm],
    bindings: &[
        slot(0, Uniform, BOTH),
        slot(1, SampledImage, BOTH),
        slot(2, Sampler, BOTH),
        slot(3, SampledDepth, PS),
        slot(4, Sampler, PS),
    ],
    binding_bytes: &[UNIFORM, 0, 0, 0, 0],
    sampling_pairs: &[pair(1, 2), pair(3, 4)],
    depth: DEPTH,
    ..POST
};

const POINTS: RasterProgramDescriptor<'static> = RasterProgramDescriptor {
    bindings: &[
        BindingLayout {
            min_size: LIT_BYTES as u64,
            ..slot(0, Uniform, BOTH)
        },
        slot(1, SampledImage, BOTH),
        slot(2, Sampler, BOTH),
        slot(3, SampledDepth, PS),
        slot(4, Sampler, PS),
    ],
    binding_bytes: &[LIT_BYTES as u64, 0, 0, 0, 0],
    ..WASH
};

const PLANE: u64 = crate::reflection::PLANE_BYTES as u64;
const PLANE_SLOT: BindingLayout = BindingLayout {
    min_size: PLANE,
    ..slot(5, Uniform, PS)
};
const MIRROR: RasterProgramDescriptor<'static> = RasterProgramDescriptor {
    color_outputs: &[Rgba16Float],
    bindings: &[
        POINTS.bindings[0],
        POINTS.bindings[1],
        POINTS.bindings[2],
        POINTS.bindings[3],
        POINTS.bindings[4],
        PLANE_SLOT,
    ],
    binding_bytes: &[LIT_BYTES as u64, 0, 0, 0, 0, PLANE],
    ..POINTS
};
const WATER: RasterProgramDescriptor<'static> = RasterProgramDescriptor {
    bindings: &[
        POINTS.bindings[0],
        POINTS.bindings[1],
        POINTS.bindings[2],
        POINTS.bindings[3],
        POINTS.bindings[4],
        PLANE_SLOT,
        slot(6, SampledImage, PS),
        slot(8, Sampler, PS),
    ],
    binding_bytes: &[LIT_BYTES as u64, 0, 0, 0, 0, PLANE, 0, 0],
    sampling_pairs: &[pair(1, 2), pair(3, 4), pair(6, 8)],
    ..POINTS
};

/// Optional programs, loaded separately so standard pipelines have no
/// extra asset, memory or pipeline requirements.
#[derive(Clone)]
pub struct PlanarPrograms {
    pub(crate) mirror: ManagedRasterProgram,
    pub(crate) water: ManagedRasterProgram,
}

/// Immutable programs. Loading and digest checking happen only during setup.
#[derive(Clone)]
pub struct WatercolorPrograms {
    pub(crate) shadow: ManagedRasterProgram,
    pub(crate) wash: ManagedRasterProgram,
    pub(crate) points: ManagedRasterProgram,
    pub(crate) reduce: ManagedRasterProgram,
    pub(crate) horizontal: ManagedRasterProgram,
    pub(crate) vertical: ManagedRasterProgram,
    pub(crate) paper: ManagedRasterProgram,
}

impl WatercolorPrograms {
    /// `root` contains the backend directory emitted by `cargo xtask shaders watercolor`.
    /// Browser hosts supply the reviewed WGSL bytes through [Self::import].
    pub fn load(format: ShaderFormat, root: &Path) -> PipelineResult<Self> {
        Self::import(format, |name| {
            Ok(std::fs::read(
                root.join(format.asset_directory()).join(name),
            )?)
        })
    }

    /// Read stages from a host asset store. Each name includes its file extension.
    pub fn import(
        format: ShaderFormat,
        mut read: impl FnMut(&str) -> PipelineResult<Vec<u8>>,
    ) -> PipelineResult<Self> {
        stages(format, &mut read, |build| {
            Ok(Self {
                shadow: build(SHADOW, Some("shadow.vert"), None, &[])?,
                wash: build(WASH, Some("wash.vert"), Some("wash.frag"), &[(0, 4)])?,
                points: build(POINTS, Some("wash.vert"), Some("points.frag"), &[(0, 4)])?,
                reduce: build(POST, None, Some("reduce.frag"), &[(0, 4)])?,
                horizontal: build(POST, None, Some("horizontal.frag"), &[(0, 4)])?,
                vertical: build(POST, None, Some("vertical.frag"), &[(0, 4)])?,
                paper: build(COMPOSITE, None, Some("paper.frag"), &[(0, 7)])?,
            })
        })
    }
}

impl PlanarPrograms {
    pub fn load(format: ShaderFormat, root: &Path) -> PipelineResult<Self> {
        Self::import(format, |name| {
            Ok(std::fs::read(
                root.join(format.asset_directory()).join(name),
            )?)
        })
    }
    pub fn import(
        format: ShaderFormat,
        mut read: impl FnMut(&str) -> PipelineResult<Vec<u8>>,
    ) -> PipelineResult<Self> {
        stages(format, &mut read, |build| {
            Ok(Self {
                mirror: build(MIRROR, Some("wash.vert"), Some("mirror.frag"), &[(0, 4)])?,
                water: build(WATER, Some("wash.vert"), Some("water.frag"), &[(0, 4)])?,
            })
        })
    }
}

type Build<'a> = dyn FnMut(
        RasterProgramDescriptor<'static>,
        Option<&str>,
        Option<&str>,
        &'static [(u32, u32)],
    ) -> PipelineResult<ManagedRasterProgram>
    + 'a;
fn stages<T>(
    format: ShaderFormat,
    mut read: impl FnMut(&str) -> PipelineResult<Vec<u8>>,
    select: impl FnOnce(&mut Build<'_>) -> PipelineResult<T>,
) -> PipelineResult<T> {
    #[cfg(not(feature = "webgpu"))]
    if format == ShaderFormat::Wgsl {
        return Err("watercolor WGSL requires the webgpu feature".into());
    }
    let mut checked = |stage: &str| -> PipelineResult<Vec<u8>> {
        let name = format!("{stage}.{}", format.extension());
        let bytes = read(&name)?;
        let actual = format!("{:x}", Sha256::digest(&bytes));
        if !REVIEW
            .lines()
            .any(|row| row.split_once("  ") == Some((actual.as_str(), name.as_str())))
        {
            return Err(format!("unreviewed watercolor stage: {name}").into());
        }
        Ok(bytes)
    };
    let mut build = |layout: RasterProgramDescriptor<'static>,
                     vs: Option<&str>,
                     ps: Option<&str>,
                     nearest: &'static [(u32, u32)]|
     -> PipelineResult<ManagedRasterProgram> {
        #[cfg(not(feature = "webgpu"))]
        let _ = nearest;
        let vertex = vs.map(&mut checked).transpose()?;
        let fragment = ps.map(&mut checked).transpose()?;
        let shaders = if let Some(vertex) = vertex.as_deref() {
            let stages = RasterShaderStages {
                vertex,
                fragment: fragment.as_deref(),
            };
            match format {
                ShaderFormat::SpirV => ShaderBinaries::vulkan(stages),
                ShaderFormat::Dxil => ShaderBinaries::d3d12(D3D12RasterShaders {
                    stages,
                    inline_constants: Some(D3D12InlineConstantBinding {
                        register: 7,
                        space: 0,
                    }),
                }),
                #[cfg(feature = "webgpu")]
                ShaderFormat::Wgsl => ShaderBinaries::webgpu(stages, nearest),
                #[cfg(not(feature = "webgpu"))]
                ShaderFormat::Wgsl => unreachable!(),
            }
        } else {
            let bytes = fragment.as_deref().expect("fullscreen fragment");
            let fragments = match format {
                ShaderFormat::SpirV => ShaderBinaries::vulkan(bytes),
                ShaderFormat::Dxil => ShaderBinaries::d3d12(bytes),
                #[cfg(feature = "webgpu")]
                ShaderFormat::Wgsl => ShaderBinaries::webgpu(bytes, nearest),
                #[cfg(not(feature = "webgpu"))]
                ShaderFormat::Wgsl => unreachable!(),
            };
            fullscreen_triangle_shaders(fragments, None)
        };
        // The shaders compare raw depth manually. WGSL reads Depth32Float
        // as texture_2d<f32> with the non-filtering sampler declared below.
        let mut browser_slots = [slot(0, Uniform, PS); COMPOSITE.bindings.len()];
        let bindings = if format == ShaderFormat::Wgsl {
            let slots = &mut browser_slots[..layout.bindings.len()];
            slots.copy_from_slice(layout.bindings);
            for slot in slots.iter_mut() {
                if slot.kind == SampledDepth {
                    slot.kind = SampledImage;
                }
            }
            &*slots
        } else {
            layout.bindings
        };
        // SAFETY: Only the nine fixed pairings above can reach here. All
        // formats are pinned by stage, reviewed against these layouts and
        // the core fullscreen or SurfaceVertex inputs. The extended view has 48 additional
        // float4s. The two planar programs add a second uniform with
        // 5 header vectors, 8 waves and 48 two-vector rings. The shader
        // bounds reads by these lengths and 24 light pairs; all other
        // fields have fixed offsets. The mirror discards submerged
        // fragments. No storage writes or other side effects. All
        // image reads use the listed samplers at explicit level zero,
        // including depth and edge taps. See shaders/ and the cook ABI check.
        Ok(unsafe {
            ManagedRasterProgram::from_trusted_owned_descriptor(RasterProgramDescriptor {
                shaders,
                bindings,
                ..layout
            })?
        })
    };
    select(&mut build)
}
