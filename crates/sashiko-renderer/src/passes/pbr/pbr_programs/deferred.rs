use super::packaged_shaders;
use super::{
    BindingLayout, CAMERA, CAMERA_BYTES, ImageFormat, MATERIAL, MATERIAL_BYTES,
    ManagedRasterProgram, NO_PARAMETERS, RasterProgramDescriptor, ShaderStages, image, pair,
    sampler,
};
use sashiko_renderer_core::program::{BindingType, fullscreen_triangle_shaders};

pub const DEFERRED_RECONSTRUCTION_BYTES: usize = 64;

pub(super) static GBUFFER_LAYOUT: RasterProgramDescriptor = RasterProgramDescriptor {
    color_outputs: &[
        ImageFormat::Rgba16Float,
        ImageFormat::Rgba16Float,
        ImageFormat::Rgba16Float,
        ImageFormat::Rgba8Unorm,
    ],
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
    ],
    binding_bytes: &[
        CAMERA_BYTES as u64,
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
    ],
    sampling_pairs: &[pair(1, 0, 4), pair(1, 1, 5), pair(1, 2, 6), pair(1, 3, 7)],
    shaders: sashiko_renderer_core::program::ShaderBinaries::metadata_only(),
    ..super::OPAQUE_LAYOUT
};

pub(in crate::passes::pbr) static GBUFFER: RasterProgramDescriptor = RasterProgramDescriptor {
    shaders: packaged_shaders!(
        raster: ("gbuffer.vert", "gbuffer.frag"),
        inline_constants: None,
        nonfiltering: &[],
    ),
    ..GBUFFER_LAYOUT
};

const LIGHTING_LAYOUT: RasterProgramDescriptor = RasterProgramDescriptor {
    color_outputs: &[ImageFormat::Rgba16Float],
    bindings: &[
        BindingLayout {
            stages: ShaderStages::FRAGMENT,
            ..CAMERA
        },
        BindingLayout {
            group: 0,
            binding: 1,
            kind: BindingType::Uniform,
            min_size: DEFERRED_RECONSTRUCTION_BYTES as u64,
            stages: ShaderStages::FRAGMENT,
        },
        image(1, 0),
        image(1, 1),
        image(1, 2),
        image(1, 3),
        sampler(1, 4),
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
        super::REFLECTION_METADATA,
        image(1, 5),
    ],
    binding_bytes: &[
        CAMERA_BYTES as u64,
        DEFERRED_RECONSTRUCTION_BYTES as u64,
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
        0,
    ],
    sampling_pairs: &[
        pair(1, 0, 4),
        pair(1, 1, 4),
        pair(1, 2, 4),
        pair(1, 3, 4),
        pair(2, 0, 3),
        pair(2, 1, 3),
        pair(2, 2, 3),
        pair(2, 4, 3),
        pair(3, 0, 4),
    ],
    shaders: sashiko_renderer_core::program::ShaderBinaries::metadata_only(),
    entry: "main",
    vertex_stride: 0,
    secondary_vertex_stride: 0,
    vertex_attributes: &[],
    parameters: NO_PARAMETERS,
    blend: sashiko_renderer_core::program::BlendState::Replace,
    depth: sashiko_renderer_core::program::DepthState::Disabled,
};

static LIGHTING: RasterProgramDescriptor = RasterProgramDescriptor {
    shaders: fullscreen_triangle_shaders(
        packaged_shaders!(module: "deferred_lighting.frag", folder: "", nonfiltering: &[(1, 4)]),
        None,
    ),
    ..LIGHTING_LAYOUT
};

const LOCAL_LAYOUT: RasterProgramDescriptor = RasterProgramDescriptor {
    bindings: &{
        let mut slots = [image(0, 2); 21];
        let mut i = 0;
        while i < LIGHTING_LAYOUT.bindings.len() {
            slots[i] = LIGHTING_LAYOUT.bindings[i];
            i += 1;
        }
        slots[20] = image(3, 5);
        slots
    },
    binding_bytes: &{
        let mut bytes = [0; 21];
        bytes[17] = super::REFLECTION_METADATA.min_size;
        bytes[0] = CAMERA_BYTES as u64;
        bytes[1] = DEFERRED_RECONSTRUCTION_BYTES as u64;
        bytes
    },
    ..LIGHTING_LAYOUT
};
static LOCAL_LIGHTING: RasterProgramDescriptor = RasterProgramDescriptor {
    shaders: fullscreen_triangle_shaders(
        packaged_shaders!(module: "deferred_local_lights.frag", folder: "", nonfiltering: &[(1, 4)]),
        None,
    ),
    ..LOCAL_LAYOUT
};

/// Geometry and directional lighting programs for an application-built G-buffer pass.
#[derive(Clone, Debug)]
pub struct DeferredPrograms {
    geometry: ManagedRasterProgram,
    lighting: ManagedRasterProgram,
    local: Option<ManagedRasterProgram>,
}

impl DeferredPrograms {
    const MODULES: [&'static str; 4] = [
        "gbuffer.vert",
        "gbuffer.frag",
        "deferred_lighting.frag",
        "deferred_local_lights.frag",
    ];
    pub fn modules(point_lights: bool) -> &'static [&'static str] {
        &Self::MODULES[..3 + usize::from(point_lights)]
    }

    pub const fn metadata(point_lights: bool) -> Self {
        // SAFETY: The CPU-only descriptors contain no executable stages.
        unsafe {
            Self {
                geometry: ManagedRasterProgram::from_trusted_descriptor(&GBUFFER_LAYOUT),
                lighting: ManagedRasterProgram::from_trusted_descriptor(&LIGHTING_LAYOUT),
                local: if point_lights {
                    Some(ManagedRasterProgram::from_trusted_descriptor(&LOCAL_LAYOUT))
                } else {
                    None
                },
            }
        }
    }

    pub fn import(
        format: crate::shader_assets::ShaderFormat,
        point_lights: bool,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, Box<dyn std::error::Error>>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let [vertex_name, material_name, directional, local_lights] = Self::MODULES;
        let stages = (vertex_name, material_name);
        let vertex = read(stages.0)?;
        let material = read(stages.1)?;
        let geometry = crate::shader_assets::raster(format, stages, &vertex, &material, None, &[])?;
        let mut fullscreen =
            |name, layout: &RasterProgramDescriptor| -> Result<_, Box<dyn std::error::Error>> {
                let bytes = read(name)?;
                let fragment = crate::shader_assets::module(format, name, &bytes, &[(1, 4)])?;
                // SAFETY: Callers below pair the reviewed fragment digest with its matching layout.
                Ok(unsafe {
                    ManagedRasterProgram::from_trusted_owned_descriptor(RasterProgramDescriptor {
                        shaders: fullscreen_triangle_shaders(fragment, None),
                        ..*layout
                    })?
                })
            };
        let lighting = fullscreen(directional, &LIGHTING_LAYOUT)?;
        let local = point_lights
            .then(|| fullscreen(local_lights, &LOCAL_LAYOUT))
            .transpose()?;
        // SAFETY: Digest checks bind each stage to the reviewed vertex layout,
        // resource footprints, four G-buffer outputs and fullscreen lighting ABI.
        unsafe {
            Ok(Self {
                geometry: ManagedRasterProgram::from_trusted_template(&GBUFFER_LAYOUT, geometry)?,
                lighting,
                local,
            })
        }
    }

    pub(crate) fn embedded(point_lights: bool) -> Self {
        Self {
            geometry: gbuffer_program(),
            lighting: deferred_lighting_program(),
            local: point_lights.then(deferred_local_lighting_program),
        }
    }
    pub fn local_lighting(&self) -> Option<&ManagedRasterProgram> {
        self.local.as_ref()
    }

    pub fn geometry(&self) -> &ManagedRasterProgram {
        &self.geometry
    }
    pub fn lighting(&self) -> &ManagedRasterProgram {
        &self.lighting
    }
}
pub const fn deferred_local_lighting_program() -> ManagedRasterProgram {
    // SAFETY: Same fullscreen and G-buffer contract as LIGHTING, with the light table
    // and shadow atlas. GetDimensions bounds the indexed image reads.
    unsafe { ManagedRasterProgram::from_trusted_descriptor(&LOCAL_LIGHTING) }
}

pub const fn gbuffer_program() -> ManagedRasterProgram {
    // SAFETY: Validated VS/FS use the declared 48-byte stream and only the
    // camera and material UBOs and four selected material images. Gradients
    // precede alpha discard. Outputs are three float4s; the normal encoding
    // performs FP32 arithmetic and preserves a finite binary16 payload.
    unsafe { ManagedRasterProgram::from_trusted_descriptor(&GBUFFER) }
}

pub const fn deferred_lighting_program() -> ManagedRasterProgram {
    // SAFETY: Validated VS generates vertices for IDs 0..2 and FS matches all
    // bindings. The fragment shader uses bounded, normalized image samples,
    // explicit LOD and guards inverse projection division. Dynamic indices
    // stay under four shadow entries. It writes only one float4 output.
    unsafe { ManagedRasterProgram::from_trusted_descriptor(&LIGHTING) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::collections::{BTreeMap, BTreeSet};

    fn check_reflection(
        program: ManagedRasterProgram,
        stage: ShaderStages,
        spirv: &str,
        dxil: &str,
    ) {
        let spirv: Value = serde_json::from_str(spirv).unwrap();
        assert!(spirv.get("push_constants").is_none());
        assert!(spirv.get("ssbos").is_none());
        let mut descriptor_slots = BTreeMap::new();
        let mut register_names = BTreeSet::new();
        for layout in program
            .bindings()
            .iter()
            .filter(|layout| layout.stages.contains(stage))
        {
            let column = match layout.kind.descriptor_class() {
                BindingType::Uniform => "cb",
                BindingType::Sampler => "s",
                BindingType::SampledImage => "t",
                _ => panic!("unexpected binding type"),
            };
            let mut name = format!("{column}{}", layout.binding);
            if layout.group != 0 {
                name.push_str(&format!(",space{}", layout.group));
            }
            register_names.insert(name);
            descriptor_slots.insert(
                (layout.group, layout.binding),
                (layout.kind.descriptor_class(), layout.min_size),
            );
        }

        let mut reflected_slots = BTreeMap::new();
        for (key, kind) in [
            ("ubos", BindingType::Uniform),
            ("separate_images", BindingType::SampledImage),
            ("separate_samplers", BindingType::Sampler),
        ] {
            for entry in spirv[key].as_array().into_iter().flatten() {
                reflected_slots.insert(
                    (
                        entry["set"].as_u64().unwrap() as u32,
                        entry["binding"].as_u64().unwrap() as u32,
                    ),
                    (kind, entry["block_size"].as_u64().unwrap_or(0)),
                );
            }
        }
        assert_eq!(reflected_slots, descriptor_slots);

        let resources = dxil.split_once("; Resource Bindings:").unwrap().1;
        let reflected_registers: BTreeSet<_> = resources
            .lines()
            .skip(3)
            .take_while(|line| *line != ";")
            .filter(|line| line.trim_end().ends_with(" 1"))
            .map(|line| line.split_whitespace().rev().nth(1).unwrap().to_owned())
            .collect();
        assert_eq!(reflected_registers, register_names);

        if stage == ShaderStages::FRAGMENT {
            let reflected_outputs: BTreeSet<_> = spirv["outputs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| {
                    assert_eq!(entry["type"], "vec4");
                    entry["location"].as_u64().unwrap() as usize
                })
                .collect();
            let output_slots: BTreeSet<_> = (0..program.color_outputs().len()).collect();
            assert_eq!(reflected_outputs, output_slots);

            let reflected_targets: BTreeSet<_> = dxil
                .lines()
                .take_while(|line| !line.starts_with("; shader hash"))
                .filter_map(|line| {
                    let mut fields = line.strip_prefix("; SV_Target")?.split_whitespace();
                    let location = fields.next()?.parse::<usize>().unwrap();
                    assert_eq!(fields.next(), Some("xyzw"));
                    Some(location)
                })
                .collect();
            assert_eq!(reflected_targets, output_slots);
        }
    }

    #[test]
    fn deferred_shader_reflection_matches_both_programs() {
        check_reflection(
            gbuffer_program(),
            ShaderStages::VERTEX,
            include_str!("../../../../shaders/dxil/gbuffer.vert.spirv-reflection.json"),
            include_str!("../../../../shaders/dxil/gbuffer.vert.reflection.txt"),
        );
        check_reflection(
            gbuffer_program(),
            ShaderStages::FRAGMENT,
            include_str!("../../../../shaders/dxil/gbuffer.frag.spirv-reflection.json"),
            include_str!("../../../../shaders/dxil/gbuffer.frag.reflection.txt"),
        );
        check_reflection(
            deferred_lighting_program(),
            ShaderStages::FRAGMENT,
            include_str!("../../../../shaders/dxil/deferred_lighting.frag.spirv-reflection.json"),
            include_str!("../../../../shaders/dxil/deferred_lighting.frag.reflection.txt"),
        );
        check_reflection(
            deferred_local_lighting_program(),
            ShaderStages::FRAGMENT,
            include_str!(
                "../../../../shaders/dxil/deferred_local_lights.frag.spirv-reflection.json"
            ),
            include_str!("../../../../shaders/dxil/deferred_local_lights.frag.reflection.txt"),
        );
    }
}
