use super::*;

// Each rectangular receiver face has a known area and an independent ray/plane
// intersection. Its stratified samples are independent of the placement bins.
#[derive(Clone, Copy)]
struct Face {
    axis: usize,
    plane: f32,
    sign: f32,
    uv: [[f32; 2]; 2],
}
impl Face {
    fn point(self, a: f32, b: f32) -> [f32; 3] {
        let mut p = [0.; 3];
        p[self.axis] = self.plane;
        for (k, t) in [a, b].into_iter().enumerate() {
            let [lo, hi] = self.uv[k];
            p[(self.axis + 1 + k) % 3] = lo + t * (hi - lo);
        }
        p
    }
    fn blocks(self, from: [f32; 3], to: [f32; 3]) -> bool {
        let t = (self.plane - from[self.axis]) / (to[self.axis] - from[self.axis]);
        if !(0.0001..0.9999).contains(&t) {
            return false;
        }
        self.uv.iter().enumerate().all(|(k, &[lo, hi])| {
            let i = (self.axis + 1 + k) % 3;
            (lo..=hi).contains(&(from[i] + t * (to[i] - from[i])))
        })
    }
    fn add(self, triangles: &mut Vec<Triangle>, world: &mut Vec<u8>) {
        let points = [
            self.point(0., 0.),
            self.point(1., 0.),
            self.point(1., 1.),
            self.point(0., 1.),
        ];
        for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
            let tri = if self.sign > 0. { [a, b, c] } else { [a, c, b] };
            triangles.push(tri.map(|i| points[i]));
            let mut normal = [0f32; 4];
            normal[self.axis] = self.sign;
            world.extend(
                normal
                    .into_iter()
                    .chain([0.7, 0.7, 0.7, 0.])
                    .flat_map(f32::to_le_bytes),
            );
        }
    }
    fn uncovered_area(self, atlas: &[u8], blockers: &[Face]) -> f64 {
        let mut missed = 0;
        let inset = 0.04;
        for y in 0..24 {
            for x in 0..24 {
                let p = self.point((x as f32 + 0.37) / 24., (y as f32 + 0.63) / 24.);
                let mut q = p;
                q[self.axis] += self.sign * inset;
                let cell = q.map(|v| ((v + 0.96) / 0.48).floor().clamp(0., 3.) as usize);
                let covered = (0..8).any(|corner| {
                    let logical: [usize; 3] =
                        std::array::from_fn(|i| cell[i] + ((corner >> i) & 1));
                    let slot = logical[0] + 5 * (logical[1] + 5 * logical[2]);
                    let start = 16 * (slot * 321 + 320);
                    let f = |i| {
                        f32::from_le_bytes(
                            atlas[start + 4 * i..start + 4 * i + 4].try_into().unwrap(),
                        )
                    };
                    let pos = std::array::from_fn(|i| -0.96 + 0.48 * logical[i] as f32 + f(i));
                    f(3) > 0.
                        && self.sign * (pos[self.axis] - p[self.axis]) > 0.0001
                        && !blockers.iter().any(|b| b.blocks(p, pos))
                });
                missed += usize::from(!covered);
            }
        }
        f64::from((self.uv[0][1] - self.uv[0][0]) * (self.uv[1][1] - self.uv[1][0])) * missed as f64
            / 576.
    }
}

#[test]
#[ignore = "requires Vulkan ray queries and effective Core/SyncVal"]
fn receiver_coverage_and_local_invalidation() -> Result<()> {
    let wall = Face {
        axis: 0,
        plane: -0.01,
        sign: -1.,
        uv: [[-0.9, 0.9], [-0.9, 0.9]],
    };
    let corridor = Face {
        plane: 0.31,
        ..wall
    };
    let lower = Face {
        axis: 1,
        plane: -0.32,
        sign: 1.,
        uv: [[-0.9, 0.9], [-0.9, 0.9]],
    };
    let sheet = Face {
        axis: 2,
        plane: 0.41,
        sign: 1.,
        uv: [[-0.85, -0.3], [-0.8, 0.15]],
    };
    let faces = [
        wall,
        Face {
            plane: 0.01,
            sign: 1.,
            ..wall
        },
        corridor,
        Face {
            plane: 0.33,
            sign: 1.,
            ..wall
        },
        lower,
        Face {
            plane: 0.27,
            ..lower
        },
        Face {
            plane: 0.25,
            sign: -1.,
            ..lower
        },
        sheet,
    ];
    let mut triangles = Vec::new();
    let mut world = Vec::new();
    for face in faces {
        face.add(&mut triangles, &mut world);
    }
    let built = sashiko_lighting::prepare_opaque_ray_query_scene(
        &triangles,
        Default::default(),
        ValidationMode::Required,
    )?;
    let mut rt = built.runtime;
    let monitor = rt.validation_monitor();
    let grid = DdgiVolume::new([-1.; 3], [1.; 3], [5; 3])?;
    let config = DdgiTracking::new(grid, grid.probe_count(), None, true)?;
    let placement = DdgiPlacement::tracked(config, &triangles)?;
    let mut ddgi = PreparedDdgi::new(built.scene, &placement, 1)?;
    let cap = GraphCapacity {
        upload_bytes: config.atlas_bytes() as usize
            + world.len()
            + placement.initial_data().len()
            + 8192,
        ..Default::default()
    };
    rt.prepare_working_set(
        FrameCapacity {
            graph: cap,
            ..Default::default()
        },
        &[],
    )?;
    rt.prepare_compute_programs(ddgi.programs())?;
    let sizes = [
        world.len() as u64,
        config.frame_bytes(),
        config.ray_bytes(),
        config.atlas_bytes(),
        placement.initial_data().len() as u64,
    ];
    let buffers = sizes
        .map(|size| rt.create_buffer("coverage", BufferDesc { size }))
        .into_iter()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut pool = GraphPool::new(cap, 6)?;
    let mut atlas = vec![0u8; sizes[3] as usize];
    let mut placement_state = vec![0u8; 32 * 125];
    let mut total_queries = [0u64; 6];
    let mut total_moves = [0u64; 6];
    let mut timings: [Vec<f64>; 6] = std::array::from_fn(|_| Vec::new());
    rt.set_profiling(true)?;
    let camera = |n: u32| {
        if (144..168).contains(&n) {
            [3., 0., 0.]
        } else {
            [0.; 3]
        }
    };
    for frame in 0u32..240 {
        let phase = match frame {
            0..48 => 0,
            48..80 => 1,
            80..112 => 2,
            112..144 => 3,
            144..192 => 4,
            _ => 5,
        };
        let moved = (80..112).contains(&frame);
        let door = Face {
            axis: 2,
            plane: if moved { 0.04 } else { -0.84 },
            sign: 1.,
            uv: [[-0.25, 0.25], [-0.8, 0.8]],
        };
        let panel = DdgiPanel::new(
            [0., 0., door.plane],
            [0.25, 0., 0.],
            [0., 0.8, 0.],
            if frame < 48 { [1.; 3] } else { [0.; 3] },
        )?;
        let refs = buffers
            .iter()
            .map(|b| rt.refresh_buffer(b.key()))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut g = pool.begin()?;
        let mut load = |i: usize| g.import_buffer("coverage", &refs[i]);
        let b = DdgiBuffers {
            world: load(0)?,
            frame: load(1)?,
            rays: load(2)?,
            atlas: load(3)?,
            placement: load(4)?,
        };
        if frame == 0 {
            g.upload_buffer("world", b.world, 0, &world)?;
            g.export_buffer(b.world)?;
            g.upload_buffer("blank", b.atlas, 0, &atlas)?;
            g.upload_buffer("placement", b.placement, 0, placement.initial_data())?;
        }
        ddgi.update_camera(
            &mut g,
            b,
            DdgiCamera {
                current: camera(frame),
                previous: camera(frame.saturating_sub(1)),
            },
            DdgiLighting {
                sun: sashiko_renderer_pbr::pbr::Sun::OFF,
                lights: &[],
                frame,
                seed: 73,
                sky: DdgiSky::Ambient([0.; 3]),
                panels: &[panel],
            },
        )?;
        g.export_buffer(b.atlas)?;
        let mut submission = rt.submit(&g.compile()?)?;
        let done = submission.wait(WAIT)?.ok_or("update timeout")?;
        let GpuTiming::Available { elapsed, .. } = done.metrics().ok_or("no update metrics")?.gpu
        else {
            return Err("no GPU timing".into());
        };
        timings[phase].push(elapsed.as_secs_f64() * 1000.);
        let mut g = pool.begin()?;
        let a = g.import_buffer("coverage atlas", &rt.refresh_buffer(buffers[3].key())?)?;
        let p = g.import_buffer("coverage state", &rt.refresh_buffer(buffers[4].key())?)?;
        let read = g.readback_buffer(
            "placement records",
            p,
            28 * 16,
            placement_state.len() as u64,
        )?;
        let image = g.readback_buffer("coverage atlas", a, 0, sizes[3])?;
        let mut capture = rt.submit(&g.compile()?)?;
        let mut done = capture.wait(WAIT)?.ok_or("observation timeout")?;
        done.readback_into(read, &mut placement_state)?;
        done.readback_into(image, &mut atlas)?;
        for row in placement_state.as_chunks::<32>().0 {
            total_queries[phase] += u64::from(u32::from_le_bytes(row[28..32].try_into()?));
            total_moves[phase] += u64::from(u32::from_le_bytes(row[12..16].try_into()?) & 1);
        }
        if matches!(frame, 47 | 79 | 111 | 143 | 239) {
            let blockers: Vec<_> = faces.into_iter().chain([door]).collect();
            let area = faces.map(|face| face.uncovered_area(&atlas, &blockers));
            eprintln!("frame {frame} uncovered square metres per face {area:?}");
            for probe in atlas.as_chunks::<{ 321 * 16 }>().0 {
                let offset = &probe[320 * 16..320 * 16 + 12];
                let radius2: f32 = offset
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|&v| (f32::from_le_bytes(v) / 0.48).powi(2))
                    .sum();
                assert!(radius2 <= 0.45 * 0.45);
            }
        }
    }
    for (phase, times) in timings.iter_mut().enumerate() {
        times.sort_by(f64::total_cmp);
        eprintln!(
            "phase {phase} moves={} extra_queries={} GPU ms p50/p95 {:.4}/{:.4}",
            total_moves[phase],
            total_queries[phase],
            times[times.len() / 2],
            times[times.len() * 95 / 100]
        );
    }
    assert_eq!(
        (total_moves[1], total_queries[1]),
        (0, 0),
        "intensity-only edit"
    );
    assert_eq!(
        (total_moves[5], total_queries[5]),
        (0, 0),
        "settled after scrolling"
    );
    if total_queries[0] > 0 {
        assert!(total_queries[2] > 0 && total_queries[3] > 0);
    }
    drop(ddgi);
    drop(rt);
    let report = monitor.report();
    assert!(
        report.is_clean()
            && report.core_validation == Some(true)
            && report.synchronization_validation == Some(true),
        "{report:?}"
    );
    Ok(())
}
