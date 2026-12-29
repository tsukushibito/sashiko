//! Same scene, camera jitter and cuts with and without instrumentation.
//! Read actual visibility after a nearer complementary pair masks the back.
use super::*;
#[cfg(feature = "memory-profiling")]
use sashiko_renderer_core::measurement::{CountingAllocator, Snapshot};
use sashiko_renderer_pbr::{
    material::graph,
    mesh::MeshData,
    passes::{
        froxel::{FroxelPrograms, FroxelSettings},
        post::*,
        temporal,
    },
    pbr::{Bounds, PbrVertex, ShadowSettings, Sun, Transform},
    scene::{MotionId, RenderObject},
};
#[cfg(feature = "memory-profiling")]
#[global_allocator]
static ALLOCATOR: CountingAllocator<std::alloc::System> =
    CountingAllocator::new(std::alloc::System);

pub(super) fn exercise(events: &mut EventLoop<()>, backend: RuntimeConfig) -> PipelineResult<()> {
    let mut host = Host::default();
    let deadline = Instant::now() + WAIT;
    while host.0.is_none() {
        events.pump_app_events(Some(Duration::ZERO), &mut host);
        assert!(Instant::now() < deadline);
    }
    let window = host.0.as_ref().unwrap().clone();
    let mut reference = vec![];
    for (virtual_sun, plane) in [
        (false, CapturePlane::DisplayAndDepth),
        (false, CapturePlane::Quality),
        (true, CapturePlane::DisplayAndDepth),
        (true, CapturePlane::Quality),
    ] {
        if plane == CapturePlane::DisplayAndDepth {
            reference.clear();
        }
        // The preceding quality pass grows the window on its final capture.
        let extent: [u32; 2] = window.inner_size().into();
        let camera = CameraView {
            id: ViewId(0),
            extent,
            camera: ViewInput::new(
                [
                    [1., 0., 0., 0.],
                    [0., -1., 0., 0.],
                    [0., 0., 2., 1.],
                    [0., 0., -2., 0.],
                ],
                [0.; 3],
                [0., 0., 1.],
                [1., 2.],
                Projection::Perspective,
            )?,
        };
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 1,
            retired_mesh_versions: 0,
        })?;
        let mut materials = Materials::default();
        let vertices = [[-1., -1., 0.], [-1., 1., 0.], [1., -1., 0.], [1., 1., 0.]]
            .map(|p| PbrVertex::new(p, [0., 0., -1.], [1., 0., 0., 1.], [0.; 2]).unwrap());
        let mesh = meshes.create(MeshData::surface(&vertices, &[0, 1, 2, 2, 1, 3])?)?;
        let mut objects = vec![];
        for id in 0..3 {
            let mut emission = [0.; 3];
            emission[id] = 1.;
            let params = graph::Material::dielectric()
                .base_color([0.35, 0.5, 0.25])
                .emission_nits(emission)
                .with_coverage(graph::Coverage {
                    double_sided: true,
                    ..Default::default()
                });
            let mut obj =
                RenderObject::new(mesh, materials.create_pbr(params, &[])?).with_motion(MotionId {
                    instance: id as u64,
                    generation: 0,
                });
            obj.casts_shadow = id != 2;
            objects.push(obj);
        }
        let profile = PostProcessProfile::new(
            PostProcessSettings {
                auto_exposure: false,
                gtao: 0.5,
                ..Default::default()
            },
            vec![],
        )?;
        let fmt = backend.shader_format();
        let read = |name: &str| -> PipelineResult<Vec<u8>> {
            Ok(std::fs::read(
                output_assets::root()
                    .join(fmt.asset_directory())
                    .join(format!("{name}.{}", fmt.extension())),
            )?)
        };
        let temporal = temporal::TemporalPrograms::import(
            fmt,
            &read(temporal::MOTION_MODULE)?,
            &read(temporal::CLOUD_MODULE)?,
            &read(temporal::MODULE)?,
        )?
        .with_object_motion(
            fmt,
            &read("object_motion.vert")?,
            &read("object_motion.frag")?,
            objects.len(),
            &[],
        )?;
        let mut config = StandardConfig::new(extent);
        let settings = ShadowSettings {
            resolution: 64,
            distance: 2.,
            ..Default::default()
        };
        use sashiko_renderer_pbr::pbr::DirectionalShadows;
        config.shadows = if virtual_sun {
            DirectionalShadows::virtual_map(
                settings,
                sashiko_renderer_pbr::passes::virtual_shadow::VirtualShadowPrograms::import(
                    fmt, false, None, read,
                )?,
            )
        } else {
            DirectionalShadows::Cascades(settings)
        };
        let mut wc = WindowRendererConfig::new(NonZeroUsize::MIN);
        wc.capture = Some(plane);
        let mut r = WindowRenderer::new_configured(
            window.clone(),
            backend,
            camera,
            config,
            SceneAssets::new(&mut meshes, &mut materials, &objects)
                .with_pbr_shaders(output_assets::pbr(backend)?)
                .with_output_programs(output_assets::load(
                    backend,
                    sashiko_renderer_pbr::passes::output::SdrOutput::display(false),
                )?)
                .with_display_programs(display::neutral(backend)?)
                .with_temporal_programs(temporal)
                // Like the playable valley, keep fog enabled when capturing
                // opaque surfaces. Both paths use the same fog composite.
                .with_froxel_programs(FroxelPrograms::import(
                    FroxelSettings::default().with_capacity(1, 0)?,
                    fmt,
                    read,
                )?)
                .with_post_programs(PostProcessPrograms::import(&profile, fmt, read)?),
            wc,
            |_| Ok(()),
        )?;
        let light = Sun::from_lux([0.25, 0.05, 1.], [1.; 3], 12.)?;
        let bounds = Bounds::new([-4.; 3], [4.; 3])?;
        #[cfg(feature = "memory-profiling")]
        let mut steady = Snapshot::default();
        for n in 0..13 {
            for (k, o) in objects.iter_mut().enumerate() {
                let (scale, dx, z) = if k == 0 {
                    (2., 0., 1.8)
                } else {
                    (0.65, if n == 1 { 0.25 } else { 0. }, 1.35)
                };
                let mut t =
                    Transform::new([[scale, 0., 0., dx], [0., scale, 0., 0.], [0., 0., 1., z]])?;
                if k != 0 {
                    t = t.with_lod_coverage(127, k == 2);
                }
                if plane == CapturePlane::Quality {
                    t = t.with_capture_token([1, 0xabcd, 0x00ff_ffff][k])?;
                }
                o.transform = t;
            }
            if n == 3 {
                r.cut_camera(camera.camera)?;
            }
            events.pump_app_events(Some(Duration::ZERO), &mut host);
            let deadline = Instant::now() + WAIT;
            let mut accepted = false;
            #[cfg(feature = "memory-profiling")]
            let start = Snapshot::now();
            loop {
                let outcome = if !accepted {
                    r.draw_with_capture(n as u64, plane, |frame| {
                        frame.set_post_process(profile.camera([0.; 3]))?;
                        frame.draw_scene(
                            SceneInput::new(&meshes, &materials, &objects)
                                .with_sun(light)
                                .with_bounds(bounds),
                            1.,
                        )?;
                        accepted = true;
                        Ok(())
                    })?
                } else {
                    r.draw(|_| panic!("retry recorded a second scene"))?
                };
                if matches!(outcome, PresentOutcome::Presented { .. }) {
                    break;
                }
                assert!(
                    matches!(outcome, PresentOutcome::NotReady) && Instant::now() < deadline,
                    "{fmt:?} {plane:?} virtual={virtual_sun} frame={n} accepted={accepted} {outcome:?}"
                );
                events.pump_app_events(Some(Duration::ZERO), &mut host);
            }
            assert!(r.wait_idle(WAIT)?);
            if n == 12 && plane == CapturePlane::Quality {
                // Grow the slot while a retired frame is still readable.
                let next = [extent[0] + 32, extent[1] + 16];
                let _ = window.request_inner_size(PhysicalSize::<u32>::from(next));
                while <[u32; 2]>::from(window.inner_size()) != next {
                    events.pump_app_events(Some(Duration::ZERO), &mut host);
                    assert!(Instant::now() < deadline);
                }
                r.resize(
                    next,
                    SceneAssets::new(&mut meshes, &mut materials, &objects),
                )?;
            }
            let image = r.take_capture()?.expect("paired frame");
            #[cfg(feature = "memory-profiling")]
            if (6..12).contains(&n) {
                steady.accumulate(Snapshot::now().since(start));
            }
            assert_eq!((image.tag, image.extent), (n as u64, extent));
            let (size, depth) = image.scene_depth.unwrap();
            assert_eq!(size, extent);
            if plane == CapturePlane::DisplayAndDepth {
                assert!(image.quality.is_none());
                reference.push((image.bytes.to_vec(), depth.to_vec()));
                continue;
            }
            assert!(reference[n].0 == image.bytes, "color changed at {n}");
            assert!(reference[n].1 == depth, "depth changed at {n}");
            let a = image.quality.expect("QA frame");
            assert_eq!(a.history_extent, extent);
            if virtual_sun {
                let v = a.virtual_shadow.expect("virtual page readbacks");
                assert_eq!(a.shadow_extent, [4096, 4096]);
                assert_eq!(v.atlas.len(), 4096 * 4096 * 4);
                assert_eq!(v.table.len(), 32 * 1024 * 8);
                assert!(v.requests.iter().any(|b| *b != 0));
                assert!(v.owners.iter().any(|b| *b != 0));
                assert!(a.shadows.iter().all(|layer| layer.is_empty()));
                assert!(
                    a.sun
                        .as_chunks::<8>()
                        .0
                        .iter()
                        .any(|p| p[6..] == half::f16::ONE.to_le_bytes())
                );
            } else {
                assert!(a.virtual_shadow.is_none());
                assert_eq!(a.shadow_extent, [64, 64]);
                assert!(a.shadows.iter().all(|layer| layer.len() == 64 * 64 * 4));
            }
            assert_eq!(a.previous.is_none(), matches!(n, 0 | 3));
            let [w, h] = extent;
            let mut counts = [0usize; 3];
            for (i, v) in a.identity.as_chunks::<4>().0.iter().enumerate() {
                let id = u32::from_le_bytes(*v);
                let z = f32::from_le_bytes(depth[4 * i..][..4].try_into()?);
                let k = match id {
                    1 => 0,
                    0xabcd => 1,
                    0x00ff_ffff => 2,
                    _ => panic!("unknown visible ID {id} at {i}"),
                };
                assert_eq!(k == 0, z > 0.75, "token/depth mismatch at sample {i}");
                counts[k] += 1;
            }
            assert!(counts.into_iter().all(|x| x > 100), "{counts:?}");
            assert_eq!(a.motion.len(), (w * h * 8) as usize);
            let value = |data: &[u8], c: usize| {
                let k = ((w * h / 2 + w / 2) as usize * 4 + c) * 2;
                half::f16::from_le_bytes(data[k..k + 2].try_into().unwrap()).to_f32()
            };
            if n == 1 {
                assert!(value(a.motion, 0) < -10.);
            }
            if n == 0 || n == 3 {
                assert_eq!(value(a.decision, 0), 0.);
                assert_eq!((value(a.decision, 1) as u32) & 1, 1);
            } else if n >= 5 {
                assert!(value(a.decision, 0) > 0.);
            }
        }
        #[cfg(feature = "memory-profiling")]
        {
            eprintln!(
                "quality {fmt:?} {plane:?} virtual={virtual_sun} prepared draws=6 {steady:?}"
            );
            if !cfg!(feature = "development-validation") {
                assert!(steady.is_allocation_free());
            }
        }
        validation::check_validation(r.into_runtime()?)?;
    }
    Ok(())
}
