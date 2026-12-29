#![cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]

use sashiko_renderer_core::{
    capacity::Preparation,
    graph::{Attachment, GraphCapacity, GraphPool, ImageDesc, LoadOp, RasterAttachments, StoreOp},
    runtime::{Runtime, RuntimeConfig, RuntimeLimits},
};
use sashiko_renderer_pbr::{
    passes::virtual_shadow::{
        self, LEVELS, PAGES_PER_AXIS, PHYSICAL_PAGES, REQUEST_BYTES, TABLE_BYTES,
    },
    pbr::{Bounds, Defaults, Projection, ShadowSettings, Sun, ViewInput},
};
use std::{num::NonZeroUsize, time::Duration};

#[path = "virtual_shadow/timing.rs"]
mod timing;

#[path = "../examples/support/procedural.rs"]
mod procedural;
use sashiko_renderer_pbr::material::{AlphaMode, MaterialArguments, graph as ir};

fn surface(mode: AlphaMode, double_sided: bool, cutoff: f32) -> MaterialArguments {
    let g = ir::Material::dielectric().with_coverage(ir::Coverage {
        mode,
        double_sided,
        cutoff,
        opacity: ir::texture("coverage").channel(ir::Channel::A),
    });
    MaterialArguments::new(&g.compile().unwrap().instantiate()).unwrap()
}

fn templates() -> impl Iterator<Item = MaterialArguments> {
    [AlphaMode::Opaque, AlphaMode::Mask]
        .into_iter()
        .flat_map(|mode| [false, true].map(|double| surface(mode, double, 0.5)))
}

fn shaders(config: RuntimeConfig) -> virtual_shadow::VirtualShadowPrograms {
    let format = config.shader_format();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("standard-shaders");
    let mut assets = procedural::load(format, &root).unwrap();
    let layouts: Vec<_> = templates().map(|a| a.template().clone()).collect();
    assets.register_templates(&layouts).unwrap();
    let root = root.join(format.asset_directory());
    virtual_shadow::VirtualShadowPrograms::import::<Box<dyn std::error::Error>>(
        format,
        true,
        None,
        |name| {
            Ok(std::fs::read(
                root.join(format!("{name}.{}", format.extension())),
            )?)
        },
    )
    .unwrap()
    .with_materials(&assets)
    .unwrap()
}

fn check_requests(mut config: RuntimeConfig) {
    let programs = shaders(config);
    // The sole pixel projects to the intersection of four pages at every level.
    let identity = std::array::from_fn(|col| std::array::from_fn(|row| f32::from(row == col)));
    let camera = ViewInput::new(
        identity,
        [0., 0., -0.01],
        [0., 0., 1.],
        [0.01, 1.01],
        Projection::Orthographic,
    )
    .unwrap();
    let sun = Sun::from_lux([0., 0., 1.], [1.; 3], 1.).unwrap();
    let bounds = Bounds::new([-1.; 3], [1.; 3]).unwrap();
    let settings = |distance| ShadowSettings {
        distance,
        ..Default::default()
    };
    let mut prep = Preparation::new(NonZeroUsize::MIN);
    programs.reserve_requests(&mut prep).unwrap();
    programs.reserve_table(&mut prep).unwrap();
    programs.reserve_invalidation(&mut prep).unwrap();
    programs.reserve_atlas(&mut prep, 128).unwrap();
    programs.reserve_camera_depth(&mut prep, [1, 1], 1).unwrap();
    prep.add_working_set(sashiko_renderer_core::capacity::WorkingSet {
        samplers: &[sashiko_renderer_core::program::SamplerDescriptor::LinearRepeat],
        ..Default::default()
    })
    .unwrap();
    programs.reserve_visibility(&mut prep, [1, 1]).unwrap();
    prep.reserve_transient_image("coverage", ImageDesc::rgba8(2, 1))
        .unwrap();
    Defaults::Materials.prepare(&mut prep).unwrap();
    prep.reserve_image(ImageDesc::rgba8(1, 1), 1).unwrap();
    let sizes: std::collections::BTreeSet<_> = templates()
        .map(|a| a.desc().size)
        .chain([surface(AlphaMode::Blend, true, 0.5).desc().size])
        .chain([sashiko_renderer_pbr::material::SPECIAL_ARGUMENT_BYTES as u64])
        .collect();
    for size in sizes {
        prep.reserve_buffer(sashiko_renderer_core::graph::BufferDesc { size }, 2)
            .unwrap();
    }
    for size in [4 * 48, 24] {
        prep.reserve_buffer(sashiko_renderer_core::graph::BufferDesc { size }, 1)
            .unwrap();
    }
    config
        .fit_preparation(&prep, 128 * 1024, 65 * 1024 * 1024)
        .unwrap();
    let depth = ImageDesc::depth32(1, 1);
    prep.reserve_transient_image("depth", depth).unwrap();
    // Include exact page boundaries, multiple words in one row and
    // footprints extending past both edges of the virtual image.
    let planes = [
        ([517, 273], 1.0),
        ([37, 19], 1.0),
        ([1, 1], 0.0),
        ([3, 1], 128.0),
        ([1, 3], 4097.0),
        ([2, 2], 8192.0),
    ];
    for ([w, h], _) in planes {
        prep.reserve_transient_image("odd depth", ImageDesc::depth32(w, h))
            .unwrap();
    }
    let limits = prep
        .runtime_limits(RuntimeLimits {
            graph: GraphCapacity::default(),
            ..Default::default()
        })
        .unwrap();
    let mut runtime = Runtime::new(config, limits, prep.working_set()).unwrap();
    let mut pool = GraphPool::new(limits.graph, 1).unwrap();
    let cases = [
        (0.5, 60., 0, 0),
        (0.5, 60., 2, 1),
        // With the eye at -0.01, (0.63 + 0.01) * 2 is the first
        // transition. Equality advances to the next coarser page.
        (0.62, 60., 1, 0),
        (0.63, 60., 1, 1),
        (0.63, 60., 7, 7),
        (1., 60., 0, LEVELS),
        (0.5, 0.1, 0, LEVELS),
    ]
    .map(|(z, distance, bias, level)| (z, distance, bias, 0_f32, 0_f32, level, level));
    // A negative bias chooses L0 for each of these pixels. The actual
    // orthographic receiver lies outside one or more snapped grids, or
    // within a normal-offset texel of the edge. Check both signs and an
    // eye displaced across a page boundary. The last two columns are the
    // first level containing the centre and the first covering the halo.
    let edges = [
        (0.5, 60., -2, 4., 0., 1, 1),
        (0.5, 60., -2, -4., 0., 1, 1),
        (0.5, 60., -7, 12., 0., 3, 3),
        (0.5, 60., -2, 2.559_875, 0., 0, 1),
        (0.5, 60., -2, -2.559_875, 0., 0, 1),
        (0.5, 60., -2, 2.58, 0.05, 0, 0),
        (0.5, 60., -2, 2.58, 0.03, 1, 1),
    ];
    for (compact, (z, distance, bias, x, eye_x, first_level, covered)) in
        [false, true].into_iter().flat_map(|compact| {
            cases
                .into_iter()
                .chain(edges)
                .map(move |case| (compact, case))
        })
    {
        let mut clip = identity;
        clip[3][0] = -x;
        let camera = ViewInput::new(
            clip,
            [eye_x, 0., -0.01],
            [0., 0., 1.],
            [0.01, 1.01],
            Projection::Orthographic,
        )
        .unwrap();
        let mut graph = pool.begin().unwrap();
        let depth = graph.image("depth", depth).unwrap();
        let view = graph.image_view(depth, 0, 0).unwrap();
        graph
            .raster(
                "camera depth",
                RasterAttachments {
                    colors: &[],
                    color_resolves: &[],
                    depth: Some(Attachment {
                        view,
                        load: LoadOp::Clear(z),
                        store: StoreOp::Store,
                    }),
                },
                |_| Ok(()),
            )
            .unwrap();
        let requests = programs
            .request_pages(
                &mut graph,
                view,
                camera,
                sun,
                Bounds::new([-16.; 3], [16.; 3]).unwrap(),
                ShadowSettings {
                    virtual_lod_bias: bias,
                    virtual_fallback: if compact {
                        sashiko_renderer_pbr::pbr::VirtualFallback::Compact
                    } else {
                        Default::default()
                    },
                    ..settings(distance)
                },
            )
            .unwrap();
        let pages = programs.assign_pages(&mut graph, requests, None).unwrap();
        let capture = graph
            .readback_buffer("table entries", pages.table, 0, TABLE_BYTES as u64)
            .unwrap();
        let plan = graph.compile().unwrap();
        let submitted = runtime.submit(&plan).unwrap().id();
        let mut bits = vec![255; TABLE_BYTES];
        runtime
            .wait_for_frame(submitted, Duration::from_secs(30))
            .unwrap()
            .unwrap()
            .readback_into(capture, &mut bits)
            .unwrap();
        let mut expected = vec![0u32; TABLE_BYTES / 4];
        if first_level < LEVELS {
            let mut slot = 1;
            for level in std::iter::once(LEVELS - 1).chain(first_level..LEVELS - 1) {
                if compact && level > covered && level != LEVELS - 1 {
                    continue;
                }
                let scale = 25. / (1 << level) as f64;
                // Origins are snapped on the host, but the GPU projects to
                // single-precision texels before expanding the normal halo.
                // At 2.58 m L6 rounds exactly to one texel beyond a page.
                let origin = (f64::from(eye_x) * scale).floor() as f32;
                let page = x * scale as f32 + (64. - origin);
                let halo = 1. / virtual_shadow::PAGE_TEXELS as f32;
                let lo = (page - halo).floor() as usize;
                let hi = ((page + halo).floor() as usize).min(PAGES_PER_AXIS - 1);
                for y in [63, 64] {
                    for x in lo..=hi {
                        expected[(level * PAGES_PER_AXIS + y) * PAGES_PER_AXIS + x] = slot;
                        slot += 1;
                    }
                }
            }
        }
        assert!(
            bits.as_chunks::<4>()
                .0
                .iter()
                .map(|b| u32::from_le_bytes(*b))
                .eq(expected),
            "unexpected virtual pages for depth {z}, x {x}, eye {eye_x}, bias {bias}, compact {compact}"
        );
    }
    // A dense plane straddles many workgroups, while the small sparse one
    // also leaves empty groups and partial blocks. Compare every request
    // bit before the physical allocation can hide a missing or surplus page.
    for ([width, height], halo) in planes {
        let mut graph = pool.begin().unwrap();
        let image = graph
            .image("odd depth", ImageDesc::depth32(width, height))
            .unwrap();
        let view = graph.image_view(image, 0, 0).unwrap();
        graph
            .raster(
                "orthographic plane",
                RasterAttachments {
                    colors: &[],
                    color_resolves: &[],
                    depth: Some(Attachment {
                        view,
                        load: LoadOp::Clear(0.5),
                        store: StoreOp::Store,
                    }),
                },
                |_| Ok(()),
            )
            .unwrap();
        let pages = programs
            .request_pages(
                &mut graph,
                view,
                camera,
                sun,
                bounds,
                ShadowSettings {
                    resolution: 32768,
                    virtual_lod_bias: -1,
                    normal_offset_texels: halo,
                    ..settings(60.)
                },
            )
            .unwrap();
        let capture = graph
            .readback_buffer("requested pages", pages.mask, 0, REQUEST_BYTES as u64)
            .unwrap();
        let plan = graph.compile().unwrap();
        let id = runtime.submit(&plan).unwrap().id();
        let mut bits = vec![0; REQUEST_BYTES];
        runtime
            .wait_for_frame(id, Duration::from_secs(30))
            .unwrap()
            .unwrap()
            .readback_into(capture, &mut bits)
            .unwrap();
        let mut expected = vec![0u8; REQUEST_BYTES];
        for level in 0..LEVELS {
            // Identity view, sun along +Z. Bias -1 selects level zero for
            // the entire plane. All ancestors receive the same texel halo.
            let covered = |size: u32| {
                let mut axis = std::collections::BTreeSet::new();
                for pixel in 0..size {
                    let x = (2 * pixel + 1) as f64 / size as f64 - 1.;
                    let t = 8192. + x * (3200. / (1 << level) as f64);
                    let first = ((t - f64::from(halo)).max(0.) / 128.).floor() as usize;
                    let last = ((t + f64::from(halo)) / 128.).floor() as usize;
                    axis.extend(first..=last.min(PAGES_PER_AXIS - 1));
                }
                axis
            };
            let xs = covered(width);
            for y in covered(height) {
                for &x in &xs {
                    let bit = (level * PAGES_PER_AXIS + y) * PAGES_PER_AXIS + x;
                    expected[bit / 8] |= 1 << (bit % 8);
                }
            }
        }
        if let Some(i) = bits.iter().zip(&expected).position(|(a, b)| a != b) {
            panic!(
                "{width}x{height} halo {halo} mask byte {i}: {:08b} != {:08b}",
                bits[i], expected[i]
            );
        }
    }
    // Flood the nearest level but reserve one coarse page. It must survive
    // exhaustion, and every physical tile can have at most one owner.
    let mut graph = pool.begin().unwrap();
    let mask_buffer = graph
        .buffer(
            "pressure",
            sashiko_renderer_core::graph::BufferDesc {
                size: REQUEST_BYTES as u64,
            },
        )
        .unwrap();
    let mut mask = vec![0; REQUEST_BYTES];
    mask[..REQUEST_BYTES / LEVELS].fill(255);
    mask[REQUEST_BYTES - 1] = 128;
    graph
        .upload_buffer("all fine and one coarse", mask_buffer, 0, &mask)
        .unwrap();
    let sky = graph.image("empty view", depth).unwrap();
    let sky = graph.image_view(sky, 0, 0).unwrap();
    graph
        .raster(
            "sky",
            RasterAttachments {
                colors: &[],
                color_resolves: &[],
                depth: Some(Attachment {
                    view: sky,
                    load: LoadOp::Clear(1.),
                    store: StoreOp::Store,
                }),
            },
            |_| Ok(()),
        )
        .unwrap();
    let mut requests = programs
        .request_pages(&mut graph, sky, camera, sun, bounds, settings(60.))
        .unwrap();
    requests.mask = mask_buffer;
    let pages = programs.assign_pages(&mut graph, requests, None).unwrap();
    let capture = graph
        .readback_buffer("table", pages.table, 0, TABLE_BYTES as u64)
        .unwrap();
    let plan = graph.compile().unwrap();
    let submitted = runtime.submit(&plan).unwrap().id();
    let mut bytes = vec![0; TABLE_BYTES];
    runtime
        .wait_for_frame(submitted, Duration::from_secs(30))
        .unwrap()
        .unwrap()
        .readback_into(capture, &mut bytes)
        .unwrap();
    let entries = bytes.as_chunks::<4>().0;
    for (i, &entry) in entries.iter().enumerate() {
        let expected = if i == entries.len() - 1 {
            1
        } else if i < PHYSICAL_PAGES - 1 {
            i as u32 + 2
        } else {
            0
        };
        assert_eq!(u32::from_le_bytes(entry), expected);
    }
    drop(plan);
    // Slot zero already owns the coarse page (-1,-1). Other requested
    // pages must be cleared, adjacent unallocated and matching slots retained.
    // Exercise the receiver's level selection independently of the page requests.
    // At each transition keep a lit fine page and a shadowed coarse ancestor.
    // With the eye at -0.01, depth 0.63 reaches the threshold exactly.
    let transition = 0.63_f32;
    let boundaries = (1..=7).flat_map(|bias| {
        [
            (1, bias, transition.next_down(), false),
            (1, bias, transition, true),
        ]
    });
    let cases = (0..4).map(|mode| (mode, 0, 0.5, mode == 2));
    for (mode, bias, z, shadowed) in cases.chain(boundaries) {
        let mut graph = pool.begin().unwrap();
        let depth = graph.image("depth", depth).unwrap();
        let view = graph.image_view(depth, 0, 0).unwrap();
        graph
            .raster(
                "a receiver",
                RasterAttachments {
                    colors: &[],
                    color_resolves: &[],
                    depth: Some(Attachment {
                        view,
                        load: LoadOp::Clear(z),
                        store: StoreOp::Store,
                    }),
                },
                |_| Ok(()),
            )
            .unwrap();
        let requests = programs
            .request_pages(
                &mut graph,
                view,
                camera,
                sun,
                bounds,
                ShadowSettings {
                    virtual_lod_bias: bias,
                    ..settings(60.)
                },
            )
            .unwrap();
        if mode != 0 {
            // Keep four coarse tiles; optionally keep only the centre fine tile.
            // An absent fine centre must resolve its whole footprint in the coarse tile.
            let fine = (bias - 1).max(0) as usize;
            let mut sparse = vec![0u8; REQUEST_BYTES];
            for (level, x, y) in [
                (7, 63, 63),
                (7, 63, 64),
                (7, 64, 63),
                (7, 64, 64),
                (fine, 64, 64),
            ] {
                if level == fine && mode == 2 {
                    continue;
                }
                let index = (level * 128 + y) * 128 + x;
                sparse[index / 8] |= 1 << (index % 8);
            }
            if mode == 3 {
                for x in [68, 80] {
                    let i = 64 * PAGES_PER_AXIS + x;
                    sparse[i / 8] |= 1 << (i % 8);
                }
            }
            graph
                .upload_buffer("force parent fallback", requests.mask, 0, &sparse)
                .unwrap();
        }
        let prior = graph
            .buffer(
                "prior owners",
                sashiko_renderer_core::graph::BufferDesc {
                    size: virtual_shadow::SLOT_BYTES as u64,
                },
            )
            .unwrap();
        let mut prior_bytes = vec![0; virtual_shadow::SLOT_BYTES];
        prior_bytes[..16].copy_from_slice(
            [8u32, u32::MAX, u32::MAX, 1]
                .map(u32::to_le_bytes)
                .as_flattened(),
        );
        if mode == 2 || bias > 0 {
            prior_bytes[3 * 16..4 * 16]
                .copy_from_slice([8u32, 0, 0, 1].map(u32::to_le_bytes).as_flattened());
        }
        if mode == 3 {
            // Their current request ranks are 4..7; accepted physical slots must survive that change.
            for (slot, page_x) in [(104, 0), (105, 4), (106, 16)] {
                prior_bytes[slot * 16..(slot + 1) * 16]
                    .copy_from_slice([1u32, page_x, 0, 0].map(u32::to_le_bytes).as_flattened());
            }
        }
        graph
            .upload_buffer("seed owners", prior, 0, &prior_bytes)
            .unwrap();
        let pages = programs
            .assign_pages(&mut graph, requests, Some(prior))
            .unwrap();
        let dirty = if mode == 3 {
            // A caster is removed from the old tile's outer corner and added
            // to a second tile's outer corner. A third retained tile is remote.
            let changed = [0., 0.16].map(|x| {
                Some(
                    Bounds::new(
                        [x - 1.5 / 3200., -1.5 / 3200., 0.5],
                        [x - 0.75 / 3200., -0.75 / 3200., 1.0],
                    )
                    .unwrap(),
                )
            });
            programs
                .invalidate_casters(&mut graph, &requests, &pages, &changed)
                .unwrap();
            Some(
                graph
                    .readback_buffer("three fine owners", pages.slots, 104 * 16, 3 * 16)
                    .unwrap(),
            )
        } else {
            None
        };
        let atlas = graph.image("atlas", virtual_shadow::ATLAS_DESC).unwrap();
        let atlas_view = graph.image_view(atlas, 0, 0).unwrap();
        graph
            .raster(
                "previous caster depth",
                RasterAttachments {
                    colors: &[],
                    color_resolves: &[],
                    depth: Some(Attachment {
                        view: atlas_view,
                        load: LoadOp::Clear(0.25),
                        store: StoreOp::Store,
                    }),
                },
                |_| Ok(()),
            )
            .unwrap();
        programs
            .draw_atlas(&mut graph, atlas, &pages, true, |_| Ok(()))
            .unwrap();
        let visibility = programs
            .resolve_visibility(&mut graph, view, requests, &pages, atlas)
            .unwrap();
        let visible = graph.readback_image("filtered sun", visibility).unwrap();
        let capture =
            (mode == 0).then(|| graph.readback_image("atlas after update", atlas).unwrap());
        let plan = graph.compile().unwrap();
        let submitted = runtime.submit(&plan).unwrap().id();
        let mut frame = runtime
            .wait_for_frame(submitted, Duration::from_secs(30))
            .unwrap()
            .unwrap();
        let mut result = [0u8; 8];
        frame.readback_into(visible, &mut result).unwrap();
        if let Some(dirty) = dirty {
            let mut bytes = [0u8; 3 * 16];
            frame.readback_into(dirty, &mut bytes).unwrap();
            let flags: Vec<_> = bytes
                .as_chunks::<16>()
                .0
                .iter()
                .map(|slot| u32::from_le_bytes(slot[12..].try_into().unwrap()))
                .collect();
            assert_eq!(flags, [1, 1, 0]);
        }
        let red = u16::from_le_bytes([result[0], result[1]]);
        assert_eq!(
            red,
            if shadowed { 0 } else { 0x3c00 },
            "mode {mode}, bias {bias}, depth {z}"
        );
        let Some(capture) = capture else {
            continue;
        };
        let mut pixels = vec![0u8; 4096 * 4096 * 4];
        frame.readback_into(capture, &mut pixels).unwrap();
        for (y, row) in pixels.as_chunks::<{ 4096 * 4 }>().0.iter().enumerate() {
            for (x, value) in row.as_chunks::<4>().0.iter().enumerate() {
                let tile = virtual_shadow::TILE_TEXELS;
                let columns = virtual_shadow::TILES_PER_AXIS;
                let slot = y / tile * columns + x / tile;
                let dirty = x / tile < columns && (1..32).contains(&slot);
                assert_eq!(
                    *value,
                    if dirty { 1.0_f32 } else { 0.25 }.to_le_bytes(),
                    "atlas pixel {x},{y}"
                );
            }
        }
    }
    check_casters(
        &programs,
        &mut runtime,
        &mut pool,
        camera,
        sun,
        Bounds::new([-2.; 3], [2.; 3]).unwrap(),
    );
    match config {
        #[cfg(feature = "vulkan")]
        RuntimeConfig::Vulkan(_) => {
            let monitor = runtime.as_vulkan().unwrap().validation_monitor();
            drop(runtime);
            let report = monitor.report();
            assert!(report.is_clean(), "{report:?}");
            if cfg!(feature = "development-validation") {
                assert_eq!(report.core_validation, Some(true));
                assert_eq!(report.synchronization_validation, Some(true));
            }
        }
        #[cfg(all(windows, feature = "d3d12"))]
        RuntimeConfig::D3D12(_) => {
            let monitor = runtime.as_d3d12().unwrap().validation_monitor();
            drop(runtime);
            let report = monitor.snapshot();
            assert!(report.is_clean(), "{report:?}");
            if cfg!(feature = "development-validation") {
                assert!(
                    report.debug_layer_enabled
                        && report.gpu_based_validation_enabled
                        && report.teardown_checked
                );
            }
        }
    }
}

fn check_casters(
    programs: &virtual_shadow::VirtualShadowPrograms,
    runtime: &mut Runtime,
    pool: &mut GraphPool,
    camera: ViewInput,
    sun: Sun,
    bounds: Bounds,
) {
    use sashiko_renderer_core::graph::BufferDesc;
    use sashiko_renderer_pbr::pbr::{AtlasTile, Transform};
    // Grass uses the typed leaf shader. A graph with matching alpha
    // settings uses different programs and must ignore the new controls.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Probe {
        Ordinary,
        HiddenReceiver,
        Graph,
        Fine,
        Broad,
        Both,
    }
    let texel = {
        let mut graph = pool.begin().unwrap();
        let texel = graph.image("leaf", ImageDesc::rgba8(1, 1)).unwrap();
        graph.upload_image("white", texel, &[255; 4]).unwrap();
        graph.export_image(texel).unwrap();
        let pending = runtime.submit(&graph.compile().unwrap()).unwrap();
        let texture = pending.export_image(texel).unwrap();
        runtime
            .wait_for_frame(pending.id(), Duration::from_secs(30))
            .unwrap()
            .unwrap();
        texture
    };
    let leaf = sashiko_renderer_pbr::material::LeafCluster::new(
        texel.clone().into(),
        texel.clone().into(),
        0.5,
    )
    .blade(texel.clone().into(), 0., 0)
    .unwrap();
    // An opaque square or an alpha-tested leaf covers the receiver. Reversing
    // its winding tests single-sided, double-sided, and mirrored placements.
    let materials = [
        (AlphaMode::Opaque, [0, 0], false, false, false, 0),
        (AlphaMode::Mask, [0, 0], false, false, false, 0x3c00),
        (AlphaMode::Mask, [255, 255], false, false, false, 0),
        (AlphaMode::Mask, [255, 255], true, false, false, 0x3c00),
        (AlphaMode::Mask, [255, 255], true, true, false, 0),
        (AlphaMode::Mask, [255, 255], false, false, true, 0),
        (AlphaMode::Mask, [0, 255], false, true, false, 0x3800),
        (AlphaMode::Blend, [255, 255], false, true, false, 0x3c00),
    ];
    // A receiver sits 1/8 texel inside an edge or corner. Only its centre
    // page is resident. A square stops 3/4 texel outside the interior, so
    // only the outer gutter texel can store its depth. Its PCF weight is
    // (1/2 - 1/8) / 3 = 1/8 per crossed axis.
    let gutters = [
        [-1, -1],
        [-1, 1],
        [1, -1],
        [1, 1],
        [1, 0],
        [-1, 0],
        [0, 1],
        [0, -1],
    ];
    let cases = materials
        .into_iter()
        .map(|case| (case, [0, 0], None))
        // UV 0.5 straddles the two texels in the ordinary half-shadow
        // case. An atlas transform must move it to exactly one texel.
        .chain([(0, 0x3c00), (1, 0)].map(|(x, expected)| {
            (
                (AlphaMode::Mask, [0, 255], false, false, true, expected),
                [0, 0],
                Some(AtlasTile::new(2, x, 0).unwrap()),
            )
        }))
        .chain(gutters.map(|side| {
            let expected = if side.contains(&0) { 0x3b00 } else { 0x3be0 };
            (
                (AlphaMode::Opaque, [255; 2], false, true, false, expected),
                side,
                None,
            )
        }))
        .map(|case| (case, 0.))
        // A coplanar patch must remain lit, but a caster 5 mm toward
        // the sun must already shadow the receiver at this page corner.
        .chain([(0., 0x3c00), (0.005, 0)].map(|(gap, expected)| {
            (
                (
                    (AlphaMode::Opaque, [255; 2], false, true, false, expected),
                    [0, 0],
                    None,
                ),
                gap - 1.,
            )
        }))
        .map(|case| (case, Probe::Ordinary))
        // A fully transparent side of the camera LOD transition cannot
        // request pages in front of the grass visible through it.
        .chain([(
            (
                (
                    (AlphaMode::Opaque, [255; 2], false, true, false, 0x3c00),
                    [0, 0],
                    None,
                ),
                0.,
            ),
            Probe::HiddenReceiver,
        )])
        .chain(
            [Probe::Graph, Probe::Fine, Probe::Broad, Probe::Both].map(|probe| {
                let opaque = (AlphaMode::Mask, [255; 2], false, true, false, 0);
                (((opaque, [0, 0], None), 0.), probe)
            }),
        );
    let mut split = [0.; 2];
    for (((params, side, tile), dz), probe) in cases {
        let (mode, alpha, back, double_sided, mirror, expected) = params;
        let camera = if side == [0, 0] {
            camera
        } else {
            let [x, y] = side.map(|v| v as f32 * 0.125 / 3200.);
            let mut clip = camera.clip_from_world();
            clip[3][0] -= x;
            clip[3][1] -= y;
            ViewInput::new(
                clip,
                [x, y, -0.01],
                [0., 0., 1.],
                [0.01, 1.01],
                Projection::Orthographic,
            )
            .unwrap()
        };
        let mut graph = pool.begin().unwrap();
        let vertices = graph.buffer("square", BufferDesc { size: 4 * 48 }).unwrap();
        let mut words = [0f32; 48];
        for (v, (x, y)) in words.as_chunks_mut::<12>().0.iter_mut().zip([
            (-0.02, -0.02),
            (0.02, -0.02),
            (0.02, 0.02),
            (-0.02, 0.02),
        ]) {
            v[..3].copy_from_slice(&[x, y, 1.5]);
            v[10] = x * 25. + 0.5;
            v[11] = y * 25. + 0.5;
        }
        graph
            .upload_buffer(
                "positions and UVs",
                vertices,
                0,
                words.map(f32::to_le_bytes).as_flattened(),
            )
            .unwrap();
        let indices = graph.buffer("faces", BufferDesc { size: 24 }).unwrap();
        let order = if back {
            [0, 2, 1, 0, 3, 2]
        } else {
            [0, 1, 2, 0, 2, 3]
        };
        graph
            .upload_buffer(
                "winding",
                indices,
                0,
                order.map(u32::to_le_bytes).as_flattened(),
            )
            .unwrap();
        let texture = graph.image("coverage", ImageDesc::rgba8(2, 1)).unwrap();
        graph
            .upload_image(
                "alpha texels",
                texture,
                &[255, 255, 255, alpha[0], 255, 255, 255, alpha[1]],
            )
            .unwrap();
        let texture = graph.image_view(texture, 0, 0).unwrap();
        let bind = |graph: &mut sashiko_renderer_core::graph::Graph,
                    name: &str,
                    arguments: MaterialArguments| {
            let views = &[texture][..arguments.template().maps().len()];
            arguments.resolve(graph, name, views).unwrap()
        };
        let material = if matches!(probe, Probe::Fine | Probe::Broad | Probe::Both) {
            let defaults = Defaults::Materials.upload(&mut graph).unwrap();
            leaf.resolve(&mut graph, "blade", Some(&defaults)).unwrap()
        } else {
            bind(&mut graph, "factors", surface(mode, double_sided, 0.5))
        };
        let mesh = sashiko_renderer_pbr::mesh::Mesh {
            bounds: Bounds::new([-0.02, -0.02, 1.5], [0.02, 0.02, 1.5]).unwrap(),
            vertex_stride: 48,
            vertices,
            indices,
            first_index: 0,
            index_count: 6,
        };
        let projection = sashiko_renderer_pbr::passes::camera_matrix(&mut graph, camera).unwrap();
        let receiver = bind(
            &mut graph,
            "receiver surface",
            surface(
                if tile.is_some() {
                    AlphaMode::Mask
                } else {
                    AlphaMode::Opaque
                },
                true,
                0.75,
            ),
        );
        let receiver_pose =
            Transform::new([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., -1.]]).unwrap();
        let receiver_pose = if probe == Probe::HiddenReceiver {
            receiver_pose.with_lod_coverage(0, false)
        } else if tile.is_some() {
            receiver_pose.with_atlas_tile(AtlasTile::new(2, 1, 0).unwrap())
        } else {
            receiver_pose
        };
        let receiver = programs
            .bind_receiver(&mut graph, projection, mesh, receiver_pose, receiver)
            .unwrap()
            .unwrap();
        let depth = programs
            .draw_camera_depth(&mut graph, [1, 1], &[receiver])
            .unwrap();
        let requests = programs
            .request_pages(
                &mut graph,
                depth,
                camera,
                sun,
                bounds,
                ShadowSettings::default(),
            )
            .unwrap();
        if side != [0, 0] {
            let mut center_only = vec![0; REQUEST_BYTES];
            let index = 64 * PAGES_PER_AXIS + 64;
            center_only[index / 8] = 1 << (index % 8);
            graph
                .upload_buffer("only centre page", requests.mask, 0, &center_only)
                .unwrap();
        }
        let pages = programs.assign_pages(&mut graph, requests, None).unwrap();
        let atlas = graph.image("atlas", virtual_shadow::ATLAS_DESC).unwrap();
        let transform = if side != [0, 0] {
            let [x, y] = side.map(|v| -v as f32 * (0.02 + 0.75 / 3200.));
            Transform::new([[1., 0., 0., x], [0., 1., 0., y], [0., 0., 1., 0.]]).unwrap()
        } else if dz != 0. {
            Transform::new([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., dz]]).unwrap()
        } else if mirror {
            Transform::new([[-1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]]).unwrap()
        } else {
            Transform::IDENTITY
        };
        let mut casters = virtual_shadow::CasterBatch::new(128).unwrap();
        // The first mesh lies within a coarse clipmap but intersects no
        // requested page. The caster at argument offset 20 must still draw.
        let remote =
            Transform::new([[1., 0., 0., 12.], [0., 1., 0., 12.], [0., 0., 1., 0.]]).unwrap();
        let triangle = sashiko_renderer_pbr::mesh::Mesh {
            first_index: 3,
            index_count: 3,
            ..mesh
        };
        casters.add(&requests, triangle, remote, material).unwrap();
        let pose = match probe {
            Probe::Ordinary | Probe::HiddenReceiver => {
                transform.with_atlas_tile(tile.unwrap_or_default())
            }
            Probe::Graph => transform.with_virtual_shadow_coverage(0, false),
            Probe::Fine | Probe::Both => transform.with_virtual_shadow_coverage(128, false),
            Probe::Broad => transform.with_virtual_shadow_coverage(128, true),
        };
        casters.add(&requests, mesh, pose, material).unwrap();
        if probe == Probe::Both {
            let other = transform.with_virtual_shadow_coverage(128, true);
            casters.add(&requests, mesh, other, material).unwrap();
        }
        casters
            .draw(programs, &mut graph, &requests, &pages, atlas, false)
            .unwrap();
        let image = programs
            .resolve_visibility(&mut graph, depth, requests, &pages, atlas)
            .unwrap();
        let capture = graph.readback_image("shadow", image).unwrap();
        let plan = graph.compile().unwrap();
        let id = runtime.submit(&plan).unwrap().id();
        let mut pixel = [0u8; 8];
        runtime
            .wait_for_frame(id, Duration::from_secs(30))
            .unwrap()
            .unwrap()
            .readback_into(capture, &mut pixel)
            .unwrap();
        let visibility = u16::from_le_bytes([pixel[0], pixel[1]]);
        if matches!(probe, Probe::Fine | Probe::Broad) {
            // Each alone must cover part of the same PCF footprint.
            // Only positive, normal binary16 values below 1 are valid.
            assert!(
                (0x400..0x3c00).contains(&visibility),
                "{probe:?} {visibility:x}"
            );
            let mantissa = 1. + f32::from(visibility & 1023) / 1024.;
            split[usize::from(probe == Probe::Broad)] =
                mantissa * 2f32.powi(i32::from(visibility >> 10) - 15);
        } else {
            assert_eq!(
                visibility, expected,
                "{probe:?} {mode:?} alpha {alpha:?} back {back} double {double_sided} mirror {mirror} gutter {side:?} tile {tile:?}"
            );
        }
    }
    // Both together leave no gaps. Their separate visibilities must
    // add to one (within half precision), ruling out double ownership.
    assert!((split[0] + split[1] - 1.).abs() < 0.001, "{split:?}");
    runtime.delete(texel.key()).unwrap();
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires a Vulkan GPU"]
fn vulkan_virtual_page_requests() {
    check_requests(RuntimeConfig::Vulkan(Default::default()));
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires a D3D12 GPU"]
fn d3d12_virtual_page_requests() {
    check_requests(RuntimeConfig::D3D12(Default::default()));
}
