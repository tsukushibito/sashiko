use crate::*;
use sashiko_renderer::{
    camera::{Camera, Projection},
    core::{capacity::Preparation, program::ShaderFormat},
    view::IDENTITY,
};

fn camera() -> WatercolorCamera {
    WatercolorCamera::new(
        Camera::new(
            IDENTITY,
            [0., 0., -1.],
            [0., 0., 1.],
            [1., 2.],
            Projection::Orthographic,
        )
        .unwrap(),
    )
}

#[test]
fn material_gains_are_bounded_and_all_effects_can_be_disabled() {
    let mut m = WatercolorMaterial::new([1., 0., 0.5]);
    m.density = 0.;
    m.dilution = 0.;
    m.cangiante = 0.;
    m.wetness = 0.;
    m.turbulence = 0.;
    m.granulation = 0.;
    m.distortion = 0.;
    m.check().unwrap();
    m.wetness = 1.001;
    assert!(m.check().is_err());
    m.wetness = 0.5;
    m.density = f32::INFINITY;
    assert!(m.check().is_err());
    m.density = 2.;
    m.pigment[2] = f32::NAN;
    assert!(m.check().is_err());
}

#[test]
fn controls_validate_before_upload_and_stages_before_import() {
    let mut p = Preparation::new(std::num::NonZeroUsize::MIN);
    for bad in [[0, 1], [1, 0], [u32::MAX; 2]] {
        assert!(ControlMap::reserve_upload(&mut p, bad).is_err());
    }
    assert_eq!(p.graph_requirements().upload_bytes, 0);
    ControlMap::reserve_upload(&mut p, [7, 3]).unwrap();
    assert_eq!(p.graph_requirements().upload_bytes, 84);
    for fmt in [
        ShaderFormat::SpirV,
        ShaderFormat::Dxil,
        #[cfg(feature = "webgpu")]
        ShaderFormat::Wgsl,
    ] {
        let err = WatercolorPrograms::import(fmt, |_| Ok(vec![0; 64]))
            .err()
            .unwrap();
        assert!(err.to_string().contains("unreviewed"));
        assert!(PlanarPrograms::import(fmt, |_| Ok(vec![0; 64])).is_err());
    }
    #[cfg(not(feature = "webgpu"))]
    assert!(WatercolorPrograms::import(ShaderFormat::Wgsl, |_| unreachable!()).is_err());
}

#[cfg(feature = "webgpu")]
#[test]
#[ignore = "cargo xtask shaders watercolor --backend webgpu"]
fn reviewed_wgsl_keeps_manual_depth_and_inline_parameters() {
    use sashiko_renderer::core::program::BindingType;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("cooked");
    let p = WatercolorPrograms::load(ShaderFormat::Wgsl, &root).unwrap();
    let plane = PlanarPrograms::load(ShaderFormat::Wgsl, &root).unwrap();
    assert!(p.shadow.wgsl().unwrap().fragment.is_none());
    assert!(p.shadow.webgpu_nonfiltering_samplers().is_empty());
    assert_eq!(p.shadow.parameter_layout().size, frame::SHADOW_BYTES);
    assert_eq!(p.wash.parameter_layout().size, frame::PAINT_BYTES);
    for (program, sampler) in [
        (p.wash, 4),
        (p.points, 4),
        (plane.mirror, 4),
        (plane.water, 4),
        (p.reduce, 4),
        (p.horizontal, 4),
        (p.vertical, 4),
        (p.paper, 7),
    ] {
        assert!(program.wgsl().unwrap().fragment.is_some());
        assert_eq!(program.bindings()[3].kind, BindingType::SampledImage);
        assert_eq!(program.webgpu_nonfiltering_samplers(), &[(0, sampler)]);
    }
}

#[cfg(feature = "webgpu")]
#[test]
#[ignore = "cargo xtask shaders watercolor --backend webgpu"]
fn dither_variants_share_the_original_graph_budget() -> sashiko_renderer::PipelineResult<()> {
    use sashiko_renderer::pipeline::ViewPipeline;
    use std::num::NonZeroUsize;
    let format = ShaderFormat::Wgsl;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("cooked/webgpu");
    let read =
        |name: &str| -> sashiko_renderer::PipelineResult<_> { Ok(std::fs::read(root.join(name))?) };
    let ordinary = |name: &str| {
        assert!(!name.starts_with("dither"));
        read(name)
    };
    let budget = |pipeline: &BatchPipeline<()>| {
        let mut prep = Preparation::new(NonZeroUsize::MIN);
        pipeline
            .reserve(&mut prep, [192, 96], NonZeroUsize::MIN)
            .unwrap();
        prep.graph_requirements()
    };
    for fragment in ["dither.frag", "ditherDetail.frag", "ditherInspect.frag"] {
        let mut pipeline = PlanarPipeline::new(
            WatercolorPipeline::new(WatercolorPrograms::import(format, ordinary)?, 66, 128)?,
            PlanarPrograms::import(format, ordinary)?,
            &[[96, 48]],
            2,
            1,
            |_| ReflectionRole::Excluded,
        )?
        .batched(BatchPrograms::import(format, ordinary)?)?;
        if fragment != "dither.frag" {
            let mut detail = DetailPrograms::import(format, ordinary)?;
            if fragment == "ditherInspect.frag" {
                detail = detail.inspection(format, ordinary)?;
            }
            pipeline = pipeline.with_detail(
                detail,
                std::rc::Rc::new(std::cell::Cell::new(NearShadow {
                    center: [0.; 3],
                    radius: 2.,
                    blur: 0.14,
                    transition: 0.5,
                })),
            )?;
        }
        let before = budget(&pipeline);
        let mut requested = Vec::new();
        let masked = pipeline.with_dither(
            format,
            |name| {
                requested.push(name.to_owned());
                read(name)
            },
            |_| 0.5,
        )?;
        assert_eq!(requested, ["dither.vert.wgsl", &format!("{fragment}.wgsl")]);
        assert_eq!(budget(&masked), before);
    }
    Ok(())
}

#[test]
fn artist_controls_reject_nonfinite_and_invalid_values() {
    let mut view = camera();
    view.check().unwrap();
    view.settings.paper_scale = 0.;
    assert!(view.check().is_err());
    view.settings.paper_scale = 1.;
    view.settings.bleeding = f32::NAN;
    assert!(view.check().is_err());
    view.settings.bleeding = 1.;
    view.light.direction = [0.; 3];
    assert!(view.check().is_err());
    view.light.direction = [0., 1., 0.];
    view.light.radius = -1.;
    assert!(view.check().is_err());
}

#[test]
fn packed_view_uses_parallel_rays_only_for_orthographic_cameras() {
    let eye = [2., 0., -1.];
    for (projection, depth, expected) in [
        (Projection::Orthographic, IDENTITY[2], [0., 0., -1.]),
        (Projection::Perspective, [0., 0., 2., 1.], eye),
    ] {
        let mut clip = IDENTITY;
        clip[2] = depth;
        clip[3][0] = -eye[0];
        let camera = Camera::new(clip, eye, [0., 0., 1.], [1., 2.], projection).unwrap();
        let data = frame::ViewData::pack(&WatercolorCamera::new(camera), [64; 2], 512).unwrap();
        let f = |i: usize| f32::from_le_bytes(data.bytes.as_chunks::<4>().0[i]);
        assert_eq!([f(44), f(45), f(46)], expected);
        assert_eq!(f(50) == 1., projection == Projection::Orthographic);
    }
}

#[test]
fn vertical_light_and_odd_extent_keep_the_packed_view_finite() {
    let mut view = camera();
    view.light.direction = [0., 1., 0.];
    view.light.center = [0., 3., 1.];
    view.light.radius = 2.;
    let data = frame::ViewData::pack(&view, [301, 199], 512).unwrap();
    let f = |i: usize| f32::from_le_bytes(data.bytes.as_chunks::<4>().0[i]);
    assert!((0..64).all(|i| f(i).is_finite()));
    // A point toward the light has less depth. Corners stay in the shadow volume.
    let depth = |y: f32| f(25) * y + f(27);
    assert_eq!([depth(5.), depth(3.), depth(1.)], [0., 0.5, 1.]);
    assert_eq!([f(61), f(62)], [1. / 151., 1. / 100.]);
    assert_eq!([f(48), f(49), f(50)], [1., 2., 1.]);
}

#[test]
fn point_sets_validate_at_creation_and_pack_the_first_and_last_pair() {
    use WatercolorPointLight as Light;
    let lamp = Light {
        position: [-1.25, 2., 3.],
        radius: 2.,
        color: [0.5, 0.25, 1.],
        intensity: 1.5,
    };
    let mut view = camera();
    assert!(view.points.is_empty());
    let base = frame::ViewData::pack(&view, [79, 23], 256).unwrap();
    let mut all = [lamp; WatercolorPointLights::CAPACITY];
    all.last_mut().unwrap().position[2] = -7.;
    view.points = WatercolorPointLights::new(&all).unwrap();
    let bytes = base.with_points(&view.points);
    assert_eq!(bytes.len(), 1024);
    assert_eq!(base.bytes, bytes[..256]);
    let word = |offset: usize| f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
    assert_eq!(
        [word(256), word(260), word(264), word(268)],
        [-1.25, 2., 3., 0.25]
    );
    assert_eq!(
        [word(272), word(276), word(280), word(284)],
        [0.75, 0.375, 1.5, 24.]
    );
    assert_eq!([word(1000), word(1016), word(1020)], [-7., 1.5, 0.]);
    assert!(WatercolorPointLights::new(&[lamp; WatercolorPointLights::CAPACITY + 1]).is_err());
    for bad in [
        Light {
            position: [f32::NAN; 3],
            ..lamp
        },
        Light {
            color: [f32::INFINITY; 3],
            ..lamp
        },
        Light {
            color: [-0.1; 3],
            ..lamp
        },
        Light { radius: 0., ..lamp },
        Light {
            radius: -1.,
            ..lamp
        },
        Light {
            radius: f32::MAX,
            ..lamp
        },
        Light {
            radius: f32::MIN_POSITIVE,
            ..lamp
        },
        Light {
            intensity: -1.,
            ..lamp
        },
        Light {
            intensity: f32::NAN,
            ..lamp
        },
        Light {
            intensity: 16.1,
            ..lamp
        },
    ] {
        assert!(WatercolorPointLights::new(&[lamp, bad]).is_err());
    }
}
#[test]
fn invalid_plane_settings_and_overflowing_wave_counts_are_rejected() {
    let plane = ReflectionSettings::default();
    let extent = [253, 125];
    let wave = SurfaceWave {
        k: [1., 2.],
        phase: 0.,
        amplitude: 0.2,
    };
    let ring = SurfaceRipple {
        center: [1., 2.],
        radius: 1.,
        width: 0.11,
        slope: 0.33,
    };
    let valid = |extent, settings, waves: &[SurfaceWave], rings: &[SurfaceRipple]| {
        PlanarReflection::new(extent, settings, waves, rings).is_ok()
    };
    assert!(valid(extent, plane, &[], &[]));
    assert!(!valid([0, 48], plane, &[], &[]));
    assert!(!valid(
        extent,
        plane,
        &[wave; PlanarReflection::MAX_WAVES + 1],
        &[]
    ));
    assert!(!valid(
        extent,
        plane,
        &[],
        &[ring; PlanarReflection::MAX_RIPPLES + 1]
    ));
    assert!(!valid(
        extent,
        plane,
        &[SurfaceWave {
            phase: f32::NAN,
            ..wave
        }],
        &[]
    ));
    assert!(!valid(
        extent,
        plane,
        &[],
        &[SurfaceRipple { width: 0., ..ring }]
    ));
    for bad in [
        ReflectionSettings {
            point_response: -0.1,
            ..plane
        },
        ReflectionSettings {
            half_size: [-1., 1.],
            ..plane
        },
        ReflectionSettings {
            blur: f32::INFINITY,
            ..plane
        },
        ReflectionSettings {
            center: [0., f32::MAX, 0.],
            ..plane
        },
        ReflectionSettings {
            strength: [0.1, 1.2],
            ..plane
        },
    ] {
        assert!(!valid(extent, bad, &[], &[]))
    }
    let p = PlanarReflection::new(
        extent,
        plane,
        &[wave; PlanarReflection::MAX_WAVES],
        &[ring; PlanarReflection::MAX_RIPPLES],
    )
    .unwrap();
    let bytes = p.pack();
    let f = |i| f32::from_le_bytes(bytes.as_chunks::<4>().0[i]);
    assert_eq!(f(14), 8.);
    assert_eq!(f(15), 48.);
    assert_eq!(f(19), 1.);
    assert_eq!(f(51), wave.amplitude);
    assert_eq!(f(432), ring.slope);
}

#[test]
fn reflecting_keeps_points_and_shadows_in_world_space() {
    let mut view = camera();
    view.points = WatercolorPointLights::new(&[WatercolorPointLight {
        position: [4., 3., 2.],
        radius: 2.,
        color: [0.5, 0.25, 0.12],
        intensity: 2.,
    }])
    .unwrap();
    let plane = PlanarReflection::new(
        [211, 119],
        ReflectionSettings {
            center: [0., 3., 0.],
            ..Default::default()
        },
        &[],
        &[],
    )
    .unwrap();
    for (projection, dy, origin) in [
        (
            Projection::Orthographic,
            [0., 0., -1., 0.],
            [0., 0., 6., 1.],
        ),
        (
            Projection::Perspective,
            [0., 0., -2., -1.],
            [0., 0., 12., 7.],
        ),
    ] {
        let mat = [[1., 0., 0., 0.], dy, [0., 1., 0., 0.], origin];
        view.camera = Camera::new(mat, [0., 7., 0.], [0., -1., 0.], [1., 2.], projection).unwrap();
        let data = frame::ViewData::pack(&view, [420, 236], 128).unwrap();
        let reflected = data.reflected(&view, &plane).unwrap();
        let original = data.with_points(&view.points);
        assert_eq!(&original[64..180], &reflected[64..180]);
        assert_eq!(&original[184..], &reflected[184..]);
        let f = |i| f32::from_le_bytes(reflected.as_chunks::<4>().0[i]);
        assert_eq!(f(0), reflection::CLIP_SCALE);
        assert_eq!(f(6), -dy[2]);
        assert_eq!(f(7), -dy[3]);
        assert_eq!(f(14), 0.);
        assert_eq!(f(15), 1.);
        assert_eq!(f(45), -1.);
    }
}

#[test]
fn point_occlusion_leaves_the_radiance_and_count_unchanged() {
    use sashiko_renderer::geometry::ShadowCapsule;
    let light = WatercolorPointLight {
        position: [0., 2., 0.],
        color: [1., 0.5, 0.],
        radius: 4.,
        intensity: 2.,
    };
    let pair = WatercolorPointLights::new(&[light; 2]).unwrap();
    let c = ShadowCapsule::new([0., 1., 0.], [0., 1., 1.], 0.2).unwrap();
    let src = (0, 0.12, 0.75);
    let one = pair.with_shadows(&[src], &[c]).unwrap();
    assert_eq!(one.len(), 2);
    assert_eq!(&one.rows[..4], &pair.rows[..4]);
    assert_eq!(one.with_shadows(&[], &[]).unwrap().rows, pair.rows);
    assert!(pair.with_shadows(&[src, src], &[c]).is_err());
    assert!(pair.with_shadows(&[(2, 1., 1.)], &[c]).is_err());
    assert!(pair.with_shadows(&[(0, 0., 1.)], &[c]).is_err());
    assert!(pair.with_shadows(&[src], &[c; 22]).is_err());
}

#[test]
fn curves_share_the_extended_view_without_changing_any_source() {
    let light = WatercolorPointLight {
        position: [0., 2., 0.],
        color: [1., 0.5, 0.],
        radius: 4.,
        intensity: 2.,
    };
    let sources = WatercolorPointLights::new(&[light; 24]).unwrap();
    for curve in [
        LightCurve::Highlight { knee: 0.75 },
        LightCurve::Highlight { knee: 0.6 },
    ] {
        let a = sources.with_curve(Some(curve), 0.5).unwrap();
        assert_eq!(a.len(), 24);
        assert_eq!(a.with_curve(None, 1.).unwrap().rows, sources.rows);
    }
    assert!(
        sources
            .with_curve(Some(LightCurve::Highlight { knee: 1. }), 1.)
            .is_err()
    );
    assert!(
        sources
            .with_curve(Some(LightCurve::Highlight { knee: f32::NAN }), 1.)
            .is_err()
    );
}

#[test]
fn local_response_does_not_replace_light_data_or_shadows() {
    let a = WatercolorPointLight {
        position: [0., 1., 0.],
        radius: 2.,
        color: [1., 0.5, 0.25],
        intensity: 2.,
    };
    let lights = WatercolorPointLights::new(&[a]).unwrap();
    let c = sashiko_renderer::geometry::ShadowCapsule::new([0.; 3], [1.; 3], 0.1).unwrap();
    let trial = lights
        .with_pigment_response(1., 0.5, 0.25, 0.8)
        .unwrap()
        .with_emission(0.5, 0.2)
        .unwrap()
        .with_local_response(true, 0.5)
        .unwrap()
        .with_shadows(&[(0, 0.1, 0.5)], &[c; 22])
        .unwrap();
    assert_eq!(trial.rows[7][3], 2.5);
    for (i, v) in [1., 0.5, 0.25, 0.8].into_iter().enumerate() {
        assert_eq!(trial.rows[13 + 2 * i][3], v);
    }
    assert!(lights.with_pigment_response(0., f32::NAN, 0., 0.).is_err());
    assert!(lights.with_pigment_response(0., 0., 1.1, 0.).is_err());
    assert_eq!(trial.rows[9][3], 0.25);
    assert_eq!(trial.rows[11][3], 0.2);
    assert!(lights.with_emission(0., 0.5).is_err());
    assert!(lights.with_emission(1., f32::NAN).is_err());
    assert_eq!(&trial.rows[..2], &lights.rows[..2]);
    assert!(lights.with_local_response(true, 1.1).is_err());
}

#[test]
fn reflectance_validates_ambient_and_keeps_shadow_payload() {
    let empty = WatercolorPointLights::default();
    assert!(empty.with_reflectance([1.; 3], 1., false).is_err());
    let points = empty
        .with_curve(Some(LightCurve::Highlight { knee: 0.7 }), 1.)
        .unwrap();
    assert!(
        points
            .with_reflectance([1., 0., f32::NAN], 0., false)
            .is_err()
    );
    assert!(points.with_reflectance([0.; 3], -1., false).is_err());
    let sky = points
        .with_reflectance([0.1, 0.2, 0.4], 2., true)
        .unwrap()
        .with_shadows(&[], &[])
        .unwrap();
    assert_eq!(sky.len(), 0);
    for (index, expected) in [0.1, 0.2, 0.4, 2., 2.].into_iter().enumerate() {
        assert_eq!(sky.rows[21 + 2 * index][3], expected);
    }
    assert_eq!(points.rows[29][3], 0.);
    assert!(points.with_color_response(1.1, 0.4, [1.; 3]).is_err());
    assert!(points.with_color_response(0., 0., [0.; 3]).is_err());
    let adapted = sky.with_color_response(0.5, 0.25, [0.5, 0.6, 1.]).unwrap();
    assert_eq!(adapted.rows[39][3], 1.0);
    assert_eq!(adapted.rows[29][3], 2.0);
    assert!(adapted.with_wash_response(true, f32::NAN).is_err());
    assert_eq!(
        adapted.with_wash_response(true, 0.).unwrap().rows[41][3],
        -1.
    );
    assert_eq!(
        adapted.with_wash_response(false, 0.5).unwrap().rows[41][3],
        0.5
    );
}

#[test]
fn wet_edges_share_existing_view() {
    let points = WatercolorPointLights::default();
    assert_eq!(points.with_wet_edges(0.).unwrap().rows, points.rows);
    for bad in [f32::NAN, -0.1, 1.01] {
        assert!(points.with_wet_edges(bad).is_err());
    }
    let wet = points
        .with_wet_edges(0.75)
        .unwrap()
        .with_shadows(&[], &[])
        .unwrap();
    assert_eq!(wet.rows[43][3], 0.75);
    assert!(wet.is_empty());
}

#[test]
fn margin_encoding_keeps_the_last_light_and_shadows() {
    let v = WatercolorPointLights::default();
    assert!(v.with_paper_margin(0.2, [-0.1; 3]).is_err());
    assert!(v.with_paper_margin(f32::NAN, [0.; 3]).is_err());
    assert_eq!(v.with_paper_margin(0., [1.; 3]).unwrap().rows, v.rows);
    let full = v
        .with_paper_margin(1., [1.; 3])
        .unwrap()
        .with_shadows(&[], &[])
        .unwrap();
    assert_eq!(full.rows[45][3], 16777215.);
    assert_eq!(
        v.with_broken_margin(1., [1.; 3]).unwrap().rows[45][3],
        -16777215.
    );
    assert!(v.with_broken_margin(-1., [0.; 3]).is_err());
    assert_eq!(full.rows[47][3], 0.);
    let blue = v.with_paper_margin(0.5, [0., 0., 1.]).unwrap();
    assert_eq!(blue.rows[45][3] as u32, (32 << 18) | 63);
}

#[test]
fn wicking_replaces_small_spread_without_extra_bindings() {
    let p = WatercolorPointLights::default();
    assert!(p.with_wicking(25., true).is_err());
    assert!(p.with_wicking(f32::NAN, false).is_err());
    assert_eq!(p.with_wicking(0., true).unwrap().rows, p.rows);
    let wide = p.with_wicking(12., false).unwrap();
    assert_eq!(wide.rows[43][3], 13.);
    let pooled = wide
        .with_wicking(24., true)
        .unwrap()
        .with_shadows(&[], &[])
        .unwrap();
    assert_eq!(pooled.rows[43][3], 57.);
    assert_eq!(pooled.with_wet_edges(0.).unwrap().rows, p.rows);
}

#[test]
fn optical_density_keeps_the_light_slots_and_restores_the_wash() {
    let v = WatercolorPointLights::default();
    for bad in [f32::NAN, -0.1, 1.01] {
        assert!(v.with_translucency(bad, 1., [1.; 3]).is_err());
        assert!(v.with_translucency(0.5, 1., [bad; 3]).is_err());
    }
    let packed = v
        .with_translucency(1., 1., [1.; 3])
        .unwrap()
        .with_shadows(&[], &[])
        .unwrap();
    assert_eq!(packed.rows[41][3], 16777215.);
    assert!(packed.is_empty());
    assert_eq!(
        packed.with_translucency(0., 0., [0.; 3]).unwrap().rows,
        v.rows
    );
}

#[test]
fn reserves_are_independent_of_lights_and_edge_width() {
    let initial = WatercolorPointLights::default()
        .with_wicking(9., false)
        .unwrap();
    assert!(initial.with_reserves(f32::NAN, [0.; 3]).is_err());
    assert!(initial.with_reserves(0.8, [1.1; 3]).is_err());
    assert!(initial.with_reserves(1.51, [0.; 3]).is_err());
    let v = initial
        .with_reserves(1.5, [1.; 3])
        .unwrap()
        .with_shadows(&[], &[])
        .unwrap();
    assert_eq!(v.rows[41][3], -16777215.);
    assert_eq!(v.with_reserves(0., [0.; 3]).unwrap().rows, initial.rows);
}

#[test]
fn backdrop_has_disjoint_codes_and_rejects_out_of_range_inputs() {
    let light = WatercolorPointLights::default()
        .with_wicking(3., false)
        .unwrap();
    for bad in [f32::NAN, f32::INFINITY, -0.01, 1.01] {
        assert!(light.with_backdrop(bad, 0., [0.; 3]).is_err());
        assert!(light.with_backdrop(0., bad, [0.; 3]).is_err());
        assert!(light.with_backdrop(0., 1., [bad; 3]).is_err());
    }
    let min = light.with_backdrop(0., 0., [0.; 3]).unwrap();
    assert_eq!(min.rows[41][3], -2.);
    let max = light
        .with_backdrop(1., 1., [1.; 3])
        .unwrap()
        .with_shadows(&[], &[])
        .unwrap();
    assert_eq!(max.rows[41][3].to_bits(), 0xc07f_ffff);
    assert_eq!(max.with_reserves(0., [0.; 3]).unwrap().rows, light.rows);
    let mixed = light.with_backdrop(1., 0., [1., 0., 1.]).unwrap();
    assert_eq!(mixed.rows[41][3].to_bits(), 0xc07e_0f0f);
}

#[test]
fn open_wash_never_aliases_a_backdrop() {
    let p = WatercolorPointLights::default();
    for level in [f32::NAN, -0.1, 1.01] {
        assert!(p.with_open_wash(level).is_err());
    }
    for level in [0., 0.5, 1.] {
        let profile = p.with_open_wash(level).unwrap();
        assert_eq!(profile.rows[41][3], -4. - level);
        assert_eq!(profile.with_reserves(0., [0.; 3]).unwrap().rows, p.rows);
    }
}
