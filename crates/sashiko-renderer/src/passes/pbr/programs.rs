//! Audited PBR, lighting, and cascaded-shadow shader programs.
//!
//! [`PbrVertex`] defines the base stream and the optional second UV pair.
//! The camera block uses column-major matrices. The standard material block
//! holds linear factors and alpha/sidedness flags. IBL uses irradiance,
//! prefiltered reflection and BRDF LUT images. ABI tests check these layouts
//! against SPIR-V and DXIL produced by `cargo xtask shaders cook`.

pub mod deferred;
pub mod forward_plus;

use super::raster_assets;

use sashiko_renderer_core::ImageFormat;
use sashiko_renderer_core::program::{
    BindingLayout, BindingType, BlendState, CompareOp, DepthState, ManagedRasterProgram,
    RasterParameterLayout, RasterProgramDescriptor, SampledImageSamplerPair, ShaderStages,
    VertexAttribute, VertexFormat,
};

use crate::{
    material::MATERIAL_BYTES,
    pbr::{PbrVertex, VIEW_BYTES},
};

pub(super) const REFLECTION_METADATA: BindingLayout = BindingLayout {
    group: 2,
    binding: 5,
    kind: BindingType::Uniform,
    stages: ShaderStages::FRAGMENT,
    min_size: crate::pbr::ReflectionProbes::METADATA_BYTES as u64,
};
pub(super) const CAMERA: BindingLayout = BindingLayout {
    group: 0,
    binding: 0,
    kind: BindingType::Uniform,
    min_size: VIEW_BYTES as u64,
    stages: ShaderStages::VERTEX.union(ShaderStages::FRAGMENT),
};
pub(super) const MATERIAL: BindingLayout = BindingLayout {
    group: 0,
    binding: 1,
    kind: BindingType::Uniform,
    min_size: MATERIAL_BYTES as u64,
    stages: ShaderStages::FRAGMENT,
};
pub(super) const fn image(group: u32, binding: u32) -> BindingLayout {
    BindingLayout {
        group,
        binding,
        kind: BindingType::SampledImage,
        min_size: 0,
        stages: ShaderStages::FRAGMENT,
    }
}
pub(super) const fn sampler(group: u32, binding: u32) -> BindingLayout {
    BindingLayout {
        group,
        binding,
        kind: BindingType::Sampler,
        min_size: 0,
        stages: ShaderStages::FRAGMENT,
    }
}
pub(super) const fn pair(group: u32, image: u32, sampler: u32) -> SampledImageSamplerPair {
    SampledImageSamplerPair {
        image_group: group,
        image_binding: image,
        sampler_group: group,
        sampler_binding: sampler,
    }
}
pub(super) const NO_PARAMETERS: RasterParameterLayout = RasterParameterLayout {
    size: 0,
    stages: ShaderStages::EMPTY,
};
const OPAQUE_LAYOUT: RasterProgramDescriptor = RasterProgramDescriptor {
    entry: "main",
    vertex_stride: PbrVertex::STRIDE,
    secondary_vertex_stride: 0,
    vertex_attributes: PbrVertex::ATTRIBUTES,
    parameters: NO_PARAMETERS,
    color_outputs: &[ImageFormat::Rgba16Float],
    bindings: &[
        CAMERA,
        MATERIAL,
        image(1, 0),
        image(1, 1),
        image(1, 2),
        image(1, 3),
        sampler(1, 4),
        sampler(1, 5),
        sampler(1, 6),
        sampler(1, 7),
        image(2, 0),
        image(2, 1),
        image(2, 2),
        sampler(2, 3),
        image(2, 4),
        BindingLayout {
            kind: BindingType::SampledDepth,
            ..image(3, 0)
        },
        image(3, 1),
        image(3, 2),
        image(3, 3),
        BindingLayout {
            kind: BindingType::ComparisonSampler,
            ..sampler(3, 4)
        },
        REFLECTION_METADATA,
    ],
    binding_bytes: &[
        VIEW_BYTES as u64,
        MATERIAL_BYTES as u64,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        crate::pbr::ReflectionProbes::METADATA_BYTES as u64,
    ],
    sampling_pairs: &[
        pair(1, 0, 4),
        pair(1, 1, 5),
        pair(1, 2, 6),
        pair(1, 3, 7),
        pair(2, 0, 3),
        pair(2, 1, 3),
        pair(2, 2, 3),
        pair(2, 4, 3),
        pair(3, 0, 4),
    ],
    blend: BlendState::Replace,
    depth: DepthState::Required {
        compare: CompareOp::Less,
        write: true,
        require_load: false,
    },
    shaders: sashiko_renderer_core::program::ShaderBinaries::metadata_only(),
};
pub(super) static OPAQUE: RasterProgramDescriptor = RasterProgramDescriptor {
    shaders: raster_assets!(
        raster: ("pbr.vert", "pbr.frag"),
        inline_constants: None,
        nonfiltering: &[],
    ),
    ..OPAQUE_LAYOUT
};
const BLEND_LAYOUT: RasterProgramDescriptor = RasterProgramDescriptor {
    blend: BlendState::Alpha,
    depth: DepthState::Required {
        compare: CompareOp::Less,
        write: false,
        require_load: true,
    },
    ..OPAQUE_LAYOUT
};
pub(super) static BLEND: RasterProgramDescriptor = RasterProgramDescriptor {
    shaders: OPAQUE.shaders,
    ..BLEND_LAYOUT
};
const SHADOW_LAYOUT: RasterProgramDescriptor = RasterProgramDescriptor {
    entry: "main",
    vertex_stride: PbrVertex::STRIDE,
    secondary_vertex_stride: 0,
    vertex_attributes: &[PbrVertex::ATTRIBUTES[0], PbrVertex::ATTRIBUTES[3]],
    parameters: RasterParameterLayout {
        size: 4,
        stages: ShaderStages::VERTEX,
    },
    color_outputs: &[],
    bindings: &[
        BindingLayout {
            stages: ShaderStages::VERTEX,
            ..CAMERA
        },
        MATERIAL,
        image(1, 0),
        sampler(1, 4),
    ],
    binding_bytes: &[VIEW_BYTES as u64, MATERIAL_BYTES as u64, 0, 0],
    sampling_pairs: &[pair(1, 0, 4)],
    blend: BlendState::Replace,
    depth: DepthState::Required {
        compare: CompareOp::Less,
        write: true,
        require_load: false,
    },
    shaders: sashiko_renderer_core::program::ShaderBinaries::metadata_only(),
};
pub(crate) static SHADOW: RasterProgramDescriptor = RasterProgramDescriptor {
    shaders: raster_assets!(
        raster: ("shadow.vert", "shadow.frag"),
        inline_constants: Some(sashiko_renderer_core::program::D3D12InlineConstantBinding { register: 7, space: 0 }),
        nonfiltering: &[],
    ),
    ..SHADOW_LAYOUT
};
/// Reviewed standard passes used by a direct forward material bundle.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(
    feature = "shader-planning",
    derive(serde::Deserialize),
    serde(rename_all = "snake_case", deny_unknown_fields)
)]
pub enum ForwardPass {
    Opaque,
    Blend,
    Shadow,
    Instanced,
    AllLights { blend: bool },
    Tiled { blend: bool },
}

impl ForwardPass {
    pub const fn modules(self) -> (&'static str, &'static str) {
        let assets = self
            .layout()
            .shaders
            .raster_assets()
            .expect("reviewed standard raster template");
        (assets.vertex, assets.fragment)
    }

    const fn layout(self) -> &'static RasterProgramDescriptor<'static> {
        match self {
            Self::Opaque => &OPAQUE,
            Self::Blend => &BLEND,
            Self::Shadow => &SHADOW,
            Self::Instanced => &INSTANCING_LAYOUT,
            Self::AllLights { blend } => forward_plus::layout(false, blend),
            Self::Tiled { blend } => forward_plus::layout(true, blend),
        }
    }

    /// A CPU graph can reserve and inspect the pass with no shader assets.
    pub const fn metadata(self) -> ManagedRasterProgram {
        // SAFETY: Each reviewed layout carries no executable binaries.
        unsafe { ManagedRasterProgram::from_trusted_descriptor(self.layout()) }
    }

    /// Import the two selected stages and associate them with their fixed pass ABI.
    pub fn import(
        self,
        format: crate::shader_assets::ShaderFormat,
        vertex: &[u8],
        fragment: &[u8],
    ) -> Result<ManagedRasterProgram, sashiko_renderer_core::program::ShaderImportError> {
        let layout = self.layout();
        let assets = layout
            .shaders
            .raster_assets()
            .expect("reviewed standard raster template");
        let shaders = crate::shader_assets::raster(
            format,
            self.modules(),
            vertex,
            fragment,
            assets.inline_constants,
            assets.nonfiltering,
        )?;
        // SAFETY: The selected stages' reviewed digests bind them to this exact immutable ABI.
        unsafe { ManagedRasterProgram::from_trusted_template(layout, shaders) }
    }
}

/// HDR PBR Program for opaque and alpha-mask geometry.
pub const fn opaque_program() -> ManagedRasterProgram {
    // SAFETY: Pinned modules/reflection exactly match the declared 48-byte stream,
    // camera, material and bounded probe UBO prefixes, 21 bindings and every image/sampler pairing.
    // All dynamic shadow indices are clamped to four matrices/vectors. Sampling
    // uses normalized coordinates/explicit LOD and native-bounded selected Views.
    // Gradients precede any discard. Arithmetic has guarded normalization and
    // divisions. There are no storage, depth, sample-mask, atomic or undeclared
    // side effects and no inter-draw synchronization or optional capabilities.
    // Source/binary/ABI replacement invalidates this reviewed guarantee.
    unsafe { ManagedRasterProgram::from_trusted_descriptor(&OPAQUE) }
}
/// HDR PBR Program for ordered alpha blending against loaded depth.
pub const fn blend_program() -> ManagedRasterProgram {
    // SAFETY: Identical immutable contract to opaque_program; only fixed alpha
    // blending and loaded, read-only depth differ. Caller orders transparent draws.
    unsafe { ManagedRasterProgram::from_trusted_descriptor(&BLEND) }
}
/// Depth-only cascaded shadow Program with material coverage testing.
pub const fn shadow_program() -> ManagedRasterProgram {
    // SAFETY: Declared position/UV, 464/64-byte UBOs and sampled alpha exactly
    // match generated modules. The four-byte inline index is clamped to 0..3
    // before Uniform-array access (the inline block itself has no array).
    // FS only discards: no color/depth/storage/sample-mask/stencil output. It
    // rejects BLEND, one-sided back faces and authored MASK holes before depth.
    unsafe { ManagedRasterProgram::from_trusted_descriptor(&SHADOW) }
}
/// Inline placement data size in bytes for the placement Program.
pub const INSTANCE_INLINE_BYTES: u32 = 68;

static INSTANCING_LAYOUT: RasterProgramDescriptor = RasterProgramDescriptor {
    shaders: raster_assets!(
        raster: ("pbr_instancing.vert", "pbr.frag"),
        inline_constants: Some(sashiko_renderer_core::program::D3D12InlineConstantBinding { register: 7, space: 0 }),
        nonfiltering: &[],
    ),
    parameters: RasterParameterLayout {
        size: INSTANCE_INLINE_BYTES,
        stages: ShaderStages::VERTEX,
    },
    ..OPAQUE_LAYOUT
};
/// A prepass shares the ordinary shaders and their full binding contract.
/// The receiver for half-resolution indirect shadows has its own cleared D32.
macro_rules! opaque_variants {
    ($plain:path) => {{
        static LOADED: RasterProgramDescriptor = RasterProgramDescriptor {
            depth: DepthState::Required {
                compare: CompareOp::LessEqual,
                write: false,
                require_load: true,
            },
            ..$plain
        };
        [&$plain, &LOADED]
    }};
}

pub(crate) fn after_depth(plain: &ManagedRasterProgram) -> ManagedRasterProgram {
    use super::transforms::{character_full, character_small, full, small};
    static VARIANTS: &[OpaqueVariants] = &[
        opaque_variants!(OPAQUE),
        opaque_variants!(forward_plus::REFERENCE_OPAQUE),
        opaque_variants!(forward_plus::TILED_OPAQUE),
        opaque_variants!(small::FORWARD),
        opaque_variants!(small::ALL_LIGHTS),
        opaque_variants!(small::FORWARD_PLUS),
        opaque_variants!(full::FORWARD),
        opaque_variants!(full::ALL_LIGHTS),
        opaque_variants!(full::FORWARD_PLUS),
        opaque_variants!(character_small::SUN),
        opaque_variants!(character_small::ALL),
        opaque_variants!(character_small::TILED),
        opaque_variants!(character_full::SUN),
        opaque_variants!(character_full::ALL),
        opaque_variants!(character_full::TILED),
    ];
    let loaded = VARIANTS
        .iter()
        .find(|p| plain.uses_template(p[0]))
        .expect("standard Forward opaque program")[1];
    // SAFETY: Same reviewed shader and ABI as the base program. The opaque
    // pass always loads the D32 produced with identical coverage.
    unsafe { ManagedRasterProgram::from_trusted_descriptor(loaded) }
}

pub(crate) fn world_id_program() -> ManagedRasterProgram {
    static ID: RasterProgramDescriptor = RasterProgramDescriptor {
        parameters: RasterParameterLayout {
            size: 4,
            stages: ShaderStages::VERTEX,
        },
        color_outputs: &[ImageFormat::Rg32Uint],
        shaders: raster_assets!(
            raster: ("visibility.vert", "visibility.frag"),
            inline_constants: Some(sashiko_renderer_core::program::D3D12InlineConstantBinding{register:7,space:0}),
            nonfiltering: &[],
        ),
        ..SHADOW_LAYOUT
    };
    // SAFETY: Camera depth coverage with a single inline draw ID and one
    // unsigned, nonblended RG32 target. Resolution checks both stage digests.
    unsafe { ManagedRasterProgram::from_trusted_descriptor(&ID) }
}

pub(crate) fn world_depth_program() -> ManagedRasterProgram {
    static CAMERA_DEPTH: RasterProgramDescriptor = RasterProgramDescriptor {
        parameters: NO_PARAMETERS,
        shaders: raster_assets!(
            raster: ("depth.vert", "shadow.frag"),
            inline_constants: None,
            nonfiltering: &[],
        ),
        ..SHADOW_LAYOUT
    };
    // SAFETY: The vertex shader only projects the supplied world position.
    // Its material and coverage inputs are the reviewed shadow ABI.
    unsafe { ManagedRasterProgram::from_trusted_descriptor(&CAMERA_DEPTH) }
}

type OpaqueVariants = [&'static RasterProgramDescriptor<'static>; 2];
type SurfaceVariants = [[[Option<OpaqueVariants>; 2]; 4]; 2];

fn surface_variants() -> &'static [(&'static RasterProgramDescriptor<'static>, SurfaceVariants)] {
    const fn attributes(packed: bool) -> [VertexAttribute; 5] {
        [
            PbrVertex::ATTRIBUTES[0],
            PbrVertex::ATTRIBUTES[1],
            PbrVertex::ATTRIBUTES[2],
            PbrVertex::ATTRIBUTES[3],
            VertexAttribute {
                location: 4,
                stream: 1,
                offset: 0,
                format: if packed {
                    VertexFormat::Float32x3
                } else {
                    VertexFormat::Float32x2
                },
            },
        ]
    }
    use super::transforms::appended;
    const fn table(binding: u32) -> BindingLayout {
        BindingLayout {
            group: 0,
            binding,
            kind: BindingType::SampledImage,
            stages: ShaderStages::FRAGMENT,
            min_size: 0,
        }
    }
    const fn has_tile_masks(bindings: &[BindingLayout]) -> bool {
        let mut i = 0;
        while i < bindings.len() {
            if bindings[i].group == 0 && bindings[i].binding == 3 {
                return true;
            }
            i += 1;
        }
        false
    }
    // The additional sampled view stores lossless sky visibility and integer
    // metadata. Keep every prepared layout within the portable 16-texture limit.
    const fn fits_auxiliary_image(layout: &RasterProgramDescriptor) -> bool {
        let mut sampled = 0;
        let mut i = 0;
        while i < layout.bindings.len() {
            if matches!(
                layout.bindings[i].kind,
                BindingType::SampledImage | BindingType::SampledDepth
            ) && layout.bindings[i].stages.contains(ShaderStages::FRAGMENT)
            {
                sampled += 1;
            }
            i += 1;
        }
        sampled < 16
    }
    macro_rules! compact_variants {
        ($layout:ident, $vs:expr, $fs:expr) => {{
            const N: usize = $layout.bindings.len() + 1;
            static COMPACT: RasterProgramDescriptor = RasterProgramDescriptor {
                bindings: &appended::<_, N>($layout.bindings, image(2, 6)),
                binding_bytes: &appended::<_, N>($layout.binding_bytes, 0),
                shaders: raster_assets!(
                    raster: ($vs, concat!("compact_", $fs)),
                    inline_constants: Some(sashiko_renderer_core::program::D3D12InlineConstantBinding { register: 7, space: 0 }),
                    nonfiltering: $layout.shaders.webgpu_nonfiltering_samplers(),
                ),
                ..$layout
            };
            static COMPACT_PACKED: RasterProgramDescriptor = RasterProgramDescriptor {
                secondary_vertex_stride: 12,
                vertex_attributes: &attributes(true),
                ..COMPACT
            };
            if fits_auxiliary_image(&$layout) {
                [Some(opaque_variants!(COMPACT)), Some(opaque_variants!(COMPACT_PACKED))]
            } else {
                [None, None]
            }
        }};
    }
    macro_rules! variants {
        ($base:path, $vs:literal, $fs:literal, $shadow_vs:literal, $shadow_fs:literal, $receiver_fs:literal, $size:literal) => {{
            static UV: RasterProgramDescriptor = RasterProgramDescriptor {
                secondary_vertex_stride: 8,
                vertex_attributes: &attributes(false),
                parameters: RasterParameterLayout { size: $size, stages: ShaderStages::VERTEX },
                shaders: raster_assets!(
                    raster: ($vs, $fs),
                    inline_constants: Some(sashiko_renderer_core::program::D3D12InlineConstantBinding { register: 7, space: 0 }),
                    nonfiltering: $base.shaders.webgpu_nonfiltering_samplers(),
                ),
                ..$base
            };
            static PACKED: RasterProgramDescriptor = RasterProgramDescriptor {
                secondary_vertex_stride: 12,
                vertex_attributes: &attributes(true),
                ..UV
            };
            const N: usize = $base.bindings.len();

            static SHADOW: RasterProgramDescriptor = RasterProgramDescriptor {
                bindings: &appended::<_, { N + 1 }>($base.bindings, table(5)),
                binding_bytes: &appended::<_, { N + 1 }>($base.binding_bytes, 0),
                shaders: raster_assets!(
                    raster: ($shadow_vs, $shadow_fs),
                    inline_constants: Some(sashiko_renderer_core::program::D3D12InlineConstantBinding { register: 7, space: 0 }),
                    nonfiltering: $base.shaders.webgpu_nonfiltering_samplers(),
                ),
                ..UV
            };
            static SHADOW_PACKED: RasterProgramDescriptor = RasterProgramDescriptor {
                vertex_attributes: PACKED.vertex_attributes,
                secondary_vertex_stride: PACKED.secondary_vertex_stride,
                ..SHADOW
            };
            static RECEIVER: RasterProgramDescriptor = RasterProgramDescriptor {
                color_outputs: &[ImageFormat::Rgba16Float],
                shaders: raster_assets!(
                    raster: ($shadow_vs, $receiver_fs),
                    inline_constants: Some(sashiko_renderer_core::program::D3D12InlineConstantBinding { register: 7, space: 0 }),
                    nonfiltering: $base.shaders.webgpu_nonfiltering_samplers(),
                ),
                ..SHADOW
            };
            static RECEIVER_PACKED: RasterProgramDescriptor = RasterProgramDescriptor {
                secondary_vertex_stride: 12,
                vertex_attributes: PACKED.vertex_attributes,
                ..RECEIVER
            };
            static RESOLVE: RasterProgramDescriptor = RasterProgramDescriptor {
                bindings: if has_tile_masks($base.bindings) {
                    &appended::<_, { N + 1 }>($base.bindings, table(6))
                } else { &appended::<_, { N + 2 }>(SHADOW.bindings, table(6)) },
                binding_bytes: if has_tile_masks($base.bindings) {
                    &appended::<_, { N + 1 }>($base.binding_bytes, 0)
                } else { &appended::<_, { N + 2 }>(SHADOW.binding_bytes, 0) },
                shaders: raster_assets!(
                    raster: ($shadow_vs, concat!("half_", $shadow_fs)),
                    inline_constants: Some(sashiko_renderer_core::program::D3D12InlineConstantBinding { register: 7, space: 0 }),
                    nonfiltering: $base.shaders.webgpu_nonfiltering_samplers(),
                ),
                ..SHADOW
            };
            static RESOLVE_PACKED: RasterProgramDescriptor = RasterProgramDescriptor {
                secondary_vertex_stride: 12,
                vertex_attributes: PACKED.vertex_attributes,
                ..RESOLVE
            };
            (&$base, [[
                [Some(opaque_variants!(UV)), Some(opaque_variants!(PACKED))], [Some(opaque_variants!(SHADOW)), Some(opaque_variants!(SHADOW_PACKED))],
                [Some([&RECEIVER;2]), Some([&RECEIVER_PACKED;2])], [Some(opaque_variants!(RESOLVE)), Some(opaque_variants!(RESOLVE_PACKED))],
            ], [
                compact_variants!(UV, $vs, $fs),
                compact_variants!(SHADOW, $shadow_vs, $shadow_fs),
                [Some([&RECEIVER;2]), Some([&RECEIVER_PACKED;2])],
                compact_variants!(RESOLVE, $shadow_vs, concat!("half_", $shadow_fs)),
            ]])
        }};
    }
    static VARIANTS: &[(&RasterProgramDescriptor, SurfaceVariants)] = &[
        variants!(
            OPAQUE,
            "pbr_lightmap.vert",
            "pbr.frag",
            "pbr_lightmap.vert",
            "pbr_indirect_shadow.frag",
            "receiver_pbr_indirect_shadow.frag",
            4
        ),
        variants!(
            deferred::GBUFFER_LAYOUT,
            "gbuffer_lightmap.vert",
            "gbuffer.frag",
            "pbr_lightmap.vert",
            "gbuffer_indirect_shadow.frag",
            "receiver_pbr_indirect_shadow.frag",
            4
        ),
        variants!(
            forward_plus::REFERENCE_OPAQUE,
            "pbr_lightmap.vert",
            "pbr_all_lights.frag",
            "pbr_lightmap.vert",
            "pbr_all_lights_indirect_shadow.frag",
            "receiver_pbr_indirect_shadow.frag",
            4
        ),
        variants!(
            forward_plus::TILED_OPAQUE,
            "pbr_lightmap.vert",
            "pbr_forward_plus.frag",
            "pbr_lightmap.vert",
            "pbr_forward_plus_indirect_shadow.frag",
            "receiver_pbr_indirect_shadow.frag",
            4
        ),
        variants!(
            super::transforms::small::FORWARD,
            "pbr_lightmap_transformed_small.vert",
            "pbr_transformed.frag",
            "pbr_lightmap_transformed_small.vert",
            "pbr_transformed_indirect_shadow.frag",
            "receiver_pbr_transformed_indirect_shadow.frag",
            8
        ),
        variants!(
            super::transforms::small::ALL_LIGHTS,
            "pbr_lightmap_transformed_small.vert",
            "pbr_all_lights_transformed.frag",
            "pbr_lightmap_transformed_small.vert",
            "pbr_all_lights_transformed_indirect_shadow.frag",
            "receiver_pbr_transformed_indirect_shadow.frag",
            8
        ),
        variants!(
            super::transforms::small::FORWARD_PLUS,
            "pbr_lightmap_transformed_small.vert",
            "pbr_forward_plus_transformed.frag",
            "pbr_lightmap_transformed_small.vert",
            "pbr_forward_plus_transformed_indirect_shadow.frag",
            "receiver_pbr_transformed_indirect_shadow.frag",
            8
        ),
        variants!(
            super::transforms::small::DEFERRED,
            "gbuffer_lightmap_transformed_small.vert",
            "gbuffer_transformed.frag",
            "pbr_lightmap_transformed_small.vert",
            "gbuffer_transformed_indirect_shadow.frag",
            "receiver_pbr_transformed_indirect_shadow.frag",
            8
        ),
        variants!(
            super::transforms::full::FORWARD,
            "pbr_lightmap_transformed.vert",
            "pbr_transformed.frag",
            "pbr_lightmap_transformed.vert",
            "pbr_transformed_indirect_shadow.frag",
            "receiver_pbr_transformed_indirect_shadow.frag",
            8
        ),
        variants!(
            super::transforms::full::ALL_LIGHTS,
            "pbr_lightmap_transformed.vert",
            "pbr_all_lights_transformed.frag",
            "pbr_lightmap_transformed.vert",
            "pbr_all_lights_transformed_indirect_shadow.frag",
            "receiver_pbr_transformed_indirect_shadow.frag",
            8
        ),
        variants!(
            super::transforms::full::FORWARD_PLUS,
            "pbr_lightmap_transformed.vert",
            "pbr_forward_plus_transformed.frag",
            "pbr_lightmap_transformed.vert",
            "pbr_forward_plus_transformed_indirect_shadow.frag",
            "receiver_pbr_transformed_indirect_shadow.frag",
            8
        ),
        variants!(
            super::transforms::full::DEFERRED,
            "gbuffer_lightmap_transformed.vert",
            "gbuffer_transformed.frag",
            "pbr_lightmap_transformed.vert",
            "gbuffer_transformed_indirect_shadow.frag",
            "receiver_pbr_transformed_indirect_shadow.frag",
            8
        ),
    ];
    VARIANTS
}

/// Whether every lightmapped draw program in this prepared set can read an auxiliary
/// image. Templates retain their identity when imported from a shader package.
pub fn supports_compact_surface_pages(
    preparation: &sashiko_renderer_core::capacity::Preparation,
) -> bool {
    !surface_variants().iter().any(|(_, [regular, compact])| {
        regular
            .iter()
            .flatten()
            .zip(compact.iter().flatten())
            .any(|(regular, compact)| {
                compact.is_none()
                    && regular.is_some_and(|templates| {
                        preparation.working_set().raster.iter().any(|request| {
                            templates.iter().any(|t| request.program.uses_template(t))
                        })
                    })
            })
    })
}

/// Resolve a baked surface variant of a standard world-space PBR program.
pub(crate) fn lightmapped_program(
    base: &ManagedRasterProgram,
    packed: bool,
    shadowed: crate::pbr::indirect_shadow::ShadowStage,
    compact: bool,
    prepass: bool,
) -> Option<ManagedRasterProgram> {
    surface_variants().iter().find_map(|(plain, variants)| {
        if base.uses_template(plain) {
            let template = variants[usize::from(compact)][shadowed as usize][usize::from(packed)]?
                [usize::from(prepass)];
            // SAFETY: Each immutable template pairs the reviewed shader with its UV
            // stream, constant ranges and sampled views. Compact loads clamp to the view.
            Some(unsafe { ManagedRasterProgram::from_trusted_descriptor(template) })
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "vulkan")]
    #[test]
    #[ignore = "requires cargo xtask shaders cook"]
    fn cooked_shader_deferred_planning_and_import_select_the_same_lightmap_variants() {
        use crate::pbr::indirect_shadow::ShadowStage;
        use crate::shader_assets::ShaderFormat;
        use deferred::DeferredPrograms;

        let metadata = DeferredPrograms::metadata(false);
        let imported = DeferredPrograms::import(ShaderFormat::SpirV, false, |name| {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../crates/sashiko-renderer/standard-shaders/vulkan");
            Ok(std::fs::read(root.join(format!("{name}.spv")))?)
        })
        .unwrap();
        assert!(!metadata.geometry().same(imported.geometry()));
        for packed in [false, true] {
            for stage in [
                ShadowStage::Off,
                ShadowStage::Full,
                ShadowStage::Receiver,
                ShadowStage::Resolve,
            ] {
                for compact in [false, true] {
                    let planned =
                        lightmapped_program(metadata.geometry(), packed, stage, compact, false)
                            .unwrap();
                    let executable =
                        lightmapped_program(imported.geometry(), packed, stage, compact, false)
                            .unwrap();
                    assert!(planned.same(&executable));
                    assert_eq!(
                        planned.bindings().contains(&image(2, 6)),
                        compact && stage != ShadowStage::Receiver
                    );
                }
            }
        }
    }

    #[test]
    fn tiled_half_resolution_resolve_fits_portable_fragment_texture_limit() {
        let base = forward_plus::raster_program(true, false);
        let resolve = lightmapped_program(
            &base,
            false,
            crate::pbr::indirect_shadow::ShadowStage::Resolve,
            false,
            false,
        )
        .unwrap();
        let textures = resolve
            .bindings()
            .iter()
            .filter(|b| {
                matches!(
                    b.kind,
                    BindingType::SampledImage | BindingType::SampledDepth
                ) && b.stages.contains(ShaderStages::FRAGMENT)
            })
            .count();
        assert!(textures <= 16);
        let mut plan =
            sashiko_renderer_core::capacity::Preparation::new(std::num::NonZeroUsize::MIN);
        assert!(supports_compact_surface_pages(&plan));
        plan.add_working_set(sashiko_renderer_core::capacity::WorkingSet {
            raster: &[sashiko_renderer_core::program::RasterPipelineRequest {
                program: resolve,
                sample_count: sashiko_renderer_core::graph::SampleCount::X1,
            }],
            ..Default::default()
        })
        .unwrap();
        assert!(!supports_compact_surface_pages(&plan));
        assert!(
            lightmapped_program(
                &base,
                false,
                crate::pbr::indirect_shadow::ShadowStage::Resolve,
                true,
                false
            )
            .is_none()
        );
    }

    #[test]
    #[ignore = "requires cargo xtask shaders cook"]
    fn cooked_shader_vertex_clip_arithmetic_keeps_one_noncontracted_operation_tree() {
        use std::collections::BTreeSet;
        // SPIR-V's fixed binary grammar: Decorate=71, FAdd=129,
        // VectorTimesScalar=142, MatrixTimesVector=145, NoContraction=42.
        // Shader generation also validates the complete module with spirv-val.
        let words: Vec<_> = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("standard-shaders/vulkan/pbr.vert.spv"),
        )
        .unwrap()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| u32::from_le_bytes(*bytes))
        .collect();
        let mut cursor = 5;
        let mut decorated = BTreeSet::new();
        let mut products = Vec::new();
        let mut additions = Vec::new();
        while cursor < words.len() {
            let length = (words[cursor] >> 16) as usize;
            assert!(length > 0 && cursor + length <= words.len());
            let instruction = &words[cursor..cursor + length];
            match instruction[0] & 0xffff {
                71 if instruction[2] == 42 => {
                    decorated.insert(instruction[1]);
                }
                129 => additions.push((instruction[2], [instruction[3], instruction[4]])),
                142 => products.push(instruction[2]),
                145 => panic!("implicit matrix-dot reassociation is outside the PBR clip contract"),
                _ => {}
            }
            cursor += length;
        }
        assert_eq!(products.len(), 3);
        assert_eq!(additions.len(), 3);
        for id in products
            .iter()
            .copied()
            .chain(additions.iter().map(|value| value.0))
        {
            assert!(
                decorated.contains(&id),
                "clip arithmetic lacks NoContraction"
            );
        }
        assert_eq!(additions[0].1, [products[0], products[1]]);
        assert_eq!(additions[1].1, [additions[0].0, products[2]]);
        assert_eq!(additions[2].1[0], additions[1].0);
    }

    #[test]
    fn opaque_and_blend_keep_distinct_depth_contracts() {
        let opaque = opaque_program();
        let blend = blend_program();
        assert_eq!(opaque.parameter_size(), 0);
        assert_eq!(opaque.vertex_stride(), 48);
        assert_eq!(opaque.color_outputs(), &[ImageFormat::Rgba16Float]);
        assert!(matches!(
            opaque.depth(),
            DepthState::Required { write: true, .. }
        ));
        assert!(matches!(
            blend.depth(),
            DepthState::Required {
                write: false,
                require_load: true,
                ..
            }
        ));
        assert_eq!(blend.blend(), BlendState::Alpha);
        assert_eq!(opaque.bindings().len(), opaque.binding_bytes().len());
    }

    #[test]
    fn surface_and_shadow_programs_declare_their_per_map_sampler_pairs() {
        let expected = [pair(1, 0, 4), pair(1, 1, 5), pair(1, 2, 6), pair(1, 3, 7)];
        for program in [
            opaque_program(),
            blend_program(),
            ForwardPass::Instanced.metadata(),
            deferred::DeferredPrograms::metadata(false)
                .geometry()
                .clone(),
            forward_plus::raster_program(false, false),
            forward_plus::raster_program(true, false),
            forward_plus::raster_program(true, true),
        ] {
            let material_pairs: Vec<_> = program
                .sampling_pairs()
                .iter()
                .copied()
                .filter(|pair| pair.image_group == 1)
                .collect();
            assert_eq!(material_pairs, expected);
        }
        assert_eq!(shadow_program().sampling_pairs(), &expected[..1]);
    }

    #[test]
    #[ignore = "requires cargo xtask shaders cook"]
    fn cooked_shader_real_shader_reflection_matches_the_host_vertex_and_binding_abi() {
        use std::collections::BTreeMap;
        let vertex: serde_json::Value = serde_json::from_str(&crate::shader_assets::reflection(
            "pbr.vert.spirv-reflection.json",
        ))
        .unwrap();
        let fragment: serde_json::Value = serde_json::from_str(&crate::shader_assets::reflection(
            "pbr.frag.spirv-reflection.json",
        ))
        .unwrap();
        let actual_inputs: BTreeMap<_, _> = vertex["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|input| {
                (
                    input["location"].as_u64().unwrap(),
                    input["type"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            actual_inputs,
            BTreeMap::from([(0, "vec3"), (1, "vec3"), (2, "vec4"), (3, "vec2")])
        );
        let program = opaque_program();
        let mut reflected: BTreeMap<(u32, u32), (BindingType, u64, ShaderStages)> = BTreeMap::new();
        for (module, stages) in [
            (&vertex, ShaderStages::VERTEX),
            (&fragment, ShaderStages::FRAGMENT),
        ] {
            assert!(module.get("push_constants").is_none());
            for (key, kind) in [
                ("ubos", BindingType::Uniform),
                ("separate_images", BindingType::SampledImage),
                ("separate_samplers", BindingType::Sampler),
            ] {
                for entry in module[key].as_array().into_iter().flatten() {
                    let coordinate = (
                        entry["set"].as_u64().unwrap() as u32,
                        entry["binding"].as_u64().unwrap() as u32,
                    );
                    let size = entry["block_size"].as_u64().unwrap_or(0);
                    let value =
                        reflected
                            .entry(coordinate)
                            .or_insert((kind, size, ShaderStages::EMPTY));
                    assert_eq!((value.0, value.1), (kind, size));
                    value.2 = value.2.union(stages);
                    if key == "ubos" {
                        let members = module["types"][entry["type"].as_str().unwrap()]["members"]
                            .as_array()
                            .unwrap();
                        let offsets: Vec<_> = members
                            .iter()
                            .map(|member| member["offset"].as_u64().unwrap())
                            .collect();
                        assert_eq!(
                            offsets,
                            if size == VIEW_BYTES as u64 {
                                vec![0, 64, 80, 96, 112, 128, 384, 400, 416, 432, 448]
                            } else if size == crate::pbr::ReflectionProbes::METADATA_BYTES as u64 {
                                vec![0, 12, 16, 28, 32, 288]
                            } else {
                                vec![0, 16, 32, 48]
                            }
                        );
                    }
                }
            }
        }
        assert_eq!(reflected.len(), program.bindings().len());
        for layout in program.bindings() {
            assert_eq!(
                reflected[&(layout.group, layout.binding)],
                (
                    layout.kind.descriptor_class(),
                    layout.min_size,
                    layout.stages
                )
            );
        }
        for (reflection, expected) in [
            (
                &crate::shader_assets::reflection("pbr.vert.reflection.txt"),
                &["cb0"][..],
            ),
            (
                &crate::shader_assets::reflection("pbr.frag.reflection.txt"),
                &[
                    "cb0",
                    "cb1",
                    "t0,space1",
                    "t1,space1",
                    "t2,space1",
                    "t3,space1",
                    "s4,space1",
                    "s5,space1",
                    "s6,space1",
                    "s7,space1",
                    "t0,space2",
                    "t1,space2",
                    "t2,space2",
                    "s3,space2",
                    "t4,space2",
                    "cb5,space2",
                    "t0,space3",
                    "t1,space3",
                    "t2,space3",
                    "t3,space3",
                    "s4,space3",
                ][..],
            ),
        ] {
            let resources = reflection
                .split_once("; Resource Bindings:")
                .unwrap()
                .1
                .split_once("; ViewId state:")
                .unwrap()
                .0;
            let actual: Vec<_> = resources
                .lines()
                .filter(|line| line.trim_end().ends_with(" 1"))
                .map(|line| line.split_whitespace().rev().nth(1).unwrap())
                .collect();
            assert_eq!(actual.len(), expected.len());
            for binding in expected {
                assert!(actual.contains(binding), "missing DXIL binding {binding}");
            }
        }
    }
    #[test]
    #[ignore = "requires cargo xtask shaders cook"]
    fn cooked_shader_shadow_fragment_and_cascade_parameter_match_the_declared_depth_only_contract()
    {
        let program = shadow_program();
        assert!(program.is_depth_only());
        assert_eq!(program.parameter_size(), 4);
        assert_eq!(program.parameter_layout().stages, ShaderStages::VERTEX);
        assert_eq!(program.bindings().len(), 4);
        assert!(matches!(
            program.depth(),
            DepthState::Required { write: true, .. }
        ));
        let vertex: serde_json::Value = serde_json::from_str(&crate::shader_assets::reflection(
            "shadow.vert.spirv-reflection.json",
        ))
        .unwrap();
        let fragment: serde_json::Value = serde_json::from_str(&crate::shader_assets::reflection(
            "shadow.frag.spirv-reflection.json",
        ))
        .unwrap();
        assert_eq!(vertex["ubos"][0]["block_size"], VIEW_BYTES);
        let push = &vertex["push_constants"][0];
        let members = vertex["types"][push["type"].as_str().unwrap()]["members"]
            .as_array()
            .unwrap();
        assert_eq!(members.len(), 1);
        assert_eq!(members[0]["type"], "uint");
        assert_eq!(members[0]["offset"], 0);
        assert!(fragment.get("outputs").is_none());
        assert!(fragment.get("push_constants").is_none());
        assert_eq!(fragment["ubos"][0]["block_size"], MATERIAL_BYTES);
        assert_eq!(fragment["separate_images"][0]["set"], 1);
        assert_eq!(fragment["separate_images"][0]["binding"], 0);
        assert_eq!(fragment["separate_samplers"][0]["binding"], 4);
        let dxil = &crate::shader_assets::reflection("shadow.vert.reflection.txt");
        assert!(dxil.contains("cb7"));
        assert!(
            !&crate::shader_assets::reflection("shadow.frag.reflection.txt").contains("SV_Target")
        );
    }
}
