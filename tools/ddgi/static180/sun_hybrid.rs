use sashiko_renderer::ddgi;
pub use sashiko_renderer::{core, pbr};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
use sashiko_renderer::core::GpuTiming;
use sashiko_renderer::{
    core::{
        capacity::{GraphRequirements, WorkingSet},
        graph::ImageDesc,
        runtime::{Runtime, VulkanConfig},
    },
    passes::pbr::PbrShaderAssets,
    pbr::DdgiView,
    pipeline::*,
    techniques::{GeometryPrograms, Technique},
};
const VIEW: [u32; 2] = [576, 444];
const PROBES: usize = 34 * 16 * 22;
fn main() -> Result<()> {
    use crate::ddgi::{
        DdgiBuffers, DdgiCamera, DdgiLighting, DdgiPlacement, DdgiTracking, DdgiVolume,
        PreparedDdgi,
    };
    use sashiko_asset::scene::DisplayScene;
    use sashiko_renderer::core::{runtime::RuntimeConfig, vulkan::ValidationMode};
    use std::{fs, path::Path, time::Duration};

    use std::io::{Read, Write};
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 5 {
        return Err("expected fixture, seed, initial state or -, and checkpoint output".into());
    }
    let seed: u32 = args[2].parse()?;
    let initial = Path::new(&args[3]);
    let checkpoint = Path::new(&args[4]);
    let pose = "gallery";
    let out = Path::new(&args[1]);
    let bytes = fs::read(out.join("tri.bin"))?;
    if bytes.is_empty() || !bytes.len().is_multiple_of(36) {
        return Err("invalid triangle file".into());
    }
    let triangles: Vec<[[f32; 3]; 3]> = bytes
        .as_chunks::<36>()
        .0
        .iter()
        .map(|r| {
            std::array::from_fn(|i| {
                std::array::from_fn(|j| {
                    let k = 12 * i + 4 * j;
                    f32::from_le_bytes(r[k..k + 4].try_into().unwrap())
                })
            })
        })
        .collect();
    let world = fs::read(out.join("world.bin"))?;
    let grid = DdgiVolume::new(
        [-16.5949367, -2.5949367, -10.5949367],
        [16.5949367, 12.5949367, 10.5949367],
        [34, 16, 22],
    )?
    .with_max_ray_distance(35.)?;

    let tracking = DdgiTracking::new(grid, PROBES as u32, None, true)?;
    let mut display = DisplayScene::open(&out.join("scene"), pose, VIEW, None)?;
    let view = display.camera;
    let mut cfg = RuntimeConfig::Vulkan(VulkanConfig {
        validation: if std::env::var_os("STATIC180_VALIDATE").is_some() {
            ValidationMode::Required
        } else {
            ValidationMode::Disabled
        },
        ..Default::default()
    });
    let format = cfg.shader_format();
    let dir = Path::new("crates/sashiko-renderer/standard-shaders").to_path_buf();

    let prog = GeometryPrograms::import(Technique::Forward, format, true, |m| {
        Ok(fs::read(
            dir.join(format.asset_directory())
                .join(format!("{m}.{}", format.extension())),
        )?)
    })?;

    let config = display
        .config()
        .with_shader_assets(PbrShaderAssets::from_directory(format, dir));
    let group = CameraGroup::standard(view, prog, config);
    let mut setup = RendererSetup::new(group);
    setup.frames_in_flight = 6.try_into()?;
    let mut plan = setup.prepare(display.assets())?;
    use core::graph::BufferDesc as Desc;
    let placement = DdgiPlacement::tracked(tracking, &triangles)?;

    let sizes = [
        world.len() as u64,
        tracking.frame_bytes(),
        tracking.ray_bytes(),
        tracking.atlas_bytes(),
        placement.initial_data().len() as u64,
    ];
    let [w, h] = tracking.image_extent();
    let image = ImageDesc::rgba16_float(w, h);
    let hdr = ImageDesc::rgba16_float(VIEW[0], VIEW[1]);
    plan.reserve_readback("audit hdr", hdr)?;
    let prep = plan.preparation_mut();
    for &size in &sizes {
        prep.reserve_buffer(Desc { size }, 1)?;
    }
    prep.reserve_transient_image("publish GI", image)?;
    prep.add_graph_requirements(GraphRequirements {
        resources: 24,
        passes: 48,
        accesses: 180,
        initial_ranges: 32,
        bindings: 40,
        name_bytes: 3000,
        upload_bytes: sizes.iter().sum::<u64>() as usize,
        ..Default::default()
    })?;
    plan.fit_backend(&mut cfg)?;
    let RuntimeConfig::Vulkan(mut settings) = cfg;
    settings.max_shader_bindings += 16;
    let capacity = sizes.iter().sum::<u64>() + hdr.byte_len().unwrap();
    settings.staging_bytes = settings.staging_bytes.max(capacity);
    let limits = plan.runtime_limits(Default::default())?;
    let mut rt = Runtime::try_new_vulkan_ray_query(settings, limits, WorkingSet::default())?
        .ok_or("no ray query")?;
    let vk = rt.as_vulkan().unwrap();
    let monitor = vk.validation_monitor();
    let (scene, _) = sashiko_lighting::build_opaque_ray_query_scene(vk, &triangles)?;

    let mut ddgi = PreparedDdgi::new(scene, &placement, 1)?;
    for (name, program) in ddgi.update_programs().chain([ddgi.publication_program()]) {
        plan.preparation_mut().reserve_dispatch(name, program)?;
    }
    plan.prepare_runtime(&mut rt)?;
    let mut renderer = plan.begin_with_runtime(rt)?.wait()?;
    let keys = sizes
        .iter()
        .map(|&size| {
            renderer
                .runtime()
                .register_buffer("experiment", Desc { size })
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    display.upload_materials(&mut renderer)?;
    renderer.prepare_assets(display.assets())?;
    let mut init: Vec<Vec<u8>> = sizes.iter().map(|&n| vec![0; n as usize]).collect();
    init[0] = world;
    init[4].copy_from_slice(placement.initial_data());

    let saved = [1, 3, 4];
    if initial != Path::new("-") {
        for i in saved {
            let data = fs::read(initial.join(format!("state-{i}")))?;
            if data.len() != init[i].len() {
                return Err("checkpoint length mismatch".into());
            }
            init[i] = data;
        }
    }
    let imports = keys
        .iter()
        .map(|&key| renderer.runtime().refresh_buffer(key))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut initial = renderer.begin_frame()?;
    for (buffer, data) in imports.iter().zip(&init) {
        let g = initial.graph();
        let id = g.import_buffer("initial", buffer)?;
        g.upload_buffer("initialize", id, 0, data)?;
        g.export_buffer(id)?;
    }
    let ticket = initial.submit()?;
    renderer
        .runtime()
        .wait_for_frame(ticket.id(), Duration::from_secs(60))?
        .ok_or("setup timeout")?;
    drop(ticket);
    drop(init);

    renderer.runtime().set_profiling(true)?;
    let mut input_stream = std::io::stdin().lock();
    let mut output = std::io::BufWriter::new(std::io::stdout().lock());
    let mut quotas = vec![0; PROBES];
    loop {
        let mut header = [0; 8];
        if input_stream.read(&mut header[..1])? == 0 {
            break;
        }
        input_stream.read_exact(&mut header[1..])?;
        let index = u32::from_le_bytes(header[..4].try_into()?);
        let flags = u32::from_le_bytes(header[4..].try_into()?);
        input_stream.read_exact(&mut quotas)?;
        if quotas.iter().any(|&n| n > 224) {
            return Err("quota exceeds ray stride".into());
        }
        ddgi.set_experiment_counts(&quotas);
        let imports = keys
            .iter()
            .map(|&key| renderer.runtime().refresh_buffer(key))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut frame = renderer.begin_frame()?;
        let g = frame.graph();
        let ids = imports
            .iter()
            .map(|b| g.import_buffer("bench", b))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let b = DdgiBuffers {
            world: ids[0],
            frame: ids[1],
            rays: ids[2],
            atlas: ids[3],
            placement: ids[4],
        };

        let mut input = display.input();
        if flags & 1 != 0 {
            input.sun = pbr::Sun::OFF;
        }
        if flags & 8 != 0 {
            let tap = ((flags >> 4) as f32).to_le_bytes();
            g.upload_buffer("select receiver tap", ids[3], 12, &tap)?;
        } else {
            let camera = DdgiCamera {
                previous: [0., 5., 0.],
                current: [0., 5., 0.],
            };
            ddgi.update_camera(
                g,
                b,
                camera,
                DdgiLighting::from_lights(index, seed, [0.; 3], input.sun, input.lights.as_slice()),
            )?;
        }
        for i in [1, 3, 4] {
            g.export_buffer(ids[i])?;
        }
        let published = g.image("publish GI", image)?;
        let field = ddgi.publish(g, b, published)?;
        let mode = if flags & 8 != 0 {
            DdgiView::Shaded
        } else {
            DdgiView::Indirect
        };
        let bound = frame.bind_for_view(view.id, input.with_ddgi(field, mode))?;
        let color = frame.draw_view(bound, &view)?.color;
        let g = frame.graph();
        let frame_read = if flags & 2 != 0 {
            Some(g.readback_image("audit hdr", color)?)
        } else {
            g.export_frame_image(color)?;
            None
        };
        let bytes = (8 * 4 * PROBES) as u64;
        let counts = g.readback_buffer("per probe counts", ids[4], sizes[4] - bytes, bytes)?;
        let mut saves = Vec::new();
        if flags & 4 != 0 {
            for i in saved {
                saves.push((i, g.readback_buffer("checkpoint", ids[i], 0, sizes[i])?));
            }
        }
        let ticket = frame.submit()?;
        let mut done = renderer
            .runtime()
            .wait_for_frame(ticket.id(), Duration::from_secs(60))?
            .ok_or("GPU timeout")?;
        let Some(GpuTiming::Available { elapsed, .. }) = done.metrics().map(|m| m.gpu) else {
            return Err("no timestamp".into());
        };
        for (i, token) in saves {
            let mut data = vec![0; sizes[i] as usize];
            done.readback_into(token, &mut data)?;
            fs::write(checkpoint.join(format!("state-{i}")), data)?;
        }
        output.write_all(&index.to_le_bytes())?;
        output.write_all(&elapsed.as_secs_f64().to_le_bytes())?;
        let mut data = vec![0; bytes as usize];
        done.readback_into(counts, &mut data)?;
        output.write_all(&data)?;
        if let Some(token) = frame_read {
            data.resize(hdr.byte_len().unwrap() as usize, 0);
            done.readback_into(token, &mut data)?;
            output.write_all(&data)?;
        }
        output.flush()?;
    }
    let mut rt = renderer.into_runtime()?;
    display.release(&mut rt)?;
    if !monitor.report().is_clean() {
        return Err(format!("{:?}", monitor.report()).into());
    }
    Ok(())
}
