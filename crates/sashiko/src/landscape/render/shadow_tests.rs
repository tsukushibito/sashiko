use super::*;

#[test]
fn agx_gives_the_meter_more_range_under_direct_sun_only() {
    let light = |sky, beam| shadow_headroom(ToneCurve::AgX, sky, beam);
    assert_eq!(light(13188., 61458.), 2.);
    assert_eq!(light(5671., 3688.), 1.02);
    assert_eq!(light(0., 0.), 1.02);
    assert!((light(8000., 16000.) - 3_f32.log2()).abs() < 1e-6);
    assert_eq!(shadow_headroom(ToneCurve::Neutral, 13188., 61458.), 1.02);
}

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
