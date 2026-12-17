//! Audited model-transform variants for the standard PBR passes.

use sashiko_renderer_core::program::{
    BindingLayout, BindingType, ManagedRasterProgram, RasterParameterLayout,
    RasterProgramDescriptor, ShaderStages,
};

use crate::pbr::instances::{InstanceTier, TRANSFORM_BINDING};

use super::programs::{
    BLEND, OPAQUE, SHADOW,
    deferred::GBUFFER_LAYOUT,
    forward_plus::{REFERENCE_OPAQUE, TILED_OPAQUE},
};
use super::{ForwardPrograms, raster_assets};

#[derive(Clone, Copy)]
pub(crate) enum TransformTechnique {
    Forward,
    ForwardPlus,
    AllLights,
    DeferredLights,
    Deferred,
}

const fn transform_binding(tier: InstanceTier) -> BindingLayout {
    BindingLayout {
        group: 0,
        binding: TRANSFORM_BINDING,
        kind: BindingType::StorageRead,
        stages: ShaderStages::VERTEX,
        min_size: tier.bytes() as u64,
    }
}

pub(super) const fn appended<T: Copy, const N: usize>(source: &[T], last: T) -> [T; N] {
    assert!(source.len() + 1 == N);
    let mut slots = [last; N];
    let mut i = 0;
    while i < source.len() {
        slots[i] = source[i];
        i += 1;
    }
    slots
}

macro_rules! descriptor {
    ($base:ident, $bindings:literal, $tier:expr, $vertex:expr, $fragment:literal, $bytes:literal) => {
        RasterProgramDescriptor {
            parameters: RasterParameterLayout {
                size: $bytes,
                stages: ShaderStages::VERTEX,
            },
            bindings: &appended::<_, $bindings>($base.bindings, transform_binding($tier)),
            binding_bytes: &appended::<_, $bindings>($base.binding_bytes, $tier.bytes() as u64),
            shaders: raster_assets!(
                raster: (concat!($vertex, ".vert"), concat!($fragment, ".frag")),
                inline_constants: Some(sashiko_renderer_core::program::D3D12InlineConstantBinding { register: 7, space: 0 }),
                nonfiltering: $base.shaders.webgpu_nonfiltering_samplers(),
            ),
            ..$base
        }
    };
}

macro_rules! tier_programs {
    ($name:ident, $tier:expr, $vertex:literal, $gbuffer:literal, $shadow:literal, $depth:literal) => {
        pub(super) mod $name {
            use super::*;

            pub(in crate::passes::pbr) static FORWARD: RasterProgramDescriptor =
                descriptor!(OPAQUE, 22, $tier, $vertex, "pbr_transformed", 4);
            pub(in crate::passes::pbr) static FORWARD_BLEND: RasterProgramDescriptor =
                RasterProgramDescriptor {
                    blend: BLEND.blend,
                    depth: BLEND.depth,
                    ..FORWARD
                };
            pub(in crate::passes::pbr) static ALL_LIGHTS: RasterProgramDescriptor = descriptor!(
                REFERENCE_OPAQUE,
                24,
                $tier,
                $vertex,
                "pbr_all_lights_transformed",
                4
            );
            pub(in crate::passes::pbr) static ALL_LIGHTS_BLEND: RasterProgramDescriptor =
                RasterProgramDescriptor {
                    blend: BLEND.blend,
                    depth: BLEND.depth,
                    ..ALL_LIGHTS
                };
            pub(in crate::passes::pbr) static FORWARD_PLUS: RasterProgramDescriptor = descriptor!(
                TILED_OPAQUE,
                25,
                $tier,
                $vertex,
                "pbr_forward_plus_transformed",
                4
            );
            pub(in crate::passes::pbr) static FORWARD_PLUS_BLEND: RasterProgramDescriptor =
                RasterProgramDescriptor {
                    blend: BLEND.blend,
                    depth: BLEND.depth,
                    ..FORWARD_PLUS
                };
            pub(in crate::passes::pbr) static DEFERRED: RasterProgramDescriptor = descriptor!(
                GBUFFER_LAYOUT,
                12,
                $tier,
                $gbuffer,
                "gbuffer_transformed",
                4
            );
            pub(in crate::passes::pbr) static CASCADE: RasterProgramDescriptor =
                descriptor!(SHADOW, 5, $tier, $shadow, "shadow_transformed", 8);
            pub(in crate::passes::pbr) static VISIBILITY: RasterProgramDescriptor =
                RasterProgramDescriptor {
                    color_outputs: &[sashiko_renderer_core::ImageFormat::Rg32Uint],
                    ..descriptor!(
                        SHADOW,
                        5,
                        $tier,
                        concat!("visibility_", $depth),
                        "visibility_transformed",
                        8
                    )
                };
            pub(in crate::passes::pbr) static CAMERA_DEPTH: RasterProgramDescriptor =
                descriptor!(SHADOW, 5, $tier, $depth, "depth_transformed", 4);
        }
    };
}

tier_programs!(
    small,
    InstanceTier::Small,
    "pbr_transformed_small",
    "gbuffer_transformed_small",
    "shadow_transformed_small",
    "depth_transformed_small"
);
tier_programs!(
    full,
    InstanceTier::Full,
    "pbr_transformed",
    "gbuffer_transformed",
    "shadow_transformed",
    "depth_transformed"
);

macro_rules! character_programs {
    ($scope:ident, $tier:expr, $vertex:literal) => {
        pub(super) mod $scope {
            use super::*;
            pub(in crate::passes::pbr) static SUN: RasterProgramDescriptor =
                descriptor!(OPAQUE, 22, $tier, $vertex, "character", 32);
            pub(in crate::passes::pbr) static ALL: RasterProgramDescriptor = descriptor!(
                REFERENCE_OPAQUE,
                24,
                $tier,
                $vertex,
                "character_all_lights",
                32
            );
            pub(in crate::passes::pbr) static TILED: RasterProgramDescriptor = descriptor!(
                TILED_OPAQUE,
                25,
                $tier,
                $vertex,
                "character_forward_plus",
                32
            );
        }
    };
}
character_programs!(character_small, InstanceTier::Small, "character_small");
character_programs!(character_full, InstanceTier::Full, "character");

pub(crate) fn character_program(
    tier: InstanceTier,
    technique: TransformTechnique,
) -> ManagedRasterProgram {
    let [sun, all, tiled] = match tier {
        InstanceTier::Small => [
            &character_small::SUN,
            &character_small::ALL,
            &character_small::TILED,
        ],
        InstanceTier::Full => [
            &character_full::SUN,
            &character_full::ALL,
            &character_full::TILED,
        ],
    };
    import(match technique {
        TransformTechnique::Forward | TransformTechnique::Deferred => sun,
        TransformTechnique::AllLights | TransformTechnique::DeferredLights => all,
        TransformTechnique::ForwardPlus => tiled,
    })
}

pub(crate) fn transformed_programs(
    tier: InstanceTier,
    technique: TransformTechnique,
) -> ForwardPrograms {
    let (opaque, blend, shadow) = match tier {
        InstanceTier::Small => match technique {
            TransformTechnique::Forward => {
                (&small::FORWARD, &small::FORWARD_BLEND, &small::CASCADE)
            }
            TransformTechnique::AllLights => (
                &small::ALL_LIGHTS,
                &small::ALL_LIGHTS_BLEND,
                &small::CASCADE,
            ),
            TransformTechnique::DeferredLights => {
                (&small::DEFERRED, &small::ALL_LIGHTS_BLEND, &small::CASCADE)
            }
            TransformTechnique::ForwardPlus => (
                &small::FORWARD_PLUS,
                &small::FORWARD_PLUS_BLEND,
                &small::CASCADE,
            ),
            TransformTechnique::Deferred => {
                (&small::DEFERRED, &small::FORWARD_BLEND, &small::CASCADE)
            }
        },
        InstanceTier::Full => match technique {
            TransformTechnique::Forward => (&full::FORWARD, &full::FORWARD_BLEND, &full::CASCADE),
            TransformTechnique::AllLights => {
                (&full::ALL_LIGHTS, &full::ALL_LIGHTS_BLEND, &full::CASCADE)
            }
            TransformTechnique::DeferredLights => {
                (&full::DEFERRED, &full::ALL_LIGHTS_BLEND, &full::CASCADE)
            }
            TransformTechnique::ForwardPlus => (
                &full::FORWARD_PLUS,
                &full::FORWARD_PLUS_BLEND,
                &full::CASCADE,
            ),
            TransformTechnique::Deferred => (&full::DEFERRED, &full::FORWARD_BLEND, &full::CASCADE),
        },
    };
    ForwardPrograms {
        opaque: import(opaque),
        blend: import(blend),
        shadow: import(shadow),
    }
}

pub(crate) fn model_id_program(tier: InstanceTier) -> ManagedRasterProgram {
    import(match tier {
        InstanceTier::Small => &small::VISIBILITY,
        InstanceTier::Full => &full::VISIBILITY,
    })
}

pub(crate) fn model_depth_program(tier: InstanceTier) -> ManagedRasterProgram {
    import(match tier {
        InstanceTier::Small => &small::CAMERA_DEPTH,
        InstanceTier::Full => &full::CAMERA_DEPTH,
    })
}

/// Forward PBR Program with one 1,024-record transform page at the bound offset.
pub const fn transformed_opaque_program() -> ManagedRasterProgram {
    import(&full::FORWARD)
}

/// Depth-only shadow Program with one 1,024-record transform page at the bound offset.
pub const fn transformed_shadow_program() -> ManagedRasterProgram {
    import(&full::CASCADE)
}

const fn import(descriptor: &'static RasterProgramDescriptor<'static>) -> ManagedRasterProgram {
    // SAFETY: Only the fixed variants above use this helper. Each VS clamps
    // both index terms before adding, and its 96-byte record and fixed row
    // or parity/LOD loads fit the matching initialized prefix. Shadow also clamps
    // the camera cascade index. Character controls are inline vertex inputs,
    // never offsets into another resource. The character fragment uses the
    // same camera, four texture slots, and lighting bindings as opaque PBR.
    unsafe { ManagedRasterProgram::from_trusted_descriptor(descriptor) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signature_register(
        reflection: &str,
        heading: &str,
        semantic: &str,
        semantic_index: &str,
    ) -> u32 {
        reflection
            .split_once(heading)
            .unwrap()
            .1
            .lines()
            .skip_while(|line| !line.starts_with("; --------------------"))
            .skip(1)
            .take_while(|line| line.trim() != ";")
            .find_map(|line| {
                let mut columns = line.trim_start_matches(';').split_whitespace();
                let name = columns.next()?;
                let index = columns.next()?;
                (name == semantic && index == semantic_index)
                    .then(|| columns.nth(1).unwrap().parse().unwrap())
            })
            .expect("reflected shader signature contains the semantic")
    }

    #[test]
    fn transformed_forward_plus_dxil_links_position_and_mirror_at_matching_registers() {
        let fragment = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/reflection/pbr_forward_plus_transformed.frag.reflection.txt"
        ));
        for vertex in [
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/reflection/pbr_transformed_small.vert.reflection.txt"
            )),
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/reflection/pbr_transformed.vert.reflection.txt"
            )),
        ] {
            for (semantic, index) in [("TEXCOORD", "4"), ("SV_Position", "0")] {
                assert_eq!(
                    signature_register(vertex, "; Output signature:", semantic, index),
                    signature_register(fragment, "; Input signature:", semantic, index),
                    "{semantic}{index} uses a different DXIL register",
                );
            }
        }
    }

    #[test]
    fn character_stage_interfaces_match_the_opaque_layout_and_draw_controls() {
        macro_rules! reflection {
            ($name:literal) => {
                (
                    include_str!(concat!(
                        "../../../tests/fixtures/reflection/",
                        $name,
                        ".reflection.txt"
                    )),
                    serde_json::from_str::<serde_json::Value>(include_str!(concat!(
                        "../../../tests/fixtures/reflection/",
                        $name,
                        ".spirv-reflection.json"
                    )))
                    .unwrap(),
                )
            };
        }
        let (fragment, fs) = reflection!("character_forward_plus.frag");
        let uniform = fs["ubos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["set"] == 0 && u["binding"] == 1)
            .unwrap();
        assert_eq!(uniform["block_size"], crate::material::MATERIAL_BYTES);
        let fields = &fs["types"][uniform["type"].as_str().unwrap()]["members"];
        assert_eq!(fields[3]["offset"], 48);
        assert_eq!(fields[3]["type"], "uvec4");
        for (tier, (vertex, vs)) in [
            (InstanceTier::Small, reflection!("character_small.vert")),
            (InstanceTier::Full, reflection!("character.vert")),
        ] {
            let program = character_program(tier, TransformTechnique::ForwardPlus);
            assert_eq!(program.parameter_size(), 32);
            assert_eq!(program.parameter_layout().stages, ShaderStages::VERTEX);
            assert_eq!(program.bindings().last(), Some(&transform_binding(tier)));
            assert_eq!(vs["ssbos"][0]["binding"], TRANSFORM_BINDING);
            assert_eq!(vs["ssbos"][0]["readonly"], true);
            let push = &vs["push_constants"][0];
            let fields = &vs["types"][push["type"].as_str().unwrap()]["members"];
            for (index, kind) in ["uint", "uint", "float", "uint", "vec4"].iter().enumerate() {
                assert_eq!(fields[index]["type"], *kind);
                assert_eq!(fields[index]["offset"], index * 4);
            }
            for output in vs["outputs"].as_array().unwrap() {
                let input = fs["inputs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|x| x["location"] == output["location"])
                    .unwrap();
                assert_eq!(input["type"], output["type"]);
            }
            for (name, index) in (0..9).map(|i| ("TEXCOORD", i)).chain([("SV_Position", 0)]) {
                assert_eq!(
                    signature_register(vertex, "; Output signature:", name, &index.to_string()),
                    signature_register(fragment, "; Input signature:", name, &index.to_string())
                );
            }
        }
    }

    #[test]
    fn transformed_vertex_programs_match_reflection() {
        for (program, spirv, dxil, offsets, tier) in [
            (
                transformed_programs(InstanceTier::Small, TransformTechnique::ForwardPlus).opaque,
                include_str!(
                    "../../../tests/fixtures/reflection/pbr_transformed_small.vert.spirv-reflection.json"
                ),
                include_str!(
                    "../../../tests/fixtures/reflection/pbr_transformed_small.vert.reflection.txt"
                ),
                &[0][..],
                InstanceTier::Small,
            ),
            (
                transformed_programs(InstanceTier::Small, TransformTechnique::Deferred).opaque,
                include_str!(
                    "../../../tests/fixtures/reflection/gbuffer_transformed_small.vert.spirv-reflection.json"
                ),
                include_str!(
                    "../../../tests/fixtures/reflection/gbuffer_transformed_small.vert.reflection.txt"
                ),
                &[0][..],
                InstanceTier::Small,
            ),
            (
                transformed_opaque_program(),
                include_str!(
                    "../../../tests/fixtures/reflection/pbr_transformed.vert.spirv-reflection.json"
                ),
                include_str!(
                    "../../../tests/fixtures/reflection/pbr_transformed.vert.reflection.txt"
                ),
                &[0][..],
                InstanceTier::Full,
            ),
            (
                model_depth_program(InstanceTier::Full),
                include_str!(
                    "../../../tests/fixtures/reflection/depth_transformed.vert.spirv-reflection.json"
                ),
                include_str!(
                    "../../../tests/fixtures/reflection/depth_transformed.vert.reflection.txt"
                ),
                &[0][..],
                InstanceTier::Full,
            ),
            (
                transformed_shadow_program(),
                include_str!(
                    "../../../tests/fixtures/reflection/shadow_transformed.vert.spirv-reflection.json"
                ),
                include_str!(
                    "../../../tests/fixtures/reflection/shadow_transformed.vert.reflection.txt"
                ),
                &[0, 4][..],
                InstanceTier::Full,
            ),
        ] {
            assert_eq!(program.bindings().last(), Some(&transform_binding(tier)));
            assert_eq!(program.binding_bytes().last(), Some(&(tier.bytes() as u64)),);
            assert_eq!(program.parameter_size(), (offsets.len() * 4) as u32);
            assert_eq!(program.parameter_layout().stages, ShaderStages::VERTEX);

            let reflected: serde_json::Value = serde_json::from_str(spirv).unwrap();
            let storage = reflected["ssbos"].as_array().unwrap();
            assert_eq!(storage.len(), 1);
            assert_eq!(storage[0]["set"], 0);
            assert_eq!(storage[0]["binding"], TRANSFORM_BINDING);
            assert_eq!(storage[0]["readonly"], true);
            let push = &reflected["push_constants"][0];
            let members = reflected["types"][push["type"].as_str().unwrap()]["members"]
                .as_array()
                .unwrap();
            assert_eq!(members.len(), offsets.len());
            for (member, &offset) in members.iter().zip(offsets) {
                assert_eq!(member["offset"], offset);
                assert_eq!(member["type"], "uint");
            }

            let resource_bindings = dxil.split_once("; Resource Bindings:").unwrap().1;
            let registers: Vec<_> = resource_bindings
                .lines()
                .skip_while(|line| !line.contains("----"))
                .skip(1)
                .take_while(|line| line.trim() != ";")
                .filter_map(|line| line.split_whitespace().rev().nth(1))
                .collect();
            assert_eq!(registers, ["cb0", "cb7", "t4"]);
        }
    }
}
