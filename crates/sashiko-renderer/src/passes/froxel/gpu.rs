//! Controlled radiometric fixtures for the same kernels the frame API uses.
use super::*;
use crate::{
    passes::{pbr::forward_plus::LocalLightLayout, temporal},
    pbr::{LocalLight, PointLight, Projection, SpotLight, Sun, ViewInput},
};
use sashiko_renderer_core::{
    graph::{Attachment, GraphPool, LoadOp, RasterAttachments, StoreOp},
    runtime::{Runtime, RuntimeConfig},
};
use std::{error::Error, f32::consts::PI, num::NonZeroUsize, path::Path, time::Duration};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const SIZE: [u32; 2] = [9, 9];

fn reader(config: &RuntimeConfig) -> impl Fn(&str) -> Result<Vec<u8>> + use<> {
    let format = config.shader_format();
    move |name: &str| {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("standard-shaders")
            .join(format.asset_directory())
            .join(format!("{name}.{}", format.extension()));
        Ok(std::fs::read(path)?)
    }
}

fn modules(
    config: &RuntimeConfig,
    settings: FroxelSettings,
) -> Result<(FroxelPrograms, temporal::TemporalPrograms)> {
    let format = config.shader_format();
    let read = reader(config);
    Ok((
        FroxelPrograms::import(settings, format, &read)?,
        temporal::TemporalPrograms::atmosphere_only(
            format,
            &read(temporal::MOTION_MODULE)?,
            &read(temporal::CLOUD_MODULE)?,
        )?,
    ))
}

fn perspective() -> Result<ViewInput> {
    let a = 100. / 99.;
    Ok(ViewInput::new(
        [
            [1., 0., 0., 0.],
            [0., -1., 0., 0.],
            [0., 0., a, 1.],
            [0., 0., -a, 0.],
        ],
        [0.; 3],
        [0., 0., 1.],
        [1., 100.],
        Projection::Perspective,
    )?)
}

fn clear(g: &mut Graph, color: ImageHandle, depth: ImageHandle, rgb: f32, z: f32) -> Result<()> {
    g.attachment_pass(
        "fog fixture",
        RasterAttachments {
            colors: &[Attachment {
                view: g.image_view(color, 0, 0)?,
                load: LoadOp::Clear([rgb; 4]),
                store: StoreOp::Store,
            }],
            depth: Some(Attachment {
                view: g.image_view(depth, 0, 0)?,
                load: LoadOp::Clear(z),
                store: StoreOp::Store,
            }),
            color_resolves: &[],
        },
    )?;
    Ok(())
}

#[derive(Default)]
struct Sample<'a> {
    media: &'a [FogVolume],
    lights: &'a [LocalLight],
    background: f32,
    surface_z: Option<f32>,
    atmosphere: Option<temporal::Atmosphere>,
    sun: bool,
    blocked: bool,
    probe: bool,
    ddgi: Option<&'a [u8]>,
    environment: bool,
    exposure: Option<f32>,
    snapshot: bool,
    discard_temporal: bool,
    cut: bool,
}

// A 4³ publication with an upper sky. Negative X is red, positive X
// green. Only the +Z lobe is blue. Set the red distance moments to zero
// to put a wall between those probes and the camera.
fn fog_probes(origin_y: f32, wall: bool, green: f32) -> Vec<u8> {
    let mut image = vec![[0f32; 4]; 2048 * 25];
    image[0] = [4., 4., 4., 9.];
    image[9] = [2., 1., 0., 0.];
    for (i, value) in [-48f32, origin_y, -48., 32., 32., 32., 0.1, 128.]
        .into_iter()
        .enumerate()
    {
        image[1 + i] = value.to_le_bytes().map(f32::from);
    }
    for id in 0..64 {
        let left = id % 4 < 2;
        image[16 + id][3] = 1.;
        for y in 0..8 {
            for x in 0..8 {
                let blue = (3..=4).contains(&x) && (3..=4).contains(&y);
                image[(1 + y) * 2048 + 8 * id + x] = [
                    f32::from(left),
                    if left { 0. } else { green },
                    f32::from(blue),
                    0.,
                ];
            }
        }
        if !left || !wall {
            for y in 9..25 {
                let start = y * 2048 + 16 * id;
                image[start..start + 16].fill([0.5, 0.5, 0., 0.]);
            }
        }
    }
    image
        .into_iter()
        .flatten()
        .flat_map(|v| half::f16::from_f32(v).to_le_bytes())
        .collect()
}

fn scene(config: RuntimeConfig, history: bool) -> Result<()> {
    let settings = FroxelSettings::new(FroxelQuality::Performance)
        .with_capacity(2, 0)?
        .with_scattering(10., 0.)?
        .with_history(history);
    let (programs, motion) = modules(&config, settings)?;
    let mut prep = Preparation::new(NonZeroUsize::MIN);
    programs.reserve(&mut prep, SIZE, SIZE, false)?;
    motion.reserve(&mut prep, SIZE, SIZE)?;
    let color = ImageDesc::rgba16_float(9, 9);
    let depth = ImageDesc::depth32(9, 9);
    let light_table = LocalLightLayout::new(2)?;
    let probes = ImageDesc::rgba32_float(16, 1);
    let ddgi = ImageDesc::rgba16_float(2048, 25);
    for desc in [
        color,
        depth,
        ImageDesc::depth32(1, 1),
        ImageDesc::rgba16_float(1, 1),
        light_table.image_desc(),
        probes,
        ddgi,
    ] {
        prep.reserve_image(desc, 1)?;
    }
    prep.reserve_buffer(
        BufferDesc {
            size: crate::pbr::VIEW_BYTES as u64,
        },
        1,
    )?;
    let mut rt = Runtime::new(config, Default::default(), prep.working_set())?;
    let mut pool = GraphPool::new(Default::default(), 1)?;
    let mut h = crate::frame::ViewHistory::prepared(Some(&motion), Some(&programs), SIZE)?;
    let view = perspective()?;
    let mut render = |s: Sample<'_>| -> Result<[f32; 4]> {
        if s.discard_temporal {
            h.discard_temporal(&mut rt)?;
        }
        let mut view = view;
        view.pre_exposure = s.exposure.unwrap_or(1.);
        let mut g = pool.begin()?;
        let hdr = g.image("fixture", color)?;
        let z = g.image("surface", depth)?;
        // Project after multiplying so the far plane is exactly a depth clear.
        let distance = s.surface_z.unwrap_or(10.);
        let depth = 100. * (distance - 1.) / (99. * distance);
        clear(&mut g, hdr, z, s.background, depth)?;
        let shadow = g.image("sun map", ImageDesc::depth32(1, 1))?;
        let black = g.image("black", ImageDesc::rgba16_float(1, 1))?;
        clear(
            &mut g,
            black,
            shadow,
            if s.environment { 0.5 } else { 0. },
            if s.blocked { 0. } else { 1. },
        )?;
        let mut camera = [[0f32; 4]; crate::pbr::VIEW_BYTES / 16];
        camera[7][3] = 1.;
        if s.environment {
            camera[7][0] = 2. * PI;
        }
        camera[11] = [0., 0., 0.5, 1.]; // CSM maps every sample to the centre
        camera[24] = [20., 30., 40., 50.];
        let irradiance = if let Some(data) = s.ddgi {
            camera[28][3] = 16.;
            let image = g.image("DDGI", ddgi)?;
            g.upload_image("DDGI", image, data)?;
            image
        } else if s.probe {
            camera[28][3] = 1.;
            let mut table = [[0f32; 4]; 16];
            table[0] = [-50., -50., -50., 100.];
            table[1] = [1., 0., 0., 1.]; // one leaf, one key, all corners reuse probe 0
            table[7] = [200., 200., 200., 1.];
            table[8] = table[7];
            table[9] = [PI, 0., 0., 0.];
            let probe = g.image("probe", probes)?;
            let bytes = table.map(|v| v.map(f32::to_le_bytes));
            g.upload_image("probe", probe, bytes.as_flattened().as_flattened())?;
            probe
        } else {
            black
        };
        let bytes = camera.map(|v| v.map(f32::to_le_bytes));
        let camera = record::upload(&mut g, "camera", bytes.as_flattened().as_flattened())?;
        let lights = if s.lights.is_empty() {
            None
        } else {
            let mut bytes = vec![0; light_table.byte_len()];
            light_table.encode(SIZE, s.lights, &mut bytes)?;
            Some(light_table.upload(&mut g, &bytes)?)
        };
        h.begin();
        if s.cut {
            h.cut();
        }
        h.atmosphere = s.atmosphere;
        h.fog.as_mut().unwrap().set_volumes(s.media)?;
        let sun = if s.sun {
            Sun::from_rgb_lux([0., 1., 0.], [4. * PI; 3])?
        } else {
            Sun::OFF
        };
        let frame = h.start_fog(&programs, &mut g, s.snapshot, view, sun, lights.is_some())?;
        if s.cut || !history || s.snapshot {
            assert!(frame.previous.is_none());
        }
        let lit = Lighting {
            frame,
            camera,
            shadows: [g.image_view(shadow, 0, 0)?; 4],
            irradiance: g.image_view(irradiance, 0, 0)?,
            lights,
            mask: None,
        };
        let result = lit.apply(&mut g, hdr, z)?;
        let output = if s.snapshot {
            result
        } else {
            h.record(&motion, &mut g, view, sun, z, (result, None))?.0
        };
        let read = g.readback_image("fog result", output)?;
        let submit = rt.submit(&g.compile()?)?;
        h.accept(&submit)?;
        let mut result = rt
            .wait_for_frame(submit.id(), Duration::from_secs(20))?
            .ok_or("fog fixture timed out")?;
        let mut bytes = [0; 9 * 9 * 8];
        result.readback_into(read, &mut bytes)?;
        Ok(std::array::from_fn(|i| {
            let offset = 8 * 40 + 2 * i;
            half::f16::from_le_bytes([bytes[offset], bytes[offset + 1]]).to_f32()
        }))
    };
    let sphere = VolumeShape::Sphere { radius: 100. };
    let medium = FogVolume::new([0.; 3], sphere, 0., 0.1, [1.; 3])?;
    let absorb = FogVolume::new(
        [0.; 3],
        VolumeShape::Box {
            half_extent: [50.; 3],
        },
        0.,
        0.1,
        [0.; 3],
    )?;
    let glow = FogVolume::new([0.; 3], sphere, 0., 0., [0.; 3])?.with_emission([0., 0.2, 0.])?;
    let check =
        |actual: f32, want: f32| assert!((actual - want).abs() < 0.005, "{actual} != {want}");
    check(
        render(Sample {
            background: 1.,
            ..Default::default()
        })?[0],
        1.,
    );
    check(
        render(Sample {
            background: 1.,
            media: &[medium],
            ..Default::default()
        })?[0],
        (-1f32).exp(),
    );
    check(
        render(Sample {
            background: 1.,
            media: &[absorb, medium],
            ..Default::default()
        })?[0],
        (-2f32).exp(),
    );
    check(
        render(Sample {
            media: &[glow],
            ..Default::default()
        })?[1],
        2.,
    );
    // Film adds the environment through the uncovered fraction. Local
    // absorption must reduce that fraction even when no surface was hit.
    let sky = render(Sample {
        media: &[absorb],
        surface_z: Some(100.),
        snapshot: true,
        ..Default::default()
    })?;
    check(sky[0], 0.);
    check(1. - sky[3], (-1f32).exp());

    // A horizontal ray through a near-constant exponential layer must
    // attenuate exactly once, including beyond the 10 m grid boundary.
    let air = temporal::Atmosphere::new(0.1, 10_000., [0.; 3])?;
    for distance in [5., 10., 20.] {
        let through = render(Sample {
            background: 1.,
            surface_z: Some(distance),
            atmosphere: Some(air),
            cut: true,
            ..Default::default()
        })?;
        check(through[0], (-0.1 * distance).exp());
    }
    let lit = render(Sample {
        media: &[medium],
        sun: true,
        cut: true,
        ..Default::default()
    })?;
    // An occluder arriving between two samples of the same view should
    // average visibility even when changing the scene's resolve extent
    // discards the motion history. A camera cut must drop the lit sample.
    let transition = render(Sample {
        discard_temporal: true,
        media: &[medium],
        sun: true,
        blocked: true,
        ..Default::default()
    })?;
    let shaded = render(Sample {
        media: &[medium],
        sun: true,
        blocked: true,
        cut: true,
        ..Default::default()
    })?;
    check(lit[0] - shaded[0], 1. - (-1f32).exp());
    assert!(shaded[0] > 0.); // diffuse daylight remains in the shadow
    let expected = if history {
        0.5 * (lit[0] + shaded[0])
    } else {
        shaded[0]
    };
    check(transition[0], expected);
    let baked = render(Sample {
        media: &[medium],
        probe: true,
        cut: true,
        ..Default::default()
    })?;
    check(baked[0], 1. - (-1f32).exp());
    check(baked[2], 0.);
    // A calibrated sky map or probe must not receive a second analytic sky.
    for probe in [false, true] {
        let sample = render(Sample {
            media: &[medium],
            sun: true,
            blocked: true,
            probe,
            environment: !probe,
            cut: true,
            ..Default::default()
        })?;
        check(sample[0], 1. - (-1f32).exp());
        check(sample[2], if probe { 0. } else { sample[0] });
    }
    // A centred, unjittered sample has equal red and green weights in
    // sqrt-radiance space. A blocked sun must not add analytic sky fill.
    let mixed = render(Sample {
        media: &[medium],
        ddgi: Some(&fog_probes(-48., false, 1.)),
        sun: true,
        blocked: true,
        snapshot: true,
        ..Default::default()
    })?;
    let scatter = 1. - (-1f32).exp();
    check(mixed[0], 0.5 * scatter);
    check(mixed[1], 0.5 * scatter);
    check(mixed[2], scatter / 3.);
    // The distance field hides the red probes. Updating the remaining
    // irradiance must also work with temporal accumulation and pre-exposure.
    for green in [1., 0., 1.] {
        let air = render(Sample {
            media: &[medium],
            ddgi: Some(&fog_probes(-48., true, green)),
            exposure: Some(0.5),
            ..Default::default()
        })?;
        check(air[0], 0.);
        check(air[1], green * scatter);
        check(air[2], scatter / 6.);
    }
    // Move the grid above the view. The sky covers half the sphere.
    let outside = render(Sample {
        media: &[medium],
        ddgi: Some(&fog_probes(48., false, 1.)),
        ..Default::default()
    })?;
    check(outside[0], scatter);
    check(outside[1], 0.5 * scatter);
    check(outside[2], 0.);
    // A formerly empty cell has no valid shadow sample. The first frame
    // of a moving volume must already agree with the occluded reference.
    render(Sample {
        sun: true,
        blocked: true,
        cut: true,
        ..Default::default()
    })?;
    let entering = render(Sample {
        media: &[medium],
        sun: true,
        blocked: true,
        ..Default::default()
    })?;
    check(entering[0], shaded[0]);
    // The snapshot writes the inactive slot without rotating display history.
    let capture = render(Sample {
        media: &[medium],
        sun: true,
        snapshot: true,
        ..Default::default()
    })?;
    check(capture[0], lit[0]);
    let next = render(Sample {
        media: &[medium],
        sun: true,
        blocked: true,
        exposure: Some(2.),
        ..Default::default()
    })?;
    check(next[0], 2. * shaded[0]);
    let light = PointLight::from_candela([0., 0., -1.], 20., [1.; 3], 100.)?;
    let spot = SpotLight::new(light, [0., 0., -1.], 0.1, 0.4)?;
    assert!(
        render(Sample {
            media: &[medium],
            lights: &[LocalLight::Point(light)],
            cut: true,
            ..Default::default()
        })?[0]
            > 0.1
    );
    check(
        render(Sample {
            media: &[medium],
            lights: &[LocalLight::Spot(spot)],
            cut: true,
            ..Default::default()
        })?[0],
        0.,
    );
    h.close(&mut rt)?;
    crate::validation::check_validation(rt)
}

// A clear camera sees only air. Seed surface demand at the far edge of the
// last clipmap and one fine-level sentinel. The atlas is uniformly blocked,
// so we can tell parent hits from a defined unshadowed miss on the same ray.
fn virtual_sun(config: RuntimeConfig) -> Result<()> {
    use crate::passes::virtual_shadow::{self as vsm, VirtualShadowPrograms};
    use crate::pbr::{Bounds, ShadowSettings};
    const BUDGET: u32 = 120;
    const LAST: usize = vsm::REQUEST_BYTES - vsm::PAGES_PER_AXIS * vsm::PAGES_PER_AXIS / 8;
    let settings = FroxelSettings::new(FroxelQuality::Performance)
        .with_capacity(1, BUDGET)?
        .with_history(false);
    let (programs, motion) = modules(&config, settings)?;
    let virtuals =
        VirtualShadowPrograms::import(config.shader_format(), false, None, reader(&config))?;
    let mut prep = Preparation::new(NonZeroUsize::MIN);
    programs.reserve(&mut prep, SIZE, SIZE, true)?;
    virtuals.reserve_requests(&mut prep)?;
    virtuals.reserve_table(&mut prep)?;
    virtuals.reserve_lighting(&mut prep)?;
    let color = ImageDesc::rgba16_float(9, 9);
    let depth = ImageDesc::depth32(9, 9);
    for desc in [color, depth, vsm::ATLAS_DESC] {
        prep.reserve_image(desc, 1)?;
    }
    prep.reserve_buffer(
        BufferDesc {
            size: crate::pbr::VIEW_BYTES as u64,
        },
        1,
    )?;
    let mut rt = Runtime::new(config, Default::default(), prep.working_set())?;
    let mut pool = GraphPool::new(Default::default(), 1)?;
    let mut h = crate::frame::ViewHistory::prepared(Some(&motion), Some(&programs), SIZE)?;
    let view = perspective()?;
    let sun = Sun::from_rgb_lux([0., 1., 0.], [4. * PI; 3])?;
    let bounds = Bounds::new([-110.; 3], [110.; 3])?;
    let shadow = ShadowSettings {
        distance: 92.,
        ..Default::default()
    };
    let medium = FogVolume::new(
        [0.; 3],
        VolumeShape::Sphere { radius: 200. },
        0.,
        0.03,
        [1.; 3],
    )?;
    for occupied in [0, vsm::PHYSICAL_PAGES - 2, vsm::PHYSICAL_PAGES] {
        let mut g = pool.begin()?;
        let hdr = g.image("fixture", color)?;
        let z = g.image("sky", depth)?;
        clear(&mut g, hdr, z, 0., 1.)?;
        let sky = g.image_view(z, 0, 0)?;
        let atlas = g.image("atlas", vsm::ATLAS_DESC)?;
        g.attachment_pass(
            "blocked atlas",
            RasterAttachments {
                colors: &[],
                color_resolves: &[],
                depth: Some(Attachment {
                    view: g.image_view(atlas, 0, 0)?,
                    load: LoadOp::Clear(0.),
                    store: StoreOp::Store,
                }),
            },
        )?;
        h.begin();
        h.fog.as_mut().unwrap().set_volumes(&[medium])?;
        let frame = h.start_fog(&programs, &mut g, false, view, sun, false)?;
        let req = virtuals.request_pages(&mut g, sky, view, sun, bounds, shadow)?;
        let mut before = vec![0u8; vsm::REQUEST_BYTES];
        before[0] = 0x80;
        for i in 0..occupied {
            before[LAST + i / 8] |= 1 << (i % 8);
        }
        g.upload_buffer("fixture demand", req.mask, 0, &before)?;
        frame.request_pages(&mut g, sky, req)?;
        let pages = virtuals.assign_pages(&mut g, req, None)?;
        let light = virtuals.lighting(&mut g, &req, &pages, atlas)?;
        let mut camera = [0u8; crate::pbr::VIEW_BYTES];
        camera[124..128].copy_from_slice(&1f32.to_le_bytes());
        let camera = record::upload(&mut g, "camera", &light.camera_bytes(&camera))?;
        let lit = Lighting {
            frame,
            camera,
            shadows: [light.atlas, light.table, sky, sky],
            irradiance: g.image_view(hdr, 0, 0)?,
            lights: None,
            mask: None,
        };
        lit.apply(&mut g, hdr, z)?;
        let mask = g.readback_buffer("requests", req.mask, 0, vsm::REQUEST_BYTES as u64)?;
        let shadow = g.readback_image("visibility", frame.fields[2])?;
        let submit = rt.submit(&g.compile()?)?;
        let mut result = rt
            .wait_for_frame(submit.id(), Duration::from_secs(20))?
            .ok_or("shadow fixture timed out")?;
        let mut after = vec![0; vsm::REQUEST_BYTES];
        result.readback_into(mask, &mut after)?;
        assert_eq!(before[..LAST], after[..LAST]);
        assert!(before.iter().zip(&after).all(|(x, y)| x & y == *x));
        let requested = after[LAST..]
            .iter()
            .map(|x| x.count_ones() as usize)
            .sum::<usize>();
        assert_eq!(
            requested,
            (occupied + BUDGET as usize).min(vsm::PHYSICAL_PAGES)
        );
        let mut pixels = [0; 32 * 4];
        result.readback_into(shadow, &mut pixels)?;
        if occupied == 0 {
            assert_eq!(pixels[0], 0, "coarse parent must shadow near air");
        }
        if occupied == vsm::PHYSICAL_PAGES {
            assert_eq!(pixels[2], 255);
        }
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[2] == 255 && p[0] == 255),
            "unmapped air is lit"
        );
    }
    h.close(&mut rt)?;
    crate::validation::check_validation(rt)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan and requested validation layers"]
fn vulkan_air_page_budget() -> Result<()> {
    virtual_sun(RuntimeConfig::Vulkan(Default::default()))
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12 and requested validation layers"]
fn d3d12_air_page_budget() -> Result<()> {
    virtual_sun(RuntimeConfig::D3D12(Default::default()))
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan and requested validation layers"]
fn vulkan_froxel_transfer() -> Result<()> {
    scene(RuntimeConfig::Vulkan(Default::default()), false)?;
    scene(RuntimeConfig::Vulkan(Default::default()), true)
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12 and requested validation layers"]
fn d3d12_froxel_transfer() -> Result<()> {
    scene(RuntimeConfig::D3D12(Default::default()), false)?;
    scene(RuntimeConfig::D3D12(Default::default()), true)
}
