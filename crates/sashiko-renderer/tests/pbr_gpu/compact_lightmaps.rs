use sashiko_renderer::{
    PipelineResult,
    material::{Materials, PbrParams},
    mesh::{MeshCapacity, MeshData, Meshes},
    passes::pbr::PbrShaderAssets,
    pbr::{
        PbrVertex, Projection, SurfaceLightmapIndex, SurfaceLightmaps, SurfacePageRecord, ViewInput,
    },
    pipeline::*,
    scene::RenderObject,
    techniques::{GeometryPrograms, Technique},
    view::{CameraView, IDENTITY, ViewId},
};
use sashiko_renderer_core::{ImageFormat, graph::ImageDesc, runtime::RuntimeConfig};
use std::{path::Path, time::Duration};

const WIDTH: u32 = 48;
const HEIGHT: u32 = 24;
const VIEW: [u32; 2] = [46, 14];

fn load(record: SurfacePageRecord, bytes: Vec<u8>) -> PipelineResult<SurfaceLightmaps> {
    SurfaceLightmapIndex::new(1, vec![record], [0; 32])?.load([0], None, |_| Ok(bytes.clone()))
}

fn surface_pages() -> PipelineResult<[SurfaceLightmaps; 2]> {
    // Physical columns exercise constant dark/open, 1-, 2-, 4-bit palettes and raw 24-bit
    // tiles. Sample all six with identical RGB on the first two to isolate sky visibility.
    let mut texels = Vec::new();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let i = y * WIDTH + x;
            let word = match i {
                0 => [1., 1., 3., 2.],
                1 => [142., WIDTH as f32, 142., WIDTH as f32],
                2 => [VIEW[0] as f32, VIEW[1] as f32, 0., 0.],
                _ => {
                    let lane = (y % 8) * 8 + x % 8;
                    let pattern = match x / 8 {
                        0 => 0,
                        1 => 0xffffff,
                        2 => [0xff0000, 0x00ffff][(lane % 2) as usize],
                        3 => (lane % 4 + 1) * 0x338851,
                        4 => (lane % 16) * 0x0ce721,
                        _ => (lane * 0x125887) & 0xffffff,
                    };
                    // A bright padding texel forces scale two for the entire page;
                    // native sampling must restore the visible, low-intensity texels.
                    let rgb = if x == WIDTH - 1 && y == HEIGHT - 1 {
                        81_132.
                    } else if x < 16 {
                        1.
                    } else {
                        0.1 + x as f32 / 10.
                    };
                    [rgb, 0.5 * rgb, 0.25 * rgb, pattern as f32]
                }
            };
            texels.extend(word.into_iter().flat_map(f32::to_le_bytes));
        }
    }
    let record = SurfacePageRecord::from_texels(1, [WIDTH, HEIGHT], vec![0], &texels)?;
    let (record, bytes) = record.encode_compact(texels.clone())?;
    assert!(record.is_compact());
    let compact = load(record, bytes)?;
    let page = &compact.pages()[0];
    let aux = page.compact().unwrap().auxiliary;
    assert_eq!(u32::from_le_bytes(aux[12..16].try_into().unwrap()) >> 2, 1);
    let uncompressed = page.upload_images(false)?;
    assert!(uncompressed.auxiliary.is_none());
    let decoded = uncompressed.irradiance.1.into_owned();
    for (a, b) in texels
        .as_chunks::<16>()
        .0
        .iter()
        .zip(decoded.as_chunks::<16>().0.iter())
        .skip(3)
    {
        assert_eq!(a[12..16], b[12..16], "sky mask changed in CPU fallback");
    }
    let fallback = load(
        SurfacePageRecord::from_texels(1, page.extent(), vec![0], &decoded)?,
        decoded,
    )?;
    Ok([compact, fallback])
}

fn compare(config: RuntimeConfig, technique: Technique) -> PipelineResult<()> {
    let pages = surface_pages()?;
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 1,
    })?;
    let uv = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    let vertices: Vec<_> = uv
        .iter()
        .map(|&[u, v]| {
            PbrVertex::new(
                [2. * u - 1., 2. * v - 1., 0.5],
                [0., 0., -1.],
                [1., 0., 0., 1.],
                [u, v],
            )
        })
        .collect::<Result<_, _>>()?;
    let mesh =
        meshes.create(MeshData::pbr(&vertices, &[0, 2, 1, 0, 3, 2])?.with_lightmap_uvs(&uv)?)?;
    let mut materials = Materials::default();
    let mut white = PbrParams::color([1.; 4]);
    white.factors.double_sided = true;
    let material = materials.create_pbr(white)?;
    let objects = [RenderObject::new(mesh, material).with_lightmap(0)];
    let camera = CameraView {
        id: ViewId(0),
        extent: VIEW,
        camera: ViewInput::new(
            IDENTITY,
            [0., 0., -1.],
            [0., 0., 1.],
            [1., 2.],
            Projection::Orthographic,
        )?,
    };
    let format = config.shader_format();
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("standard-shaders");
    let programs = GeometryPrograms::import(technique, format, false, |module| {
        Ok(std::fs::read(
            directory
                .join(format.asset_directory())
                .join(format!("{module}.{}", format.extension())),
        )?)
    })?;
    let shaders = PbrShaderAssets::from_directory(format, directory);
    let group = CameraGroup::standard(
        camera,
        programs,
        StandardConfig {
            two_pass_occlusion: technique == Technique::ForwardPlus,
            ..StandardConfig::new(VIEW).with_shader_assets(shaders)
        },
    );
    let mut plan = RendererSetup::new(group).prepare(SceneAssets::new(
        &mut meshes,
        &mut materials,
        &objects,
    ))?;
    let [w, h] = VIEW;
    plan.reserve_readback("linear HDR", ImageDesc::rgba16_float(w, h))?;
    if technique == Technique::Deferred {
        plan.reserve_readback("sky visibility", ImageDesc::rgba8(w, h))?;
    }
    let swatch = ImageDesc::rgba8(1, 1);
    plan.reserve_texture("white environment", swatch)?;
    let mut renderer = plan.build(config)?;
    let (_, pool, rt) = renderer.parts_mut();
    let (ticket, white) = rt.upload_texture(pool, "white environment", swatch, &[255; 4])?;
    drop(
        rt.wait_for_frame(ticket, Duration::from_secs(10))?
            .ok_or("sky upload timeout")?,
    );
    let environment = EnvironmentMaps {
        irradiance: white.snapshot().clone(),
        reflection: white.snapshot().clone(),
        brdf_lut: white.snapshot().clone(),
        nits_per_unit: 2.,
        yaw_radians: 0.,
        max_prefilter_lod: 0,
    };
    let mut outputs = Vec::new();
    for (i, page) in pages.iter().enumerate() {
        let resident = renderer.load_surface_lighting(page, None)?;
        let descs = resident.surface_images().collect::<Vec<_>>();
        let formats: Vec<_> = descs.iter().map(|d| d.format).collect();
        if i == 0 {
            assert_eq!(
                formats,
                [ImageFormat::Bc6hRgbUfloat, ImageFormat::Rgba8Unorm]
            );
        } else {
            assert_eq!(formats, [ImageFormat::Rgba32Float]);
        }
        let bytes: u64 = descs.iter().map(|d| d.byte_len().unwrap()).sum();
        eprintln!("{technique:?} {formats:?}: {bytes} resident image bytes");
        let mut input =
            SceneInput::new(&meshes, &materials, &objects).with_baked_lighting(&resident, 0.);
        input.environment = Some(&environment);
        let mut frame = renderer.begin_frame()?;
        let bound = frame.bind_for_view(camera.id, input)?;
        let mut sky = None;
        let color = if technique == Technique::Deferred {
            frame
                .draw_view_with_gbuffer(bound, &camera, |graph, gbuffer| {
                    sky = Some(graph.readback_image("sky visibility", gbuffer.diffuse_parameters)?);
                    Ok(())
                })?
                .color
        } else {
            frame.draw_view(bound, &camera)?.color
        };
        let read = frame.graph().readback_image("linear HDR", color)?;
        let ticket = frame.submit()?;
        let mut complete = renderer
            .runtime()
            .wait_for_frame(ticket.id(), Duration::from_secs(15))?
            .ok_or("compact lightmap render timeout")?;
        let mut hdr = vec![0; (w * h * 8) as usize];
        complete.readback_into(read, &mut hdr)?;
        let mut masks = Vec::new();
        if let Some(sky) = sky {
            let mut bytes = vec![0; (w * h * 4) as usize];
            complete.readback_into(sky, &mut bytes)?;
            masks.extend(bytes.as_chunks::<4>().0.iter().map(|p| p[3] & 127));
            assert!(
                masks.contains(&0)
                    && masks.contains(&127)
                    && masks.iter().any(|v| (1..127).contains(v))
            );
        }
        let linear: Vec<_> = hdr
            .as_chunks::<8>()
            .0
            .iter()
            .map(|p| half::f16::from_le_bytes([p[0], p[1]]).to_f32())
            .collect();
        let center = (h / 2 * w) as usize;
        assert!(
            (linear[center + 3] - linear[center + 10]).abs() > 0.5,
            "dark and open sky regions must differ: {:?}",
            &linear[center..center + 16]
        );
        outputs.push((hdr, masks));
    }
    assert_eq!(
        outputs[0].1, outputs[1].1,
        "directional sky visibility changed"
    );
    let mut peak = 0.0_f32;
    for (left, right) in outputs[0]
        .0
        .as_chunks::<2>()
        .0
        .iter()
        .zip(outputs[1].0.as_chunks::<2>().0.iter())
    {
        let a = half::f16::from_le_bytes(*left).to_f32();
        let b = half::f16::from_le_bytes(*right).to_f32();
        peak = peak.max((a - b).abs());
        assert!(
            (a - b).abs() <= 0.002 * b.abs().max(1.),
            "{technique:?}: native {a}, fallback {b}"
        );
    }
    eprintln!(
        "{technique:?}: peak linear HDR difference {peak}, {} matching sky visibility samples",
        outputs[0].1.len()
    );
    drop((environment, white));
    let mut rt = renderer.into_runtime()?;
    meshes.release_gpu(&mut rt)?;
    materials.clear(&mut rt)?;
    super::runtime::check_validation(rt)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires a Vulkan GPU with native BC6H sampling"]
fn vulkan_compact_lightmaps() -> PipelineResult<()> {
    for technique in [
        Technique::Forward,
        Technique::ForwardPlus,
        Technique::Deferred,
        Technique::VisibilityBuffer,
    ] {
        compare(RuntimeConfig::Vulkan(Default::default()), technique)?;
    }
    Ok(())
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires a D3D12 GPU with native BC6H sampling"]
fn d3d12_compact_lightmaps() -> PipelineResult<()> {
    for technique in [
        Technique::Forward,
        Technique::ForwardPlus,
        Technique::Deferred,
        Technique::VisibilityBuffer,
    ] {
        compare(RuntimeConfig::D3D12(Default::default()), technique)?;
    }
    Ok(())
}
