//! The native visibility ABI. Only these reviewed recipes can create a
//! command producer or consume its table. Scene data never selects a binary.
use super::{PbrShaderAssets, ShaderFormat};
use crate::{
    material::{ArgumentLayout, MaterialProjection},
    passes::pbr,
    pbr::{SceneLimits, indirect_shadow::ShadowStage},
};
use sashiko_material::MaterialTemplate;
use sashiko_renderer_core::{
    ImageFormat,
    graph::GraphError,
    program::{
        BindingLayout, BindingType as Kind, ComputeProgramDescriptor, DispatchContract,
        DispatchWorkgroups as Domain, ManagedProgram, ShaderBinaries, ShaderStages, WHOLE_BINDING,
    },
};

// transform page, vertex, index, chart and pixel list. Keep this in sync
// with visibility/dispatch_sizes.hlsli, including the D3D12 root budget.
const SIZE_WORDS: u32 = 5;
pub(crate) const GROUP_BYTES: u64 = 256;
pub(crate) const DRAW_BYTES: u64 = 32;
pub(crate) const PREFIX: &str = "visibility_prefix.comp";
pub(crate) const COUNT: &str = "visibility count";
pub(crate) const SCAN: &str = "visibility prefix";
pub(crate) const SCATTER: &str = "visibility scatter";
pub(crate) const SHADE: &str = "visibility shade";
pub(crate) const RESOLVE: &str = "visibility resolve";

#[derive(Clone, Copy)]
pub(crate) struct Planes(pub(crate) usize);
impl Planes {
    pub(crate) fn for_assets(assets: &PbrShaderAssets) -> Self {
        #[cfg(feature = "quality-capture")]
        if assets.quality_capture {
            return Self(5);
        }
        Self(1 + assets.surfaces)
    }
    pub(crate) fn stride(self) -> u64 {
        (1 + self.0 as u64) * 8
    }
    fn name(self, stage: &str) -> String {
        let prefix = match self.0 {
            1 => "",
            3 => "ao_",
            4 => "reflect_",
            5 => "qa_ao_",
            _ => unreachable!(),
        };
        format!("{prefix}visibility_{stage}.comp")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Variant {
    pub(crate) tiled: bool,
    pub(crate) compact: bool,
    pub(crate) stage: ShadowStage,
}
impl Variant {
    fn name(self, p: Planes) -> String {
        let tiled = if self.tiled { "_tiled" } else { "" };
        let compact = if self.compact { "_compact" } else { "" };
        let shadow = match self.stage {
            ShadowStage::Off => "",
            ShadowStage::Full => "_shadow",
            ShadowStage::Resolve => "_half",
            ShadowStage::Receiver => unreachable!(),
        };
        p.name(&format!("shade{tiled}{compact}{shadow}"))
    }
    pub(crate) fn variants(limits: SceneLimits) -> impl Iterator<Item = Self> {
        let charts = limits.max_lightmapped_draws > 0;
        [false, true]
            .into_iter()
            .filter(move |&v| !v || limits.max_local_lights > 0)
            .flat_map(move |tiled| {
                [false, true]
                    .into_iter()
                    .filter(move |&v| !v || charts)
                    .flat_map(move |compact| {
                        [ShadowStage::Off, ShadowStage::Full, ShadowStage::Resolve]
                            .into_iter()
                            .filter(move |&stage| {
                                stage == ShadowStage::Off
                                    || (charts && limits.max_indirect_shadow_capsules > 0)
                            })
                            .map(move |stage| Self {
                                tiled,
                                compact,
                                stage,
                            })
                    })
            })
    }
}

#[cfg(feature = "shader-planning")]
pub(crate) fn modules(p: Planes, limits: SceneLimits) -> impl Iterator<Item = String> {
    [
        p.name("count"),
        PREFIX.into(),
        p.name("scatter"),
        p.name("resolve"),
    ]
    .into_iter()
    .chain(Variant::variants(limits).map(move |v| v.name(p)))
}

fn slot(group: u32, binding: u32, kind: Kind, min_size: u64) -> BindingLayout {
    BindingLayout {
        group,
        binding,
        kind,
        min_size,
        stages: ShaderStages::COMPUTE,
    }
}

fn import(
    assets: &PbrShaderAssets,
    name: &str,
    material: Option<&MaterialTemplate>,
    local: [u32; 3],
    domain: Domain<'_>,
    slots: &[BindingLayout],
) -> Result<ManagedProgram, GraphError> {
    let spans: Vec<_> = slots
        .iter()
        .map(|b| match b.kind {
            Kind::StorageRead if b.binding == 13 => DRAW_BYTES,
            Kind::StorageRead | Kind::StorageWrite | Kind::StorageReadWrite => WHOLE_BINDING,
            _ => b.min_size,
        })
        .collect();
    let dispatch = DispatchContract {
        workgroups: domain,
        bytes: &spans,
    };
    let error = |e| GraphError::invalid_input(format!("visibility {name}: {e}"));
    let Some(library) = &assets.library else {
        return ManagedProgram::for_planning(local, slots, dispatch).map_err(error);
    };
    let format = library.stages.format();
    if format == ShaderFormat::Wgsl {
        return Err(GraphError::invalid_input(
            "Visibility Buffer requires Vulkan or D3D12",
        ));
    }
    let bytes = if let Some(t) = material {
        assets.reviewed_material_stage(&format!("materials/{}/{name}", t.shader_key()))?
    } else {
        #[cfg(feature = "quality-capture")]
        let embedded = crate::quality::shader(format, name);
        #[cfg(not(feature = "quality-capture"))]
        let embedded: Option<&[u8]> = None;
        let data = if let Some(data) = embedded {
            data.to_vec()
        } else {
            (library.read)(name).map_err(GraphError::invalid_input)?
        };
        crate::shader_assets::verify(format, name, &data).map_err(error)?;
        data
    };
    let shaders = match format {
        ShaderFormat::SpirV => ShaderBinaries::vulkan(bytes),
        ShaderFormat::Dxil => ShaderBinaries::d3d12(bytes)
            .with_d3d12_buffer_sizes::<SIZE_WORDS>(if domain == Domain::Indirect { 8 } else { 0 }),
        ShaderFormat::Wgsl => unreachable!(),
    };
    // SAFETY: Only the private inventory below calls import. Modules and
    // interfaces are pinned by name and digest. Count clears every list
    // element; scatter uses bounded atomics. The single-lane prefix encoder
    // covers every packed command and clamps both dimensions. Shade uses
    // descriptor sizes, checks each index and writes one unique list slot
    // for any legal command. Resolve covers every texel of matching views.
    unsafe {
        ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
            entry: "main",
            workgroup_size: local,
            bindings: slots,
            dispatch,
            shaders,
        })
    }
    .map_err(error)
}

#[cfg(feature = "shader-planning")]
pub(crate) fn world_modules(p: Planes) -> [String; 3] {
    let (vs, ps) = crate::world::WorldPrograms::ID_MODULES;
    [vs.to_owned(), ps.to_owned(), p.name("world")]
}

/// Procedural vegetation supplies its own camera, typed plant records and
/// indirect geometry. It shares one compacted shading group across all bins.
pub(crate) struct Cover {
    pub(crate) coverage: sashiko_renderer_core::program::ManagedRasterProgram,
    pub(crate) shading: ManagedProgram,
}
impl Cover {
    pub(crate) fn new(assets: &PbrShaderAssets, p: Planes) -> Result<Self, GraphError> {
        use crate::world::{self, WorldPrograms};
        let (vs, ps) = WorldPrograms::ID_MODULES;
        let (format, v) = assets.lighting_stage(vs)?;
        let (_, f) = assets.lighting_stage(ps)?;
        let coverage = WorldPrograms::visibility(format, &v, &f)
            .map_err(|e| GraphError::invalid_input(e.to_string()))?;
        let shading = import(
            assets,
            &p.name("world"),
            None,
            [64, 1, 1],
            Domain::Indirect,
            &[
                slot(0, 0, Kind::Uniform, world::CAMERA),
                slot(0, 1, Kind::StorageRead, world::DATA),
                slot(0, 12, Kind::StorageReadWrite, p.stride()),
                slot(0, 13, Kind::StorageRead, DRAW_BYTES),
                slot(0, 14, Kind::SampledUint, 0),
            ],
        )?;
        Ok(Self { coverage, shading })
    }
}

pub(crate) struct Classification {
    pub(crate) count: ManagedProgram,
    pub(crate) prefix: ManagedProgram,
    pub(crate) scatter: ManagedProgram,
    pub(crate) resolve: ManagedProgram,
}
impl Classification {
    pub(crate) fn new(assets: &PbrShaderAssets, p: Planes) -> Result<Self, GraphError> {
        let classify = |name: &str, kind| {
            import(
                assets,
                &p.name(name),
                None,
                [8, 8, 1],
                Domain::ImageGrid2d {
                    group: 0,
                    binding: 0,
                    storage_scale: [1; 2],
                },
                &[
                    slot(0, 0, Kind::SampledUint, 0),
                    slot(0, 1, Kind::StorageReadWrite, GROUP_BYTES),
                    slot(0, 2, kind, p.stride()),
                ],
            )
        };
        let prefix = import(
            assets,
            PREFIX,
            None,
            [1; 3],
            Domain::EncodeIndirect,
            &[
                slot(0, 0, Kind::StorageReadWrite, GROUP_BYTES),
                slot(0, 1, Kind::StorageWrite, 12),
            ],
        )?;
        let mut slots = vec![
            slot(0, 0, Kind::StorageRead, p.stride()),
            slot(0, 1, Kind::Uniform, 16),
        ];
        for i in 0..p.0 {
            let format = if p.0 == 5 && i == 3 {
                ImageFormat::Rgba8Unorm
            } else {
                ImageFormat::Rgba16Float
            };
            slots.push(slot(1, i as u32, Kind::StorageImageWrite(format), 0));
        }
        Ok(Self {
            count: classify("count", Kind::StorageWrite)?,
            prefix,
            scatter: classify("scatter", Kind::StorageReadWrite)?,
            resolve: import(
                assets,
                &p.name("resolve"),
                None,
                [8, 8, 1],
                Domain::Image2d {
                    group: 1,
                    binding: 0,
                },
                &slots,
            )?,
        })
    }
}

pub(crate) fn shade(
    assets: &PbrShaderAssets,
    p: Planes,
    v: Variant,
    t: Option<&MaterialTemplate>,
) -> Result<ManagedProgram, GraphError> {
    let layout = t
        .map(|t| ArgumentLayout::for_template(t, MaterialProjection::Surface))
        .transpose()?;
    let slots = shade_slots(p, v, layout);
    import(assets, &v.name(p), t, [64, 1, 1], Domain::Indirect, &slots)
}

fn shade_slots(p: Planes, v: Variant, layout: Option<ArgumentLayout>) -> Vec<BindingLayout> {
    let base = if v.tiled {
        pbr::forward_plus::raster_program(true, false)
    } else {
        pbr::opaque_program()
    };
    let mut slots = Vec::new();
    for &b in base.bindings() {
        if let Some(args) = &layout {
            if b.group == 1 {
                continue;
            }
            if (b.group, b.binding) == (0, 1) {
                slots.push(slot(0, 1, Kind::Uniform, args.bytes as u64));
                for i in 0..args.maps {
                    slots.push(slot(1, i as u32, Kind::SampledImage, 0));
                    slots.push(slot(1, ArgumentLayout::sampler_slot(i), Kind::Sampler, 0));
                }
                continue;
            }
        }
        slots.push(BindingLayout {
            stages: ShaderStages::COMPUTE,
            ..b
        });
    }
    if v.stage == ShadowStage::Full || v.stage == ShadowStage::Resolve && !v.tiled {
        slots.push(slot(0, 5, Kind::SampledImage, 0));
    }
    if v.stage == ShadowStage::Resolve {
        slots.push(slot(0, 6, Kind::SampledImage, 0));
    }
    if v.compact {
        slots.push(slot(2, 6, Kind::SampledImage, 0));
    }
    for binding in 8..=11 {
        slots.push(slot(0, binding, Kind::StorageRead, 4));
    }
    slots.extend([
        slot(0, 12, Kind::StorageReadWrite, p.stride()),
        slot(0, 13, Kind::StorageRead, DRAW_BYTES),
        slot(0, 14, Kind::SampledUint, 0),
    ]);
    slots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn largest_native_material_fits_the_compute_root_signature() {
        let full = ArgumentLayout {
            maps: crate::material::MAX_MATERIAL_MAPS,
            bytes: 65536,
            projection: MaterialProjection::Surface,
            uv0: true,
            uv1: true,
            omit_tangent: false,
        };
        let slots = shade_slots(
            Planes(4),
            Variant {
                tiled: true,
                compact: true,
                stage: ShadowStage::Resolve,
            },
            Some(full),
        );
        // D3D12 uses one table per sampler/image, two DWORDs per buffer
        // address and a packed b15 constant range for root descriptor sizes.
        let words = slots
            .iter()
            .map(|s| match s.kind {
                Kind::Uniform | Kind::StorageRead | Kind::StorageReadWrite => 2,
                Kind::SampledImage
                | Kind::SampledDepth
                | Kind::SampledUint
                | Kind::Sampler
                | Kind::ComparisonSampler => 1,
                _ => panic!("unexpected shading resource"),
            })
            .sum::<u32>()
            + SIZE_WORDS;
        assert_eq!(words, 63);
    }
}
