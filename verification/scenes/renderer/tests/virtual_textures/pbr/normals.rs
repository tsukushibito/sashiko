//! BC5 requires explicit XY decoding to reconstruct Z. DirectX maps also flip Y.
use super::*;
use sashiko_renderer_pbr::material::{MaterialTexture, NormalEncoding};

struct Normals(PageLayout);
impl PageProducer for Normals {
    fn layout(&self) -> PageLayout {
        self.0
    }
    fn produce(&self, key: PageKey, bytes: &mut [u8]) -> io::Result<()> {
        for block in bytes.as_chunks_mut::<16>().0 {
            block.fill(0);
            block[0] = 128;
            block[8] = if key.mip == 0 { 191 } else { 64 };
        }
        Ok(())
    }
}

fn check(mut config: RuntimeConfig) -> PipelineResult<()> {
    let format = config.shader_format();
    let layout = PageLayout::image(VIEW, PageFormat::Image(ImageBlobFormat::Bc5), [true; 2])?;
    let budget = 1 << 20;
    let mut plan = VirtualPlan::new(
        TexturePolicy {
            default: Residency::Virtual,
            resident_bytes: budget,
            transfer_bytes: budget,
            ..Default::default()
        },
        4,
    );
    let choice = plan.select("bump", 5, || Ok(Arc::new(Normals(layout))))?;
    let TextureChoice::Virtual(id) = choice else {
        unreachable!()
    };
    let fixed = ImageDesc::rgba8(1, 1);
    let mut prep = Preparation::new(NonZeroUsize::new(2).unwrap());
    plan.prepare(&mut prep)?;
    prep.reserve_image(fixed, 2)?;
    config.fit_preparation(&prep, budget, budget)?;
    let mut rt = Runtime::new(
        config,
        prep.runtime_limits(Default::default())?,
        prep.working_set(),
    )?;
    let mut pool = GraphPool::new(prep.graph_capacity(Default::default())?, 2)?;
    let mut stream = plan.load(&mut rt, &mut pool, TIMEOUT)?.unwrap();
    assert!(
        choice
            .bind(MaterialSlot::Orm, Some(&stream), 0, |_| unreachable!())
            .is_err()
    );
    let normal = choice.bind(MaterialSlot::Normal, Some(&stream), 0, |_| unreachable!())?;
    let (mut meshes, mesh, camera) = quad()?;
    let mut materials = Materials::default();
    let xyz = ir::Material::dielectric().normal(ir::texture("normal"));
    assert!(
        materials
            .create_pbr(xyz, &[("normal", normal.clone())])
            .is_err()
    );
    let mut owners = Vec::new();
    let mut objects = Vec::new();
    // References are conventional, uncompressed XY maps of opposing slopes.
    for (i, encoding) in [
        NormalEncoding::Xy,
        NormalEncoding::Xy,
        NormalEncoding::Xy,
        NormalEncoding::XyDirectX,
    ]
    .into_iter()
    .enumerate()
    {
        let params = ir::Material::dielectric()
            .normal(ir::NormalMap {
                encoding,
                ..ir::texture("normal").into()
            })
            .with_coverage(ir::Coverage {
                double_sided: true,
                ..Default::default()
            });
        let map = if i < 2 {
            let texel = [128, if i == 0 { 64 } else { 191 }, 0, 255];
            let (frame, image) = rt.upload_texture(&mut pool, "normal", fixed, &texel)?;
            rt.wait_for_frame(frame, TIMEOUT)?.ok_or("normal timeout")?;
            let map = MaterialTexture::from(image.snapshot().clone());
            owners.push(image);
            map
        } else {
            normal.clone()
        };
        objects.push(RenderObject::new(
            mesh,
            materials.create_pbr(params, &[("normal", map)])?,
        ));
    }
    let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../crates/sashiko-renderer-pbr/standard-shaders");
    let shaders = procedural::load(format, directory)?;
    let mut setup = RendererSetup::standard(camera, shaders).prepare(SceneAssets::new(
        &mut meshes,
        &mut materials,
        &objects,
    ))?;
    setup.reserve_readback("HDR", ImageDesc::rgba16_float(SIDE, SIDE))?;
    for desc in [fixed, fixed, stream.snapshot(id)?.desc()] {
        setup.reserve_texture("normal", desc)?;
    }
    setup.prepare_runtime(&mut rt)?;
    let mut renderer = setup.begin_with_runtime(rt)?.wait()?;
    let sun = Sun::from_rgb_lux([0., 0.6, -0.8], [3.; 3])?;
    let sample = |renderer: &mut SceneRenderer, i: usize| -> PipelineResult<Vec<f32>> {
        let input = SceneInput::new(&meshes, &materials, &objects[i..=i]).with_sun(sun);
        let mut frame = renderer.begin_frame()?;
        let bound = frame.bind_for_view(camera.id, input)?;
        let view = frame.draw_view(bound, &camera)?;
        let read = frame.graph().readback_image("HDR", view.color)?;
        let ticket = frame.submit()?;
        let mut hdr = vec![0; (SIDE * SIDE * 8) as usize];
        renderer
            .runtime()
            .wait_for_frame(ticket.id(), TIMEOUT)?
            .ok_or("HDR timeout")?
            .readback_into(read, &mut hdr)?;
        Ok(hdr
            .as_chunks::<8>()
            .0
            .iter()
            .map(|p| exr::prelude::f16::from_le_bytes([p[0], p[1]]).to_f32())
            .collect())
    };
    let reference = [sample(&mut renderer, 0)?, sample(&mut renderer, 1)?];
    assert!((reference[0][0] - reference[1][0]).abs() > 0.1);
    for stage in 0..2 {
        if stage == 1 {
            stream.begin_requests();
            for p in layout.pages().filter(|p| p.mip == 0) {
                stream.prefetch(id, p, 1)?;
            }
            assert_eq!(stream.dispatch()?, 4);
            settle(&mut stream, renderer.runtime(), &mut pool, budget)?;
        }
        for flip in 0..2 {
            let actual = sample(&mut renderer, 2 + flip)?;
            for (index, (&a, &b)) in actual.iter().zip(&reference[stage ^ flip]).enumerate() {
                assert!(
                    (a - b).abs() < 0.003,
                    "BC5 stage {stage}, flip {flip}, pixel {index}: {a} vs {b}"
                );
            }
        }
    }
    let mut rt = renderer.into_runtime()?;
    meshes.release_gpu(&mut rt)?;
    materials.clear(&mut rt)?;
    drop((owners, stream));
    validation::check_validation(rt)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan"]
fn vulkan_bc5() -> PipelineResult<()> {
    check(RuntimeConfig::Vulkan(Default::default()))
}
#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12"]
fn d3d12_bc5() -> PipelineResult<()> {
    check(RuntimeConfig::D3D12(Default::default()))
}
