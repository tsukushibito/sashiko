use super::*;
use crate::{
    pipeline::{StandardConfig, StandardPipeline},
    techniques::GeometryPrograms,
};
use sashiko_renderer_core::graph::SampleCount;
use std::num::NonZeroUsize;

const EXTENT: [u32; 2] = [129, 93];

fn limits(count: usize) -> SceneLimits {
    SceneLimits {
        frames_in_flight: NonZeroUsize::MIN,
        max_draws: count,
        max_visibility_groups: None,
        max_materials: 2,
        max_indirect_shadow_capsules: 0,
        max_lightmapped_draws: 0,
        max_character_draws: 0,
        max_local_lights: 0,
        max_shadowed_rect_lights: 0,
        max_shadow_casters: 0,
        max_transforms: count,
    }
}

#[test]
fn requires_single_sample_forward_plus_prepass() {
    let config = StandardConfig {
        two_pass_occlusion: true,
        ..StandardConfig::new(EXTENT)
    };
    for (programs, prepass, samples) in [
        (
            GeometryPrograms::VisibilityBuffer(None),
            true,
            SampleCount::X1,
        ),
        (GeometryPrograms::ForwardPlus(None), false, SampleCount::X1),
        (GeometryPrograms::ForwardPlus(None), true, SampleCount::X4),
    ] {
        let result = StandardPipeline::new(
            programs,
            StandardConfig {
                samples,
                depth_prepass: prepass,
                ..config.clone()
            },
            limits(2),
            &[],
        );
        assert!(matches!(result, Err(e) if e.to_string().contains("two-pass occlusion")));
    }
}

#[test]
fn room_for_each_survivor_even_if_models_share_a_small_transform_table() {
    let mut limits = limits(135);
    limits.max_transforms = 1;
    let w = Workspace::new(&PbrShaderAssets::default(), limits, EXTENT).unwrap();
    assert_eq!(
        [w.transform(63), w.transform(64), w.transform(134)],
        [63, PAGE_RECORDS, 2 * PAGE_RECORDS + 6]
    );
    // Without bounds a lane has no test bit, even in a full 64-instance run.
    let b = candidate(None, 128, 64, 123);
    assert_eq!(u32::from_le_bytes(b[12..16].try_into().unwrap()), 63 << 6);
    assert_eq!(u32::from_le_bytes(b[28..].try_into().unwrap()), 123);
}

#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
mod gpu;
