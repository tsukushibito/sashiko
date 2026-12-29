use super::*;

#[test]
fn shadow_quality_depends_only_on_the_requested_budget_and_extent() {
    assert_eq!(
        TerrainSettings::default().shadow_quality,
        Some(ShadowQuality::Standard)
    );
    for (height, level) in [(1080, 2), (1200, 2), (1201, 1), (2400, 1), (2401, 0)] {
        let standard = ShadowQuality::Standard.settings(height, None);
        let light = ShadowQuality::Lightweight.settings(height, None);
        assert_eq!(
            (standard.virtual_lod_bias, standard.virtual_fallback),
            (0, VirtualFallback::Full)
        );
        assert_eq!(
            (light.virtual_lod_bias, light.virtual_fallback),
            (level, VirtualFallback::Compact)
        );
        assert_eq!(
            ShadowQuality::Lightweight.settings(height, Some(-2)),
            ShadowSettings {
                virtual_lod_bias: -2,
                ..light
            }
        );
        assert_eq!(
            ShadowQuality::Standard.settings(height, Some(3)),
            ShadowSettings {
                virtual_lod_bias: 3,
                ..standard
            }
        );
    }
}
