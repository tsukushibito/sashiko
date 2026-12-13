//! Small, identical transport workload for native and browser backends.
#![cfg(any(
    all(windows, feature = "d3d12", feature = "vulkan"),
    all(feature = "webgpu", target_arch = "wasm32", target_os = "unknown")
))]
use sashiko_lighting_bake::sdf::cook_ddgi_sdf;
use sashiko_renderer::{
    core::{
        capacity::ResourceClass,
        graph::{
            BufferDesc, BufferHandle, CompiledGraph, GraphCapacity, GraphPool, ImageDesc,
            PassHandle,
        },
    },
    ddgi::{
        DdgiBuffers, DdgiCamera, DdgiLighting, DdgiObservation, DdgiPlacement, DdgiTracking,
        DdgiVolume, PROBE_TEXELS, PreparedDdgi, SdfWorld,
    },
    ddgi_sdf::Triangle,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SMALL: usize = 2 * 1024 * 1024;
const LARGE: usize = 112 * 1024 * 1024;
const TRIANGLES: [Triangle; 2] = [
    [[-2., 0.81, -2.], [2., 0.81, -2.], [2., 0.81, 2.]],
    [[-2., 0.81, -2.], [2., 0.81, 2.], [-2., 0.81, 2.]],
];
struct Fixture {
    placement: DdgiPlacement,
    tracking: DdgiTracking,
    world: SdfWorld,
    materials: Vec<u8>,
    triangles: Vec<Triangle>,
    camera: [f32; 3],
    sun: Option<sashiko_renderer::pbr::Sun>,
    capacity: usize,
}
impl Fixture {
    fn new() -> Result<Self> {
        let materials = [0f32, -1., 0., 0., 0.7, 0.1, 0.1, 0.]
            .map(f32::to_le_bytes)
            .as_flattened()
            .repeat(2);
        let field = cook_ddgi_sdf(&TRIANGLES, 0.125, false)?;
        let world = SdfWorld::new(&[&field], &materials)?;
        let grid = DdgiVolume::new([-0.5; 3], [0.5; 3], [3; 3])?.with_max_ray_distance(6.)?;
        let tracking = DdgiTracking::new(grid, 27, Some((2, 27)), true)?
            .with_regional_history()
            .with_rough_reflections();
        let placement = DdgiPlacement::tracked(tracking, &TRIANGLES)?;
        Ok(Self {
            placement,
            tracking,
            world,
            materials,
            triangles: TRIANGLES.to_vec(),
            camera: [0.; 3],
            sun: None,
            capacity: SMALL,
        })
    }
    fn sponza(bytes: Vec<u8>, materials: Vec<u8>) -> Result<Self> {
        let field = sashiko_renderer::ddgi_sdf::SdfGrid::decode(bytes)?;
        let triangles: Vec<_> = field.triangles().collect();
        let world = SdfWorld::new(&[&field], &materials)?;
        let grid = DdgiVolume::new([-6., -4., -5.], [6., 4., 5.], [13, 9, 11])?
            .with_max_ray_distance(35.)?;
        let tracking = DdgiTracking::new(grid, 256, Some((3, 96)), true)?
            .with_regional_history()
            .with_rough_reflections();
        let placement = DdgiPlacement::tracked(tracking, &triangles)?;
        Ok(Self {
            placement,
            tracking,
            world,
            materials,
            triangles,
            camera: [-8.5, 2.1, -4.],
            sun: Some(sashiko_renderer::pbr::Sun::from_lux(
                [0.2, 1., 0.3],
                [1.; 3],
                10.,
            )?),
            capacity: LARGE,
        })
    }
    fn capacity(&self) -> GraphCapacity {
        GraphCapacity {
            upload_bytes: self.capacity,
            ..Default::default()
        }
    }
    fn plan(&self, gi: &mut PreparedDdgi, software: bool, updates: u32) -> Result<Run> {
        assert_eq!(self.world.triangle_count(), self.triangles.len());
        let t = self.tracking;
        let world = if software {
            self.world.bytes()
        } else {
            &self.materials
        };
        let sizes = [
            world.len() as u64,
            t.frame_bytes(),
            gi.ray_bytes(),
            t.atlas_bytes(),
            self.placement.initial_data().len() as u64,
            t.convergence_bytes(),
        ];
        let mut pool = GraphPool::new(self.capacity(), 1)?;
        let mut graph = pool.begin()?;
        let mut resources = vec![];
        let mut ids = vec![];
        for size in sizes {
            let desc = BufferDesc { size };
            ids.push(graph.buffer("probe data", desc)?);
            resources.push(ResourceClass::Buffer { desc, count: 1 });
        }
        let b = DdgiBuffers {
            world: ids[0],
            frame: ids[1],
            rays: ids[2],
            atlas: ids[3],
            placement: ids[4],
        };
        graph.upload_buffer("world", b.world, 0, world)?;
        graph.upload_buffer("placement", b.placement, 0, self.placement.initial_data())?;
        for i in [3, 5] {
            graph.upload_buffer("reset", ids[i], 0, &vec![0; sizes[i] as usize])?;
        }
        let [w, h] = t.image_extent();
        let desc = ImageDesc::rgba16_float(w, h);
        resources.push(ResourceClass::Image { desc, count: 1 });
        let image = graph.image("radiance", desc)?;
        for frame in 0..updates {
            let camera = DdgiCamera {
                previous: self.camera,
                current: self.camera,
            };
            let mut light = DdgiLighting::from_panels(
                frame,
                73,
                if frame < 2 { [0.; 3] } else { [0.25; 3] },
                &[],
            );
            if frame >= 2
                && let Some(sun) = self.sun
            {
                light.sun = sun;
            }
            gi.update_observed_camera(
                &mut graph,
                b,
                camera,
                light,
                DdgiObservation {
                    convergence: ids[5],
                    view_projection: glam::Mat4::IDENTITY.to_cols_array_2d(),
                    scene_revision: 0,
                    delta_seconds: 1. / 60.,
                },
            )?;
        }
        gi.publish(&mut graph, b, image)?;
        let reads = [
            (
                graph.readback_buffer("atlas", b.atlas, 0, sizes[3])?,
                sizes[3] as usize,
            ),
            (
                graph.readback_image("published", image)?,
                (w * h * 8) as usize,
            ),
        ];
        Ok(Run {
            placement: b.placement,
            resources,
            reads,
            graph: graph.compile()?,
        })
    }
}
struct Run {
    placement: BufferHandle,
    resources: Vec<ResourceClass>,
    reads: [(PassHandle, usize); 2],
    graph: CompiledGraph,
}

fn measure(run: &Run, mut read: impl FnMut(PassHandle, &mut [u8])) -> Vec<u8> {
    let [atlas, image] = run.reads.map(|(pass, size)| {
        let mut raw = vec![0; size];
        read(pass, &mut raw);
        raw
    });
    let all: Vec<_> = atlas
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&w| f32::from_le_bytes(w))
        .collect();
    let mut totals = [0f64; 3];
    for probe in all.as_chunks::<{ PROBE_TEXELS as usize * 4 }>().0 {
        for (i, v) in probe.as_chunks::<4>().0.iter().enumerate() {
            assert!(v.iter().all(|n| n.is_finite()));
            if i < 64 {
                totals[0] += v[0] as f64;
            } else if i < 320 {
                totals[1] += v[0] as f64;
            }
        }
    }

    for pair in image.as_chunks::<2>().0 {
        let value = half::f16::from_le_bytes(*pair).to_f32();
        assert!(value.is_finite());
        totals[2] += value as f64;
    }

    assert!(totals.iter().all(|&v| v > 0.), "{totals:?}");
    #[cfg(windows)]
    eprintln!("irradiance, distance, publication: {totals:?}");
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_test::console_log!("irradiance, distance, publication: {totals:?}");
    image
}

// Compare the actual RGBA16F publication per texel. Do not let headers,
// metadata, padding or a large depth moment hide a lighting error.
fn compare_tiles(reference: &[u8], candidate: &[u8], probes: u32) {
    assert_eq!(candidate.len(), reference.len());
    let stride = 16 + PROBE_TEXELS as usize * (probes as usize / 2);
    let radiance_start = (2 * stride).div_ceil(2048) * 2048;
    let mut energy = [0f64; 3];
    let mut error = [0f64; 3];
    for (i, (a, b)) in reference
        .as_chunks::<8>()
        .0
        .iter()
        .zip(candidate.as_chunks::<8>().0)
        .enumerate()
    {
        let component = if i >= radiance_start {
            2
        } else if i >= 2 * stride || i % stride < 16 {
            continue;
        } else {
            match (i % stride - 16) % PROBE_TEXELS as usize {
                0..64 => 0,
                64..320 => 1,
                _ => continue,
            }
        };
        let count = if component == 1 { 2 } else { 3 };
        for (x, y) in a
            .as_chunks::<2>()
            .0
            .iter()
            .zip(b.as_chunks::<2>().0)
            .take(count)
        {
            let value = half::f16::from_le_bytes(*x).to_f64();
            energy[component] += value.abs();
            error[component] += (value - half::f16::from_le_bytes(*y).to_f64()).abs();
        }
    }
    assert!(energy.iter().all(|&sum| sum > 0.), "empty reference tile");
    let ratios: [f64; 3] = std::array::from_fn(|i| error[i] / energy[i]);
    #[cfg(windows)]
    eprintln!("DDGI relative L1 (irradiance, depth, radiance): {ratios:?}");
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_test::console_log!("DDGI relative L1 (irradiance, depth, radiance): {ratios:?}");
    assert!(ratios.iter().all(|&x| x < 0.01), "{ratios:?}");
}

// Four warm-up pairs, then sixteen pairs with alternating order. Both Graphs
// include the same world upload, two dark updates, publication and readback.
// The longer Graph adds six lit updates. This is a differential estimate.
const WARMUP: usize = 4;
const MEASURED: usize = 16;
const PAIRS: usize = WARMUP + MEASURED;

fn pairs<'a>(dark: &'a Run, lit: &'a Run) -> impl Iterator<Item = [(usize, &'a Run); 2]> {
    (0..PAIRS).map(move |i| {
        let mut pair = [(0, dark), (1, lit)];
        if i % 2 == 1 {
            pair.reverse();
        }
        pair
    })
}

fn report_timing(label: &str, samples: &[[f64; 2]; PAIRS]) {
    let mut delta: [f64; MEASURED] = std::array::from_fn(|i| {
        let [dark, lit] = samples[WARMUP + i];
        (lit - dark) / 6.
    });
    delta.sort_by(f64::total_cmp);
    let mid = delta.len() / 2;
    let ms = (delta[mid - 1] + delta[mid]) * 0.5;
    #[cfg(windows)]
    eprintln!("DDGI timing {label} {ms:.3} ms/update, pairs {samples:?}");
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_test::console_log!("DDGI timing {label} {ms:.3} ms/update, pairs {samples:?}");
}

#[cfg(windows)]
mod native {
    use super::*;
    use sashiko_renderer::core::{
        d3d12::*,
        vulkan::{FrameCapacity, ValidationMode, VulkanRuntime},
    };
    use std::time::Duration;
    #[test]
    #[ignore = "requires Vulkan and D3D12 on the same physical device"]
    fn native_sdf() -> Result<()> {
        compare(false)
    }

    #[test]
    #[ignore = "requires DXR 1.1 and Vulkan ray queries on the same physical device"]
    fn native_hardware() -> Result<()> {
        compare(true)
    }

    fn benchmark(
        vk: [&Run; 2],
        dx: [&Run; 2],
        mut submit: impl FnMut(bool, &Run) -> Result<sashiko_renderer::core::GpuTiming>,
    ) -> Result<()> {
        let mut gpu = [[[0.; 2]; PAIRS]; 2];
        let mut wall = gpu;
        // Balance the API order independently of the two/eight update
        // order, so each combination occurs equally often after warm-up.
        for (i, (a, b)) in pairs(vk[0], vk[1]).zip(pairs(dx[0], dx[1])).enumerate() {
            let mut order = [(0, a), (1, b)];
            if i % 4 >= 2 {
                order.reverse();
            }
            for (api, pair) in order {
                for (index, run) in pair {
                    let start = std::time::Instant::now();
                    let timing = submit(api == 0, run)?;
                    wall[api][i][index] = start.elapsed().as_secs_f64() * 1000.;
                    let sashiko_renderer::core::GpuTiming::Available { elapsed, .. } = timing
                    else {
                        return Err("native GPU timestamp unavailable".into());
                    };
                    gpu[api][i][index] = elapsed.as_secs_f64() * 1000.;
                }
            }
        }
        for (api, label) in ["Vulkan", "D3D12"].iter().enumerate() {
            report_timing(&format!("{label} GPU"), &gpu[api]);
            report_timing(&format!("{label} wall"), &wall[api]);
        }
        Ok(())
    }

    fn compare(hardware: bool) -> Result<()> {
        let fixture = if let Some(root) = std::env::var_os("SASHIKO_DDGI_FIXTURE") {
            let root = std::path::PathBuf::from(root);
            Fixture::sponza(
                std::fs::read(root.join("scene.sdf"))?,
                std::fs::read(root.join("world.bin"))?,
            )?
        } else {
            Fixture::new()?
        };
        let cap = fixture.capacity as u64;
        let config = sashiko_renderer::core::vulkan::RuntimeConfig {
            execution_slots: 1,
            staging_bytes: cap,
            ..Default::default()
        };
        let mut vk = if hardware {
            VulkanRuntime::try_new_ray_query(config, ValidationMode::default())?
                .ok_or("Vulkan ray query unavailable")?
        } else {
            VulkanRuntime::new_with_validation(config, ValidationMode::default())?
        };
        let mut dx = D3D12Runtime::new(D3D12RuntimeConfig {
            validation: D3D12ValidationMode::default(),
            capacity: D3D12FrameCapacity {
                executions: 1,
                results: 1,
                resources: 12,
                resource_capacity: 12,
                buffers: 6,
                operations: 128,
                buffer_bytes: cap,
                upload_bytes: cap,
                readback_bytes: cap,
                scratch_bytes: SMALL as u64,
                ..Default::default()
            },
        })?;
        assert_eq!(vk.device_info().device_luid, Some(dx.device_info().luid));
        let vm = vk.validation_monitor();
        let dm = dx.validation_monitor();

        let mut gi = if hardware {
            let (scene, _) =
                sashiko_lighting_bake::build_opaque_ray_query_scene(&vk, &fixture.triangles)?;
            PreparedDdgi::new(scene, &fixture.placement, 1)?
        } else {
            PreparedDdgi::new_sdf(&fixture.world, &fixture.placement, 1)?
        };
        let mut replacement = None;
        let mut dx_gi = if hardware {
            let mesh = dx.build_ray_query_mesh(&fixture.triangles)?;
            let instance = |x| D3D12RayQueryInstance {
                mesh: &mesh,
                material_offset: 0,
                transform: [[1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.]],
            };
            let scene = dx.build_ray_query_scene(&[instance(4.)])?;
            let mut prepared = PreparedDdgi::new(scene, &fixture.placement, 1)?;
            assert!(
                prepared
                    .set_scene(&dx.build_ray_query_scene(&[D3D12RayQueryInstance {
                        material_offset: 1,
                        ..instance(0.)
                    }])?)
                    .is_err()
            );
            replacement = Some((
                dx.build_ray_query_scene(&[instance(0.)])?,
                dx.build_ray_query_scene(&[instance(-4.)])?,
            ));
            prepared
        } else {
            PreparedDdgi::new_sdf(&fixture.world, &fixture.placement, 1)?
        };
        let run = fixture.plan(&mut gi, !hardware, 8)?;
        vk.prepare_working_set(
            FrameCapacity {
                graph: fixture.capacity(),
                work_slots: 1,
                result_slots: 1,
                metadata_slots: 1,
                ..Default::default()
            },
            &run.resources,
        )?;
        vk.prepare_compute_programs(gi.programs())?;
        let mut buffers = vec![];
        let mut images = vec![];
        for entry in &run.resources {
            match *entry {
                ResourceClass::Buffer { desc, count } => buffers.push(D3D12BufferClass {
                    size: desc.size,
                    count,
                }),
                ResourceClass::Image { desc, count } => {
                    images.push(D3D12ImageClass { desc, count })
                }
            }
        }
        dx.prepare_graph_working_set(Some(&buffers), &images, &[], dx_gi.programs())?;
        // Compile the pipeline with a translated instance, then bind the
        // matching TLAS. Changing it again must not alter the captured Graph.
        if let Some((scene, _)) = &replacement {
            dx_gi.set_scene(scene)?;
        }
        let dx_run = fixture.plan(&mut dx_gi, !hardware, 8)?;
        let time = Duration::from_secs(90);
        if std::env::var_os("SASHIKO_DDGI_TIMING").is_some() {
            vk.set_profiling(true)?;
            dx.set_profiling(true)?;
            benchmark(
                [&fixture.plan(&mut gi, !hardware, 2)?, &run],
                [&fixture.plan(&mut dx_gi, !hardware, 2)?, &dx_run],
                |vulkan, sample| {
                    if vulkan {
                        let mut ticket = vk.submit(&sample.graph)?;
                        let key = ticket.export_buffer(sample.placement)?.key();
                        let done = ticket.wait(time)?.ok_or("Vulkan timeout")?;
                        vk.delete(key)?;
                        Ok(done.metrics().ok_or("Vulkan metrics")?.gpu)
                    } else {
                        let mut ticket = dx.submit(&sample.graph)?;
                        let key = ticket.export_buffer(sample.placement)?.key();
                        let done = ticket.wait(time)?.ok_or("D3D12 timeout")?;
                        dx.delete(key)?;
                        Ok(done.metrics().ok_or("D3D12 metrics")?.gpu)
                    }
                },
            )?;
        }
        if let Some((_, scene)) = replacement {
            dx_gi.set_scene(&scene)?;
        }
        drop(dx_gi);
        let a = {
            let mut ticket = vk.submit(&run.graph)?;
            let mut done = ticket.wait(time)?.ok_or("Vulkan timeout")?;
            measure(&run, |p, out| done.readback_into(p, out).unwrap())
        };
        let b = {
            let mut ticket = dx.submit(&dx_run.graph)?;
            let mut done = ticket.wait(time)?.ok_or("D3D12 timeout")?;
            measure(&dx_run, |p, out| done.readback_into(p, out).unwrap())
        };
        drop((gi, run, vk, dx_run));
        dx.shutdown()?;
        assert!(vm.report().is_clean(), "{:?}", vm.report());
        assert!(dm.snapshot().is_clean(), "{:?}", dm.snapshot());
        compare_tiles(&a, &b, fixture.tracking.probes());
        if !hardware && let Some(path) = std::env::var_os("SASHIKO_DDGI_REFERENCE") {
            std::fs::write(path, a)?;
        }
        Ok(())
    }
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::*;
    use sashiko_renderer::core::{
        capacity::WorkingSet,
        runtime::{Runtime, RuntimeLimits, WebGpuConfig},
        webgpu::CanvasTarget,
    };
    use wasm_bindgen::prelude::*;
    use wasm_bindgen_test::*;
    wasm_bindgen_test_configure!(run_in_browser);
    #[wasm_bindgen(inline_js = "
export function timing(){return !!globalThis.ddgiTiming;}
export function now(){return performance.now();}
export function canvas(){return document.createElement('canvas');}
const data={};
export async function load(){
  if (globalThis.ddgiFixture) {
    for (const name of ['scene.sdf','world.bin','published.bin']){
      let response=await fetch('/ddgi/'+name);
      if(!response.ok) throw Error(name);
      data[name]=new Uint8Array(await response.arrayBuffer());
    }
  }
}
export function asset(name){return data[name]||new Uint8Array();}
")]
    extern "C" {
        fn timing() -> bool;
        fn now() -> f64;
        fn canvas() -> web_sys::HtmlCanvasElement;
        async fn load();
        fn asset(name: &str) -> Vec<u8>;
    }
    #[wasm_bindgen_test]
    async fn browser_sdf() {
        load().await;
        let bytes = asset("scene.sdf");
        let bytes_from_fixture = !bytes.is_empty();
        let fixture = if !bytes_from_fixture {
            Fixture::new().unwrap()
        } else {
            Fixture::sponza(bytes, asset("world.bin")).unwrap()
        };
        let cap = fixture.capacity as u64;
        let mut gi = PreparedDdgi::new_sdf(&fixture.world, &fixture.placement, 1).unwrap();
        let run = fixture.plan(&mut gi, true, 8).unwrap();
        let target = CanvasTarget::attach(
            canvas(),
            Default::default(),
            Default::default(),
            Default::default(),
        )
        .await
        .unwrap();
        let mut rt = Runtime::from_webgpu_device(
            target.device(),
            target.queue(),
            WebGpuConfig {
                upload_bytes: cap,
                readback_bytes: cap,
            },
            RuntimeLimits {
                graph: fixture.capacity(),
                frames: 1,
                results: 1,
                ..Default::default()
            },
            WorkingSet {
                resources: &run.resources,
                compute: gi.programs(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        if timing() {
            let dark = fixture.plan(&mut gi, true, 2).unwrap();
            let mut wall = [[0.; 2]; PAIRS];
            for (ms, pair) in wall.iter_mut().zip(pairs(&dark, &run)) {
                for (index, sample) in pair {
                    let start = now();
                    // DDGI exports persistent placement. This measurement
                    // starts fresh on each submit and must return its slot.
                    let ticket = rt.submit(&sample.graph).unwrap();
                    let key = ticket.export_buffer(sample.placement).unwrap().key();
                    drop(rt.wait_for_webgpu_frame(ticket.id()).await.unwrap());
                    rt.delete(key).unwrap();
                    ms[index] = now() - start;
                }
            }
            report_timing("WebGPU wall", &wall);
        }
        let id = rt.submit(&run.graph).unwrap().id();
        let mut result = rt.wait_for_webgpu_frame(id).await.unwrap();
        let image = measure(&run, |p, out| result.readback_into(p, out).unwrap());
        if bytes_from_fixture {
            compare_tiles(&asset("published.bin"), &image, fixture.tracking.probes());
        } else {
            // The small fixture fits all reflection tiles into the last
            // ten rows. Neither the headers nor empty padding can pass.
            let [w, h] = fixture.tracking.image_extent();
            let first = ((h - 10) * w * 8) as usize;
            assert!(
                image[first..]
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .any(|p| half::f16::from_le_bytes([p[0], p[1]]).to_f32() > 0.)
            );
        }
        target.check_device().unwrap();
    }
}
