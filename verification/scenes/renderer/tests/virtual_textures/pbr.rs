use sashiko_renderer_pbr::scene::ObjectLighting;
#[path = "../../../../../crates/sashiko-renderer-pbr/examples/support/procedural.rs"]
mod procedural;
use super::*;
use sashiko_asset::{
    ImageBlobFormat, MaterialSlot,
    vt::{PageFormat, Residency},
};
use sashiko_asset_renderer::vt::{LightmapTiles, TextureChoice};
use sashiko_renderer_pbr::{
    PipelineResult,
    core::graph::ImageDesc,
    material::{Materials, graph as ir},
    mesh::{MeshCapacity, MeshData, Meshes},
    pbr::{PbrVertex, Projection, Sun, SurfaceLightmapIndex, SurfacePageRecord, ViewInput},
    pipeline::*,
    scene::RenderObject,
    techniques::{GeometryPrograms, Technique},
    view::{CameraView, IDENTITY, ViewId},
};
use std::path::Path;

#[path = "pbr/normals.rs"]
mod normals;

const SIDE: u32 = 240;
const VIEW: [u32; 2] = [SIDE; 2];

struct Swatch(PageLayout);
impl PageProducer for Swatch {
    fn layout(&self) -> PageLayout {
        self.0
    }
    fn produce(&self, page: PageKey, bytes: &mut [u8]) -> io::Result<()> {
        let (edge, stride) = self.0.format().block();
        if edge == 4 {
            // Solid BC1 or BC3 blocks, authored in 565. Keep block-aligned
            // gutters around the quadrant transitions as a real cook would.
            for (i, block) in bytes.chunks_exact_mut(stride).enumerate() {
                let x = i % 32 + page.xy[0] as usize * 30;
                let y = i / 32 + page.xy[1] as usize * 30;
                let mut color = 0x07e0u16;
                if page.mip == 0 && x < 31 {
                    color |= 0xf800;
                }
                if page.mip == 0 && y >= 31 {
                    color |= 31;
                }
                block.fill(0);
                if stride == 16 {
                    block[0] = 255;
                }
                block[stride - 8..stride - 6].copy_from_slice(&color.to_le_bytes());
            }
            return Ok(());
        }
        self.0.compose(page, bytes, |[x, y], pixel| {
            let r = if page.mip > 0 {
                0
            } else if x < 1. {
                255
            } else {
                128
            };
            let b = if page.mip > 0 || y < 1. { 0 } else { 255 };
            pixel.copy_from_slice(&[r, 255, b, 255]);
        })
    }
}

// The green channel changes at every texel. Its 2x2 average is 0.5.
// Red and blue come from virtual sRGB albedo, green from virtual UV2.
fn lighting(dark: bool) -> PipelineResult<LightmapTiles> {
    let stride = SIDE + 2;
    let origin = (stride + 1) as f32;
    let mut floats = vec![
        [2., 1., 5., 2.],
        [origin, stride as f32, origin, stride as f32],
        [SIDE as f32, SIDE as f32, 0., 0.],
    ];
    floats.extend_from_within(1..);
    for y in 0..stride + 1 {
        for x in 0..stride {
            let g = f32::from(((x ^ y) & 1) as u8);
            floats.push(if dark {
                [0.; 4]
            } else {
                [1., g, 1., if g == 1. { 16777215. } else { 0. }]
            });
        }
    }
    floats.resize((stride * (stride + 2)) as usize, [0.; 4]);
    let bytes: Vec<_> = floats
        .into_iter()
        .flatten()
        .flat_map(f32::to_le_bytes)
        .collect();
    let record = SurfacePageRecord::from_texels(1, [stride, stride + 2], vec![10, 11], &bytes)?;
    let pages = SurfaceLightmapIndex::new(1, vec![record], [0; 32])?
        .load([0], None, |_| Ok(bytes.clone()))?;
    let page = &pages.pages()[0];
    assert!(LightmapTiles::new(page, 0).is_err());
    assert!(LightmapTiles::new(page, 3).is_err());
    Ok(LightmapTiles::new(page, 1)?)
}

fn quad() -> PipelineResult<(Meshes, sashiko_renderer_pbr::mesh::MeshHandle, CameraView)> {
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
    let mesh = meshes
        .create(MeshData::surface(&vertices, &[0, 2, 1, 0, 3, 2])?.with_lightmap_uvs(&uv)?)?;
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
    Ok((meshes, mesh, camera))
}

fn compare(
    mut config: RuntimeConfig,
    technique: Technique,
    encoding: ImageBlobFormat,
) -> PipelineResult<()> {
    let format = config.shader_format();
    let layout = PageLayout::image(VIEW, PageFormat::Image(encoding), [false; 2])?;
    let budget = 2 << 20;
    let mut plan = VirtualPlan::new(
        TexturePolicy {
            default: Residency::Mip,
            overrides: [
                ("wall".into(), Residency::Virtual),
                ("orm".into(), Residency::Resident),
            ]
            .into(),
            resident_bytes: budget,
            transfer_bytes: budget,
        },
        8,
    );
    let color = plan.select("wall", 5, || Ok(Arc::new(Swatch(layout))))?;
    let TextureChoice::Virtual(wall) = color else {
        unreachable!()
    };
    let normal = plan.select("normal", 0, || unreachable!())?;
    let orm = plan.select("orm", 0, || unreachable!())?;
    let light = lighting(false)?;
    let flags = light.flags();
    // The second directory is non-zero. An incorrectly selected root or
    // an eviction through the wrong chart yields black pixels.
    let charts = plan.register_lightmaps(&[Arc::new(lighting(true)?), Arc::new(light)], 6)?;
    let (dark, baked) = (charts[0], charts[1]);
    assert_eq!(plan.images().count(), 2);
    let mut prep = Preparation::new(NonZeroUsize::new(2).unwrap());
    plan.prepare(&mut prep)?;
    let mut detail = ImageDesc::rgba8(2, 2);
    detail.mip_levels = 2;
    let fixed = ImageDesc::rgba8(1, 1);
    prep.reserve_image(fixed, 1)?;
    prep.reserve_image(detail, 1)?;
    config.fit_preparation(&prep, 4 << 20, 1 << 20)?;
    let mut rt = Runtime::new(
        config,
        prep.runtime_limits(Default::default())?,
        prep.working_set(),
    )?;
    let mut pool = GraphPool::new(prep.graph_capacity(Default::default())?, 2)?;
    let mut stream = plan.load(&mut rt, &mut pool, TIMEOUT)?.unwrap();
    let mut surfaces = ResidentBakedLighting::virtual_surfaces();
    stream.bind_lightmap(&mut surfaces, baked, &[10, 11], flags)?;
    stream.bind_lightmap(&mut surfaces, dark, &[12], flags)?;
    assert_eq!(stream.snapshot(baked)?.key(), stream.snapshot(dark)?.key());
    assert!(
        stream
            .bind_lightmap(&mut surfaces, baked, &[10], flags)
            .is_err()
    );
    assert_eq!(surfaces.surface_images().count(), 1);

    let (mut meshes, mesh, camera) = quad()?;
    let mut materials = Materials::default();
    let base = color.bind(
        MaterialSlot::BaseColor,
        Some(&stream),
        1,
        |_| unreachable!(),
    )?;
    let mut owners = Vec::new();
    let mut conventional = |mode: TextureChoice, slot, desc: ImageDesc, texel: &[u8], level| {
        mode.bind(slot, None, 1, |first| {
            assert_eq!(first, level);
            let (id, image) = rt.upload_texture_mips(
                &mut pool,
                "map",
                desc,
                None,
                first..desc.mip_levels,
                texel,
            )?;
            rt.wait_for_frame(id, TIMEOUT)?.ok_or("map timeout")?;
            let token = image.snapshot().clone();
            owners.push(image);
            Ok(token)
        })
    };
    let normal = conventional(
        normal,
        MaterialSlot::Normal,
        detail,
        &[128, 128, 255, 255],
        1,
    )?;
    let orm = conventional(orm, MaterialSlot::Orm, fixed, &[255; 4], 0)?;
    let packed = ir::texture("orm");
    let mut surface = ir::Material::dielectric()
        .base_color(ir::texture("base"))
        .normal(ir::texture("normal"))
        .roughness(packed.clone().channel(ir::Channel::G));
    surface.ao = packed.channel(ir::Channel::R);
    let params = surface.with_coverage(ir::Coverage {
        double_sided: true,
        ..Default::default()
    });
    let material =
        materials.create_pbr(params, &[("base", base), ("normal", normal), ("orm", orm)])?;
    let objects = [RenderObject::new(mesh, material).with_lightmap(11)];
    let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../crates/sashiko-renderer-pbr/standard-shaders");
    let programs = GeometryPrograms::import(technique, format, false, |module| {
        Ok(std::fs::read(
            directory
                .join(format.asset_directory())
                .join(format!("{module}.{}", format.extension())),
        )?)
    })?;
    #[cfg(feature = "scene-stream-metrics")]
    let mut feedback = {
        use sashiko_renderer_pbr::passes::vt::{FeedbackProgram, FeedbackRaster};
        let program = FeedbackProgram::import(format, |name| -> PipelineResult<_> {
            Ok(std::fs::read(
                directory
                    .join(format.asset_directory())
                    .join(format!("{name}.{}", format.extension())),
            )?)
        })?;
        FeedbackRaster::new(program, VIEW, 8, 1)?
    };
    let shaders = procedural::load(format, directory)?;
    let group = CameraGroup::standard(
        camera,
        programs,
        StandardConfig::new(VIEW).with_shader_assets(shaders),
    );
    let mut setup = RendererSetup::new(group).prepare(SceneAssets::new(
        &mut meshes,
        &mut materials,
        &objects,
    ))?;
    setup.reserve_readback("linear HDR", ImageDesc::rgba16_float(SIDE, SIDE))?;
    for desc in [
        detail,
        fixed,
        stream.snapshot(wall)?.desc(),
        stream.snapshot(baked)?.desc(),
    ] {
        setup.reserve_texture("map", desc)?;
    }
    #[cfg(feature = "scene-stream-metrics")]
    {
        feedback.prepare(setup.preparation_mut())?;
        setup.reserve_readback("feedback", feedback.readback_desc())?;
    }
    setup.prepare_runtime(&mut rt)?;
    let mut renderer = setup.begin_with_runtime(rt)?.wait()?;
    for stage in 0..=4u16 {
        let lit_rows = match stage {
            3 => 0,
            4 => 2,
            n => n,
        };
        if stage > 0 {
            stream.begin_requests();
            if stage <= 2 {
                for id in [wall, baked] {
                    for x in 0..2 {
                        stream.prefetch(id, PageKey::leaf([x, u32::from(stage - 1)]), 1)?;
                    }
                }
            } else {
                let id = if stage == 3 { dark } else { baked };
                for y in 0..2 {
                    for x in 0..2 {
                        stream.prefetch(id, PageKey::leaf([x, y]), 1)?;
                    }
                }
            }
            assert_eq!(stream.dispatch()?, 4);
            settle(&mut stream, renderer.runtime(), &mut pool, budget)?;
        }
        let input =
            SceneInput::new(&meshes, &materials, &objects).with_baked_lighting(&surfaces, 0.);
        let mut frame = renderer.begin_frame()?;
        #[cfg(feature = "scene-stream-metrics")]
        let requests = {
            use sashiko_renderer_pbr::{passes::vt::FeedbackDraw, pbr::Transform};
            let mut draw = FeedbackDraw::new(
                meshes.import(frame.graph(), mesh)?,
                Transform::IDENTITY,
                stream.target(baked)?,
            );
            draw.uv = Some(meshes.import_lightmap_uvs(frame.graph(), mesh)?);
            feedback
                .record(frame.graph(), camera.camera, &[draw])?
                .unwrap()
        };
        let bound = frame.bind_for_view(camera.id, input)?;
        let result = frame.draw_view(bound, &camera)?;
        let read = frame.graph().readback_image("linear HDR", result.color)?;
        let ticket = frame.submit()?;
        let mut hdr = vec![0; (SIDE * SIDE * 8) as usize];
        let mut done = renderer
            .runtime()
            .wait_for_frame(ticket.id(), TIMEOUT)?
            .ok_or("HDR timeout")?;
        done.readback_into(read, &mut hdr)?;
        #[cfg(feature = "scene-stream-metrics")]
        {
            use sashiko_asset_renderer::vt::DebugView::*;
            assert_eq!(feedback.read(&mut done, requests)?.count(), 900);
            assert_eq!(feedback.readback_bytes(), 900 * 8);
            let mut rgba = vec![0; 900 * 4];
            for mode in [RequestedMip, SuppliedMip, Fallback, Residency] {
                let result = stream.inspect(feedback.pixels(), Some((mode, &mut rgba)))?;
                assert_eq!(result.requested, 900);
                assert_eq!(result.exact_ratio(), Some(f64::from(lit_rows) * 0.5));
                assert_eq!(result.root_fallback, 900 - result.exact);
                assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
            }
            let usage = stream.usage();
            assert_eq!(usage.resident, 3 + 4 * usize::from(stage.min(2)));
            assert_eq!(usage.slots, 11);
            assert!(usage.resident_bytes <= usage.resident_limit);
            assert_eq!(usage.transfer_limit, budget);
            assert!(stream.inspect(&[0; 3], None).is_err());
            assert!(stream.inspect(&[255; 8], None).is_err());
        }
        let mut peak = 0f32;
        for (i, pixel) in hdr.as_chunks::<8>().0.iter().enumerate() {
            let x = i as u32 % SIDE;
            let y = i as u32 / SIDE;
            let detailed = y / 120 < u32::from(stage);
            let expected = if detailed {
                [
                    if x < 120 {
                        1.
                    } else if encoding == ImageBlobFormat::Rgba8Srgb {
                        0.21586
                    } else {
                        0.
                    },
                    if y / 120 < u32::from(lit_rows) {
                        ((x ^ y) & 1) as f32
                    } else {
                        0.5
                    },
                    if y < 120 { 0. } else { 1. },
                ]
            } else {
                [0., 0.5, 0.]
            };
            let actual: [f32; 3] = std::array::from_fn(|c| {
                exr::prelude::f16::from_le_bytes([pixel[2 * c], pixel[2 * c + 1]]).to_f32()
                    * std::f32::consts::PI
            });
            for c in 0..3 {
                let d = (actual[c] - expected[c]).abs();
                assert!(
                    d < 0.01,
                    "{technique:?} {encoding:?} stage {stage} ({x},{y}) {actual:?} vs {expected:?}"
                );
                peak = peak.max(d);
            }
        }
        eprintln!(
            "{technique:?} {encoding:?} stage {stage} peak {peak} for {} pixels",
            SIDE * SIDE
        );
    }
    let mut rt = renderer.into_runtime()?;
    meshes.release_gpu(&mut rt)?;
    materials.clear(&mut rt)?;
    drop((owners, surfaces, stream));
    validation::check_validation(rt)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan"]
fn vulkan_pbr() -> PipelineResult<()> {
    for (technique, encoding) in [
        (Technique::ForwardPlus, ImageBlobFormat::Rgba8Srgb),
        (Technique::ForwardPlus, ImageBlobFormat::Bc1Srgb),
        (Technique::ForwardPlus, ImageBlobFormat::Bc3Srgb),
    ] {
        compare(
            RuntimeConfig::Vulkan(Default::default()),
            technique,
            encoding,
        )?;
    }
    Ok(())
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12"]
fn d3d12_pbr() -> PipelineResult<()> {
    for (technique, encoding) in [
        (Technique::ForwardPlus, ImageBlobFormat::Rgba8Srgb),
        (Technique::ForwardPlus, ImageBlobFormat::Bc1Srgb),
        (Technique::ForwardPlus, ImageBlobFormat::Bc3Srgb),
    ] {
        compare(
            RuntimeConfig::D3D12(Default::default()),
            technique,
            encoding,
        )?;
    }
    Ok(())
}
