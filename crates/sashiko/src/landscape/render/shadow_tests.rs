use super::*;

#[test]
fn only_the_extra_range_depends_on_the_bright_part_of_the_view() {
    let limits = |curve, survey, sky, beam| {
        let mut settings = PostProcessSettings {
            adaptation: [-15.75, MAX_EXPOSURE_EV, 3., 1.5],
            ..Default::default()
        };
        let estimate = daylight_meter(&mut settings, curve, survey, sky, beam);
        let protected = settings.highlight_protection_ev;
        let [_, ceiling, down, up] = settings.adaptation;
        (estimate, [ceiling - protected, ceiling, down, up])
    };
    let seed = Some(-12. + 1.02);
    assert_eq!(
        limits(ToneCurve::AgX, -12., 13188., 61458.),
        (seed, [-10., -8., 5., 2.])
    );
    let (initial, [lo, hi, ..]) = limits(ToneCurve::AgX, -12., 5671., 3688.);
    assert_eq!(initial, seed);
    assert!((lo + 10.98).abs() < 0.00001 && (hi + 9.96).abs() < 0.00001);
    let (_, [lo, hi, ..]) = limits(ToneCurve::AgX, -12., 8000., 16000.);
    assert!((hi - lo - 3_f32.log2()).abs() < 1e-6);
    assert_eq!(
        limits(ToneCurve::AgX, 1., 1., 5.),
        (Some(2.02), [3., 4., 5., 2.])
    );
    assert_eq!(
        limits(ToneCurve::AgX, 4., 0., 0.),
        (Some(4.), [4., 4., 5., 2.])
    );
    assert_eq!(
        limits(ToneCurve::Neutral, -12., 13188., 61458.),
        (None, [-12. + 1.02, -12. + 1.02, 3., 1.5])
    );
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
