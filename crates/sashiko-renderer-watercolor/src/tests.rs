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
    assert!(p.shadow.wgsl().unwrap().fragment.is_none());
    assert!(p.shadow.webgpu_nonfiltering_samplers().is_empty());
    assert_eq!(p.shadow.parameter_layout().size, frame::SHADOW_BYTES);
    assert_eq!(p.wash.parameter_layout().size, frame::PAINT_BYTES);
    for (program, sampler) in [
        (p.wash, 4),
        (p.points, 4),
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
