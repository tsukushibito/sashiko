use super::layout::*;
use super::*;

fn specimen() -> Plant {
    Plant {
        root: [0., -0.12, 0.55],
        height: 0.24,
        half_width: 0.14,
        wind: 0.01,
        range: 100.,
        material: Material::Evergreen,
        albedo: [0.1, 0.6, 0.2],
        cluster: None,
    }
}
#[test]
fn bad_and_identical_edits_leave_the_last_block_intact() {
    let mut page = WorldPage::default();
    let i = CAPACITY - 1;
    page.set(i, Some(specimen())).unwrap();
    let before = *page.versions();
    assert!(
        page.set(
            i,
            Some(Plant {
                height: f32::NAN,
                ..specimen()
            })
        )
        .is_err()
    );
    assert!(page.set(CAPACITY, None).is_err());
    page.set(i, Some(specimen())).unwrap();
    assert_eq!(before, *page.versions());
    assert_eq!(page.slots()[i], specimen().pack().unwrap());
    page.set(i, None).unwrap();
    assert_ne!(before[BLOCKS - 1], page.versions()[BLOCKS - 1]);
    assert_eq!(page.slots()[i], [0; RECORD]);
}
#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
mod gpu {
    use super::*;
    use crate::{
        core::{
            capacity::Preparation,
            graph::*,
            runtime::{Runtime, RuntimeConfig, RuntimeLimits},
        },
        pbr::{Sun, ViewInput},
    };
    use std::{error::Error, num::NonZeroUsize, time::Duration};
    const MEMORY: u64 = 4 * 1024 * 1024;
    fn compare(mut api: RuntimeConfig) -> Result<(), Box<dyn Error>> {
        let format = api.shader_format();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("standard-shaders")
            .join(format.asset_directory());
        let read = |name: &str| -> Result<_, Box<dyn Error>> {
            Ok(std::fs::read(
                root.join(format!("{name}.{}", format.extension())),
            )?)
        };
        let programs = WorldPrograms::import(format, read)?.with_motion(
            format,
            &read("world_motion.vert")?,
            &read("world_motion.frag")?,
        )?;
        let [w, h] = [129, 93];
        let mut prep = Preparation::new(NonZeroUsize::MIN);
        programs.reserve(&mut prep, [w, h], SampleCount::X1)?;
        let color = ImageDesc::rgba16_float(w, h);
        let depth = ImageDesc::depth32(w, h);
        prep.reserve_raster_pass("clear", SampleCount::X1, |r| {
            r.transient_attachment("color", color)?;
            r.transient_attachment("depth", depth)
        })?;
        prep.reserve_raster_pass("velocity", SampleCount::X1, |r| {
            r.transient_attachment("velocity", color)
        })?;
        prep.reserve_readback("wind")?;
        prep.reserve_readback("pixels")?;
        prep.reserve_readback("counts")?;
        // Match the window path: one upload pair per changed block can
        // exceed the backend's default number of transient buffers.
        api.fit_preparation(&prep, MEMORY, MEMORY)?;
        let capacity = prep.graph_capacity(GraphCapacity::default())?;
        let mut runtime = Runtime::new(
            api,
            RuntimeLimits {
                graph: capacity,
                ..Default::default()
            },
            prep.working_set(),
        )?;
        let mut pool = GraphPool::new(capacity, 2)?;
        let mut page = WorldPage::default();
        page.set(CAPACITY - 1, Some(specimen()))?;
        page.set(
            0,
            Some(Plant {
                root: [5., 0., 0.5],
                ..specimen()
            }),
        )?;
        let mut state = State::new()?;
        let camera = ViewInput::new(
            crate::view::IDENTITY,
            [0., 0., -1.],
            [0., 0., 1.],
            [1., 2.],
            crate::pbr::Projection::Orthographic,
        )?;
        let sun = Sun::from_lux([0., 1., 0.], [1.; 3], 10.)?;
        let clear = |g: &mut Graph, z| -> Result<_, GraphError> {
            let c = g.image("color", color)?;
            let d = g.image("depth", depth)?;
            g.raster(
                "clear",
                RasterAttachments {
                    colors: &[Attachment {
                        view: g.image_view(c, 0, 0)?,
                        load: LoadOp::Clear([0.; 4]),
                        store: StoreOp::Store,
                    }],
                    color_resolves: &[],
                    depth: Some(Attachment {
                        view: g.image_view(d, 0, 0)?,
                        load: LoadOp::Clear(z),
                        store: StoreOp::Store,
                    }),
                },
                |_| Ok(()),
            )?;
            Ok((c, d))
        };
        let mut reference = None;
        for (visibility, z, expected, size) in [
            (Visibility::Cpu, 1., 1, DATA),
            (Visibility::Frustum, 1., 1, 0),
            (Visibility::HiZ, 1., 1, 0),
            (Visibility::HiZ, 0.25, 0, 0),
            (Visibility::Frustum, 0.25, 1, 0),
            (Visibility::HiZ, 1., 0, BLOCK),
            (Visibility::Frustum, 1., 0, PATCH_LIMIT as u64 * BLOCK),
        ] {
            let opts = WorldView {
                visibility,
                detail_pixels: 2.,
                ..Default::default()
            };
            if size == PATCH_LIMIT as u64 * BLOCK {
                for block in 0..PATCH_LIMIT {
                    page.set(
                        block * BLOCK_SIZE + 1,
                        Some(Plant {
                            root: [-4., 0., 0.5],
                            ..specimen()
                        }),
                    )?;
                }
            }
            if size == BLOCK {
                page.set(CAPACITY - 1, None)?;
                // A discarded graph cannot acknowledge an outstanding edit.
                let mut dropped = pool.begin()?;
                assert_eq!(
                    state.begin().update(&mut dropped, &programs, &page, opts)?,
                    BLOCK as usize
                );
            }
            let mut g = pool.begin()?;
            let (c, d) = clear(&mut g, z)?;
            assert_eq!(
                state.begin().update(&mut g, &programs, &page, opts)?,
                size as usize
            );
            let draw = state
                .prepare_draw(&mut g, &programs, camera, sun, [w, h], 0.)?
                .unwrap();
            draw.record(&mut g, c, d)?;
            let list = draw.list;
            let counts = g.readback_buffer("counts", list, 0, 16)?;
            let pixels = g.readback_image("pixels", c)?;
            let submitted = runtime.submit(&g.compile()?)?;
            state.accept(&submitted, true)?;
            let mut done = runtime
                .wait_for_frame(submitted.id(), Duration::from_secs(15))?
                .ok_or("cover timeout")?;
            let mut bins = [0u8; 16];
            done.readback_into(counts, &mut bins)?;
            let values = bins
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(u32::from_le_bytes)
                .collect::<Vec<_>>();
            assert_eq!(values, [0, 0, expected, 0], "{visibility:?} depth {z}");
            let mut image = vec![0; w as usize * h as usize * 8];
            done.readback_into(pixels, &mut image)?;
            if z == 1. && expected != 0 {
                assert!(image.iter().any(|&v| v != 0));
                assert_eq!(&image, reference.get_or_insert_with(|| image.clone()));
            } else {
                assert!(image.iter().all(|&v| v == 0));
            }
        }
        // Sweep a 2 km square twice, replacing a 100 m cell per submission.
        // Keep 16 blocks live. Adjacent cells must never leak into the
        // current orthographic slab. Alternate materials to detect stale reads.
        let mut owners = [None; BLOCKS];
        let mut transferred = 0usize;
        let mut resident = 0;
        for address in (0..400usize).chain((0..400).rev()) {
            let row = address / 20;
            let col = if row % 2 == 0 {
                address % 20
            } else {
                19 - address % 20
            };
            let x = col as f32 * 100.;
            let z = row as f32 * 100.;
            let slot = address % BLOCKS;
            let changed = owners[slot] != Some(address);
            if changed {
                let material = if (address / BLOCKS).is_multiple_of(2) {
                    Material::Grass
                } else {
                    Material::Evergreen
                };
                for i in 0..BLOCK_SIZE {
                    let root = [
                        x + 3.125 + 6.25 * (i % 16) as f32,
                        0.,
                        z + 3.125 + 6.25 * (i / 16) as f32,
                    ];
                    page.set(
                        slot * BLOCK_SIZE + i,
                        Some(Plant {
                            root,
                            height: 3.,
                            half_width: 1.4,
                            material,
                            range: 300.,
                            ..specimen()
                        }),
                    )?;
                }
                if owners[slot].is_none() {
                    resident += BLOCK_SIZE;
                }
                owners[slot] = Some(address);
            }
            let camera = ViewInput::new(
                [
                    [0.02, 0., 0., 0.],
                    [0., 0.02, 0., 0.],
                    [0., 0., 0.01, 0.],
                    [-(x + 50.) * 0.02, 0., -z * 0.01, 1.],
                ],
                [x + 50., 0., z - 1.],
                [0., 0., 1.],
                [1., 101.],
                crate::pbr::Projection::Orthographic,
            )?;
            let z = 1.;
            let mut g = pool.begin()?;
            let (c, d) = clear(&mut g, z)?;

            let opts = WorldView {
                visibility: Visibility::HiZ,
                ..Default::default()
            };
            let bytes = state.begin().update(&mut g, &programs, &page, opts)?;
            assert_eq!(bytes, if changed { BLOCK as usize } else { 0 });
            transferred += bytes;
            let draw = state
                .prepare_draw(&mut g, &programs, camera, sun, [w, h], 0.)?
                .unwrap();
            draw.record(&mut g, c, d)?;
            let list = draw.list;
            let counts = g.readback_buffer("counts", list, 0, 16)?;
            let read = g.readback_image("pixels", c)?;
            let submitted = runtime.submit(&g.compile()?)?;
            state.accept(&submitted, true)?;
            let mut done = runtime
                .wait_for_frame(submitted.id(), Duration::from_secs(15))?
                .ok_or("sweep timeout")?;
            let mut bins = [0u8; 16];
            done.readback_into(counts, &mut bins)?;
            let mut pixels = [0; 129 * 93 * 8];
            done.readback_into(read, &mut pixels)?;
            assert!(pixels.iter().any(|&byte| byte != 0), "empty cell {address}");
            let mut expected = [0; 4];
            expected[if (address / BLOCKS).is_multiple_of(2) {
                1
            } else {
                3
            }] = BLOCK_SIZE as u32;
            assert_eq!(
                bins.as_chunks::<4>()
                    .0
                    .iter()
                    .copied()
                    .map(u32::from_le_bytes)
                    .collect::<Vec<_>>(),
                expected,
                "cell {address}"
            );
        }
        assert_eq!(resident, CAPACITY);
        assert_eq!(transferred, 784 * BLOCK as usize);
        // Every slot may contribute to both bins during a transition. Check
        // the compacted IDs (atomic order is unspecified) and approach the
        // same screen size from both directions to exercise the history.
        for i in 0..CAPACITY {
            page.set(i, Some(specimen()))?;
        }
        let threshold = specimen().half_width * h as f32 * 0.5;
        let mut cpu = Vec::new();
        for mode in [Visibility::Cpu, Visibility::Frustum, Visibility::HiZ] {
            state.cut();
            let mut history = Vec::new();
            for (step, detail_pixels) in [2., threshold, 16., threshold].into_iter().enumerate() {
                let opts = WorldView {
                    visibility: mode,
                    detail_pixels,
                    ..Default::default()
                };
                let mut g = pool.begin()?;
                let (c, d) = clear(&mut g, 1.)?;
                let bytes = state.begin().update(&mut g, &programs, &page, opts)?;
                let replaced = step == 0 && mode == Visibility::Cpu;
                assert_eq!(bytes, if replaced { DATA as usize } else { 0 });
                let draw = state
                    .prepare_draw(&mut g, &programs, camera, sun, [w, h], 0.)?
                    .unwrap();
                draw.record(&mut g, c, d)?;
                let list = draw.list;
                let read = g.readback_buffer("counts", list, 0, LIST)?;
                let submitted = runtime.submit(&g.compile()?)?;
                state.accept(&submitted, true)?;
                let mut done = runtime
                    .wait_for_frame(submitted.id(), Duration::from_secs(15))?
                    .ok_or("dense transition timeout")?;
                let mut raw = vec![0u8; LIST as usize];
                done.readback_into(read, &mut raw)?;
                let words: Vec<_> = raw
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .copied()
                    .map(u32::from_le_bytes)
                    .collect();
                let size = CAPACITY as u32;
                let counts = match step {
                    0 => [0, 0, size, 0],
                    2 => [0, 0, 0, size],
                    _ => [0, 0, size, size],
                };
                assert_eq!(words[..4], counts);
                if step == 1 || step == 3 {
                    let fade = words[64 + 2 * CAPACITY] >> 20;
                    assert!((1..255).contains(&fade));
                    for bin in [2, 3] {
                        let start = 64 + bin * CAPACITY;
                        let mut ids = words[start..start + CAPACITY].to_vec();
                        ids.sort_unstable();
                        for (i, id) in ids.into_iter().enumerate() {
                            assert_eq!(id, (fade << 20) | (255 << 12) | i as u32);
                        }
                    }
                    history.push(fade);
                }
            }
            assert!(history[0] > history[1]);
            if mode == Visibility::Cpu {
                cpu = history;
            } else {
                assert_eq!(history, cpu);
            }
        }
        state.close(&mut runtime)?;
        check_wind(&mut runtime, &mut pool, &programs, camera, sun, [w, h])?;
        crate::validation::check_validation(runtime)
    }
    // Reuse the submitted color commands at Equal depth. Both sides of
    // the masked silhouette must agree with the motion pass, including
    // untouched background pixels. Interpolate from the CPU-evaluated tip
    // to the fixed root and compare to half-float GPU motion in pixels.
    fn check_wind(
        runtime: &mut Runtime,
        pool: &mut GraphPool,
        programs: &WorldPrograms,
        camera: ViewInput,
        sun: Sun,
        [w, h]: [u32; 2],
    ) -> Result<(), Box<dyn Error>> {
        use half::f16;
        let mut state = State::new()?;
        let mut page = WorldPage::default();
        let plant = specimen();
        page.set(CAPACITY - 1, Some(plant))?;
        use sashiko_environment::{
            Channel, Environment, Keyframe, Settings, Time, Weather, WindSettings, WindSource,
        };
        let mut prior = 0.;
        for (index, sign) in [1., -1., 1., -1., 0.2, -0.3, 0.1, 0., 0.4, -0.5, 0.8, -0.4]
            .into_iter()
            .enumerate()
        {
            // Turn the camera so world Z becomes horizontal screen motion.
            if index == 7 {
                state.cut();
            }
            let camera = if index < 7 {
                camera
            } else {
                ViewInput::new(
                    [
                        [0., 0., -1., 0.],
                        [0., 1., 0., 0.],
                        [1., 0., 0., 0.],
                        [-plant.root[2], 0., 0.5, 1.],
                    ],
                    [1.5, 0., plant.root[2]],
                    [-1., 0., 0.],
                    [1., 2.],
                    crate::pbr::Projection::Orthographic,
                )?
            };
            if index == 2 || index == 9 {
                page.set(
                    CAPACITY - 1,
                    Some(Plant {
                        albedo: [if index == 2 { 0.3 } else { 0.5 }; 3],
                        ..plant
                    }),
                )?;
            }
            let mut settings = Settings::default();
            let mut weather = Weather {
                wind: [sign * 10., 0.].into(),
                ..Weather::default()
            };
            if index >= 4 {
                settings.seed = 44;
                settings.wind = WindSettings {
                    channel: Some(Channel {
                        center: [0., 0.].into(),
                        radius_m: 4.,
                        axis: [1., 2.].into(),
                        along: 1.3,
                        across: 0.45,
                    }),
                    source: Some(WindSource {
                        center: [0., 0., 0.].into(),
                        radius_m: 2.,
                        velocity: [1., 0., -2.].into(),
                    }),
                    ..Default::default()
                };
                weather.gust_mps = 6.;
                weather.turbulence_mps = 1.;
            }
            let wind = Environment::new(settings, [Keyframe { at: 0, weather }])?
                .snapshot(Time {
                    wind: 37521 * index as u64,
                    ..Default::default()
                })
                .wind;
            let bend = wind.bend(plant.root.into());
            let current = if index < 7 { bend.x() } else { bend.y() };
            let options = WorldView {
                wind,
                detail_pixels: 2.,
                ..Default::default()
            };
            if index == 1 {
                let mut g = pool.begin()?;
                state.begin().update(&mut g, programs, &page, options)?;
                state.prepare_draw(&mut g, programs, camera, sun, [w, h], 0.375)?;
            }
            let mut g = pool.begin()?;
            let color = g.image("color", ImageDesc::rgba16_float(w, h))?;
            let velocity = g.image("velocity", ImageDesc::rgba16_float(w, h))?;
            let depth = g.image("depth", ImageDesc::depth32(w, h))?;
            let clear = |image| -> Result<_, GraphError> {
                Ok(Attachment {
                    view: g.image_view(image, 0, 0)?,
                    load: LoadOp::Clear([0.; 4]),
                    store: StoreOp::Store,
                })
            };
            g.attachment_pass(
                "clear",
                RasterAttachments {
                    colors: &[clear(color)?, clear(velocity)?],
                    color_resolves: &[],
                    depth: Some(Attachment {
                        view: g.image_view(depth, 0, 0)?,
                        load: LoadOp::Clear(1.),
                        store: StoreOp::Store,
                    }),
                },
            )?;
            state.begin().update(&mut g, programs, &page, options)?;
            let draw = state
                .prepare_draw(&mut g, programs, camera, sun, [w, h], 0.375)?
                .unwrap();
            draw.record(&mut g, color, depth)?;
            draw.motion(&mut g, camera, depth, velocity)?;
            let shaded = g.readback_image("pixels", color)?;
            let motion = g.readback_image("wind", velocity)?;
            let submission = runtime.submit(&g.compile()?)?;
            // A measurement may consume resources without replacing display history.
            let display = !matches!(index, 5 | 9);
            state.accept(&submission, display)?;
            let mut done = runtime
                .wait_for_frame(submission.id(), Duration::from_secs(15))?
                .ok_or("wind timeout")?;
            let mut pixels = vec![0; w as usize * h as usize * 8];
            let mut velocities = vec![0; pixels.len()];
            done.readback_into(shaded, &mut pixels)?;
            done.readback_into(motion, &mut velocities)?;
            let mut seen = 0;
            for (i, (color, mv)) in pixels
                .as_chunks::<8>()
                .0
                .iter()
                .zip(velocities.as_chunks::<8>().0)
                .enumerate()
            {
                let [dx, dy, z, d] = std::array::from_fn(|j| {
                    f16::from_le_bytes([mv[2 * j], mv[2 * j + 1]]).to_f32()
                });
                assert_eq!(d > 0., color != &[0; 8], "coverage pixel {i}");
                if d > 0. {
                    seen += 1;
                    assert_eq!([dy, d], [0., 1.]);
                    if matches!(index, 0 | 2 | 7 | 9 | 10) {
                        assert_eq!([dx, z], [0., 0.]);
                    } else {
                        let y = 2. * ((i / w as usize) as f32 + 0.5) / h as f32 - 1.;
                        let sway =
                            (prior - current) * 0.5 * w as f32 * plant.wind * (y - plant.root[1])
                                / plant.height;
                        assert_eq!(z, 1.);
                        assert!(
                            (dx - sway).abs() < 0.004,
                            "frame {index} pixel {i} {dx} vs {sway}"
                        );
                    }
                }
            }
            assert!(seen > 12);
            if display {
                prior = current;
            }
        }
        state.close(runtime)
    }
    #[cfg(feature = "vulkan")]
    #[test]
    #[ignore = "requires a Vulkan GPU"]
    fn vulkan_world() -> Result<(), Box<dyn Error>> {
        compare(RuntimeConfig::Vulkan(Default::default()))
    }
    #[cfg(all(windows, feature = "d3d12"))]
    #[test]
    #[ignore = "requires a D3D12 GPU"]
    fn d3d12_world() -> Result<(), Box<dyn Error>> {
        compare(RuntimeConfig::D3D12(Default::default()))
    }
}
