#![cfg(feature = "vulkan")]
use glam::Vec3;
use sashiko_lighting_bake::sdf::cook_ddgi_sdf;
use sashiko_renderer::{
    core::{
        graph::{BufferDesc, GraphCapacity, GraphPool},
        vulkan::{FrameCapacity, ValidationMode, VulkanRuntime},
    },
    ddgi::{
        DdgiBuffers, DdgiLighting, DdgiPlacement, DdgiVolume, FRAME_BYTES, PreparedDdgi, SdfPose,
        SdfWorld,
    },
    ddgi_sdf::Triangle,
    pbr::Sun,
};
use std::{error::Error, time::Duration};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
fn quad(at: Vec3, u: Vec3, v: Vec3) -> [Triangle; 2] {
    let corners = [at - u - v, at + u - v, at + u + v, at - u + v].map(|x| x.to_array());
    [[0, 1, 2], [0, 2, 3]].map(|i| i.map(|j| corners[j]))
}
fn word(b: &[u8], i: usize) -> f32 {
    f32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap())
}

// Independent double-precision reference. No grid, ray queries or
// conservative voxel boundary tolerances enter this intersection test.
fn compare_cpu(raw: &[u8], atlas: &[u8], triangles: &[Triangle]) {
    use glam::DVec3;
    for (i, r) in raw.as_chunks::<32>().0.iter().enumerate() {
        let probe = i / 256;
        let off = (321 * probe + 320) * 4;
        let p = DVec3::from_array(std::array::from_fn(|axis| {
            let base = if probe & (1 << axis) == 0 {
                -0.45f32
            } else {
                0.45
            };
            f64::from(base + word(atlas, off + axis))
        }));
        let d = DVec3::from_array(std::array::from_fn(|j| f64::from(word(r, j))));
        let mut expected = if i % 256 < 32 { 1e27 } else { 6. };
        let mut limit = 6.;
        for tri in triangles {
            let [a, b, c] = tri.map(|v| DVec3::from(v.map(f64::from)));
            let e = b - a;
            let f = c - a;
            let normal = e.cross(f);
            let denom = d.dot(normal);
            if denom.abs() < 1e-12 {
                continue;
            }
            let t = (a - p).dot(normal) / denom;
            let q = p + d * t - a;
            let u = q.cross(f).dot(normal) / normal.length_squared();
            let v = e.cross(q).dot(normal) / normal.length_squared();
            if t >= 0.0002 && t < limit && u >= 0. && v >= 0. && u + v <= 1. {
                limit = t;
                expected = t * if denom > 0. { -0.2 } else { 1. };
            }
        }
        let actual = f64::from(word(r, 3));
        assert!(
            (expected - actual).abs() < 1e-4 * expected.abs().max(1.),
            "ray {i} {p} {d} CPU {expected} GPU {actual}"
        );
    }
}

fn run(soft: bool) -> Result<Vec<Vec<u8>>> {
    // A floor, two 1 mm thick sheets with a narrow opening, and a moving
    // red horizontal shutter. The opening is narrower than the voxel.
    let mut geometry = quad(-Vec3::Y * 1.2, Vec3::Z * 2., Vec3::X * 2.).to_vec();
    for z in [-1.001, -1.] {
        for x in [-1.03, 1.03] {
            geometry.extend(quad(Vec3::new(x, 0., z), Vec3::X, Vec3::Y * 1.5));
        }
    }
    let door = quad(Vec3::Y * 1.05, Vec3::X * 0.46, Vec3::Z * 0.68);
    let mut materials = Vec::new();
    for (i, tri) in geometry.iter().chain(&door).enumerate() {
        let [a, b, c] = tri.map(Vec3::from);
        let n = (b - a).cross(c - a).normalize();
        let g = if i >= geometry.len() { 0.01 } else { 0.7 };
        materials.extend(
            [n.x, n.y, n.z, 0., 0.7, g, g, 0.]
                .into_iter()
                .flat_map(f32::to_le_bytes),
        );
    }
    let grid = DdgiVolume::new([-0.5; 3], [0.5; 3], [2; 3])?.with_max_ray_distance(6.)?;
    let mut triangles = geometry.clone();
    triangles.extend(door);
    let placement = DdgiPlacement::fixed(grid, &triangles)?;
    let mut rt = if soft {
        VulkanRuntime::new_with_validation(Default::default(), ValidationMode::Required)?
    } else {
        VulkanRuntime::try_new_ray_query(Default::default(), ValidationMode::Required)?
            .ok_or("no HWRT")?
    };
    assert_eq!(rt.ray_query_enabled(), !soft);
    let monitor = rt.validation_monitor();
    let world = if soft {
        Some(SdfWorld::new(
            &[
                &cook_ddgi_sdf(&geometry, 0.125, false)?,
                &cook_ddgi_sdf(&door, 0.125, false)?,
            ],
            &materials,
        )?)
    } else {
        None
    };
    let data = world.as_ref().map_or(materials.as_slice(), SdfWorld::bytes);
    let sizes = [
        data.len() as u64,
        FRAME_BYTES,
        grid.ray_bytes(),
        grid.atlas_bytes(),
        placement.initial_data().len() as u64,
        2048,
        2048,
    ];
    let cap = GraphCapacity {
        upload_bytes: sizes.iter().sum::<u64>() as usize + 4096,
        ..Default::default()
    };
    rt.prepare_working_set(
        FrameCapacity {
            graph: cap,
            ..Default::default()
        },
        &[],
    )?;
    let buffers = sizes
        .into_iter()
        .map(|size| rt.create_buffer("DDGI", BufferDesc { size }))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut pool = GraphPool::new(cap, 4)?;
    let mut results = vec![];
    for (step, translation) in [Some(0.), Some(1.25), None, Some(0.)]
        .into_iter()
        .enumerate()
    {
        // Reinsert the shutter vertically. The hardware reference receives
        // fresh world vertices and normals; the SDF receives only a pose.
        let rotated = step == 3;
        let rotation = if rotated {
            glam::Mat3::from_cols(-Vec3::Y, Vec3::X, Vec3::Z)
        } else {
            glam::Mat3::IDENTITY
        };
        let moved = door.map(|t| {
            t.map(|p| (rotation * Vec3::from(p) + translation.unwrap_or(100.) * Vec3::X).to_array())
        });
        let mut shape = geometry.clone();
        shape.extend(moved);
        let ddgi = if let Some(w) = &world {
            PreparedDdgi::new_sdf(w, &placement, 1)?
        } else {
            let (scene, _) = sashiko_lighting_bake::build_opaque_ray_query_scene(&rt, &shape)?;
            PreparedDdgi::new(scene, &placement, 1)?
        };
        assert!(
            ddgi.programs()
                .iter()
                .all(|p| rt.supports_compute_layout(p))
        );
        if soft {
            assert!(ddgi.programs().iter().all(|p| !p.uses_ray_query()));
        }
        rt.prepare_compute_programs(ddgi.programs())?;
        let mut g = pool.begin()?;
        let ids = buffers
            .iter()
            .map(|k| Ok(g.import_buffer("test", &rt.refresh_buffer(k.key())?)?))
            .collect::<Result<Vec<_>>>()?;
        if step == 0 {
            g.upload_buffer("geometry", ids[0], 0, data)?;
        }
        if let Some(w) = &world {
            let pose = translation.map(|x| SdfPose {
                translation: [x, 0., 0.],
                axes: rotation.to_cols_array_2d(),
            });
            g.upload_buffer(
                "door",
                ids[0],
                w.pose_offset(1).unwrap(),
                &SdfPose::encode(pose)?,
            )?;
        } else if rotated {
            for index in geometry.len()..shape.len() {
                let normal = rotation * -Vec3::Y;
                g.upload_buffer(
                    "normal",
                    ids[0],
                    32 * index as u64,
                    normal.to_array().map(f32::to_le_bytes).as_flattened(),
                )?;
            }
        }
        g.export_buffer(ids[0])?;
        g.upload_buffer("reset", ids[3], 0, &vec![0; grid.atlas_bytes() as usize])?;
        g.upload_buffer("place", ids[4], 0, placement.initial_data())?;
        let receivers: Vec<u8> = (0..64)
            .flat_map(|i| [if i < 32 { 0f32 } else { 1.25 }, 0., 0., 0., 0., 1., 0., 0.])
            .flat_map(f32::to_le_bytes)
            .collect();
        g.upload_buffer("points", ids[5], 0, &receivers)?;
        let b = DdgiBuffers {
            world: ids[0],
            frame: ids[1],
            rays: ids[2],
            atlas: ids[3],
            placement: ids[4],
        };
        let lighting = DdgiLighting {
            frame: 0,
            seed: 73,
            sky: [0.1; 3],
            sun: Sun::from_lux([0., 1., 0.], [1.; 3], std::f32::consts::PI)?,
            lights: &[],
            panels: &[],
        };
        ddgi.update(&mut g, b, lighting)?;
        ddgi.sample(&mut g, b, ids[5], ids[6])?;
        let sample = g.readback_buffer("samples", ids[6], 0, 2048)?;
        let rays = g.readback_buffer("rays", ids[2], 0, grid.ray_bytes())?;
        let history = g.readback_buffer("history", ids[3], 0, grid.atlas_bytes())?;
        let mut ticket = rt.submit(&g.compile()?)?;
        let mut done = ticket.wait(Duration::from_secs(60))?.ok_or("timeout")?;
        let mut samples = [0; 2048];
        done.readback_into(sample, &mut samples)?;
        for i in [0, 32] {
            let blocked = (step == 0 && i == 0) || (step == 1 && i == 32);
            let direct = word(&samples, i * 8 + 4);
            assert!(
                (direct - if blocked { 0.1 } else { 1.1 }).abs() < 1e-4,
                "{soft} {step} {i} {direct}"
            );
        }
        let mut raw = vec![0; grid.ray_bytes() as usize];
        done.readback_into(rays, &mut raw)?;
        let mut atlas = vec![0; grid.atlas_bytes() as usize];
        done.readback_into(history, &mut atlas)?;
        if translation.is_none() {
            shape.truncate(geometry.len());
        }
        compare_cpu(&raw, &atlas, &shape);
        raw.extend(atlas);
        results.push(raw);
    }
    drop(pool);
    drop(buffers);
    drop(rt);
    let r = monitor.report();
    assert!(
        r.is_clean()
            && r.core_validation == Some(true)
            && r.synchronization_validation == Some(true),
        "{r:?}"
    );
    Ok(results)
}

#[test]
#[ignore = "requires non-RT Vulkan compute and Core/SyncVal"]
fn shutter_moves_and_disappears_without_ray_queries() -> Result<()> {
    run(true)?;
    Ok(())
}
#[test]
#[ignore = "requires Vulkan ray query for the independent reference and Core/SyncVal"]
fn same_directions_visibility_radiance_and_integration() -> Result<()> {
    let hw = run(false)?;
    let sw = run(true)?;
    for (a, b) in hw.iter().zip(&sw) {
        assert_eq!(a.len(), b.len());
        for i in 0..a.len() / 4 {
            let (x, y) = (word(a, i), word(b, i));
            assert!(
                (x - y).abs() <= 0.0001 * x.abs().max(1.),
                "word {i}, ray {}: HW {x}, SDF {y}",
                i / 8
            );
        }
    }
    Ok(())
}
