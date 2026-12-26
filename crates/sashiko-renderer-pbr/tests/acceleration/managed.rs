//! Regressions for an AS shared by consumers at different cadences.
use super::*;

impl Fixture {
    fn bind(&mut self, g: &mut Graph) -> Result<DdgiFrame<'_>> {
        self.surfaces.bind(
            g,
            &mut self.manager,
            &mut self.gi,
            &self.rt.refresh_buffer(self.key)?,
            &self.surface,
            self.meshes.streams(),
        )
    }
    fn record(&mut self) -> Result<Graph> {
        let mut g = self.pool.begin()?;
        let view = self
            .manager
            .record(&mut g, self.meshes.streams(), [0.; 3])?
            .unwrap();
        self.query.set_ray_query_scene(&view.binding())?;
        Ok(g)
    }
    fn submit(&mut self, mut g: Graph) -> Result<(FrameCompletion, f32)> {
        let hit = trace(&mut g, &self.query)?;
        self.query.clear_ray_query_scene();
        let receipt = self.rt.submit(&g.compile()?)?;
        self.manager.accept(&receipt)?;
        let mut end = self
            .rt
            .wait_for_frame(receipt.id(), TIMEOUT)?
            .ok_or("managed DDGI timeout")?;
        self.manager.retire(&mut end)?;
        let mut result = [0; 16];
        end.readback_into(hit, &mut result)?;
        Ok((end, f32::from_le_bytes(result[..4].try_into()?)))
    }

    fn cancel_after_binding(&mut self) -> Result<()> {
        let mut p = Placement::new(self.high, 0);
        p.transform[2][3] = 1.;
        self.manager.scene.update(self.id, p)?;
        let previous = self.manager.revision();
        self.query.clear_ray_query_scene();
        assert!(self.query.uses_ray_query());
        assert!(trace(&mut self.pool.begin()?, &self.query).is_err());
        // Keep an explicit lease to distinguish a live user from the discarded plan.
        let pin = {
            let mut g = self.pool.begin()?;
            let view = self
                .manager
                .record(&mut g, self.meshes.streams(), [0.; 3])?
                .unwrap();
            let bound = self.bind(&mut g)?;
            assert!(!bound.refreshed && !bound.resets_history());
            drop(bound);
            self.manager.cancel();
            view
        };
        {
            let mut g = self.pool.begin()?;
            let error = self
                .manager
                .record(&mut g, self.meshes.streams(), [0.; 3])
                .err()
                .unwrap();
            let limit = error.capacity().unwrap();
            assert_eq!(limit.kind, GraphCapacityKind::TlasSlots);
            assert_eq!(limit.limit, 2);
        }
        drop(pin);
        assert_eq!(self.manager.revision(), previous);
        let mut retry = self.record()?;
        drop(self.bind(&mut retry)?);
        assert_eq!(self.submit(retry)?.1, 9.);
        Ok(())
    }

    fn missed_material(&mut self) -> Result<()> {
        self.surface[0][16..20].copy_from_slice(&0.9f32.to_le_bytes());
        self.manager.scene.invalidate();
        let g = self.record()?;
        self.submit(g)?; // The AS advanced while DDGI was off.
        {
            let mut g = self.pool.begin()?;
            self.manager
                .record(&mut g, self.meshes.streams(), [0.; 3])?;
            let bound = self.bind(&mut g)?;
            assert!(bound.refreshed && bound.resets_history());
            drop(bound);
            self.manager.cancel();
        }
        let mut g = self.record()?;
        let bound = self.bind(&mut g)?;
        assert!(bound.refreshed && bound.resets_history());
        let check = g.readback_buffer("catch-up material", bound.world(), 0, 32)?;
        drop(bound);
        let (mut end, _) = self.submit(g)?;
        let mut row = [0; 32];
        end.readback_into(check, &mut row)?;
        assert_eq!(row, self.surface[0]);
        Ok(())
    }

    fn lighting(
        &mut self,
        g: &mut Graph,
        frame: u32,
        refresh: bool,
        reset: bool,
    ) -> Result<DdgiBuffers> {
        let placement = g.import_buffer("placement", &self.rt.refresh_buffer(self.placement)?)?;
        let atlas = g.import_buffer("atlas", &self.rt.refresh_buffer(self.atlas)?)?;
        let [frame_size, ray_size] = [self.sizes[6], self.sizes[7]];
        let mut bound = self.bind(g)?;
        assert_eq!(bound.refreshed, refresh);
        assert_eq!(bound.resets_history(), reset);
        let buffers = DdgiBuffers {
            world: bound.world(),
            placement,
            atlas,
            frame: g.buffer("snapshot", BufferDesc { size: frame_size })?,
            rays: g.buffer("rays", BufferDesc { size: ray_size })?,
        };
        bound.update_camera(
            g,
            buffers,
            CAMERA,
            DdgiLighting::from_panels(frame, 123, DdgiSky::Ambient([1.; 3]), &[]),
            None,
        )?;
        g.export_buffer(atlas)?;
        Ok(buffers)
    }
    fn moving_probe_schedule(&mut self) -> Result<()> {
        let mut seen = [false; 8];
        let mut snapshot = vec![0; self.sizes[6] as usize];
        for frame in 1..=8 {
            let mut p = Placement::new(self.high, 0);
            p.transform[2][3] = frame as f32 * 0.1;
            self.manager.scene.update(self.id, p)?;
            let mut g = self.record()?;
            let buffers = self.lighting(&mut g, frame, false, frame == 1)?;
            let check = g.readback_buffer("schedule", buffers.frame, 0, self.sizes[6])?;
            let (mut end, _) = self.submit(g)?;
            end.readback_into(check, &mut snapshot)?;
            // The material table caught up without a lighting update. Only
            // the first lighting frame must reset. Motion preserves history.
            let expected = if frame == 1 { 0 } else { frame };
            assert_eq!(snapshot[..4], expected.to_le_bytes());
            for &word in snapshot[FRAME_BYTES as usize + 8 * 4..].as_chunks::<4>().0 {
                seen[u32::from_le_bytes(word) as usize] = true;
            }
        }
        assert!(seen.into_iter().all(|v| v));
        Ok(())
    }

    fn continuous_poses(&mut self) -> Result<()> {
        let other = self.meshes.create_pose(self.animated.mesh)?;
        self.manager.scene.unregister(self.low)?;
        let second = self.manager.scene.register(
            &self.meshes,
            Geometry {
                pose: Some(other),
                ..self.animated
            },
        )?;
        self.manager
            .scene
            .update(self.id, Placement::new(self.skinned, 4096))?;
        let mut far = Placement::new(second, 4097);
        far.transform[0][3] = 100.;
        self.manager.scene.add(far)?;
        let initial = self.manager.revision();
        for step in 1..=8u64 {
            #[cfg(all(feature = "memory-profiling", not(feature = "development-validation")))]
            let before = Snapshot::now();
            // The near pose is captured on odd frames. On even frames the
            // latest raster pose has a different Z and a tilted normal.
            let tilt = if step % 2 == 0 { 1. } else { 0. };
            for pose in [self.animated.pose.unwrap(), other] {
                self.meshes.set_joint_transforms(
                    pose,
                    &[Transform::new([
                        [1., 0., 0., 0.],
                        [0., 1., 0., 0.],
                        [tilt, 0., 1., step as f32],
                    ])?],
                )?;
            }
            let mut g = self.record()?;
            let buffers = self.lighting(&mut g, step as u32 + 8, step % 2 == 0, step == 2)?;
            let check = g.readback_buffer("latched normals", buffers.world, 4096 * 32, 64)?;
            let (mut end, t) = self.submit(g)?;
            let stats = self.manager.stats();
            assert_eq!(stats.blas_builds + stats.refits, 1);
            assert_eq!(stats.deferred, step as usize % 2);
            assert_eq!(self.manager.revision(), initial + step / 2);
            if step >= 2 {
                assert_eq!(t, 10. - (step / 2 * 2 - 1) as f32);
                let mut rows = [0; 64];
                end.readback_into(check, &mut rows)?;
                let x = |i| f32::from_le_bytes(rows[i..i + 4].try_into().unwrap());
                assert_eq!([x(0), x(4), x(8)], [0., 0., 1.]);
                assert!((x(32) + std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
            }
            drop(end);
            #[cfg(all(feature = "memory-profiling", not(feature = "development-validation")))]
            if step > 4 {
                check_allocations(before);
            }
        }
        Ok(())
    }
}

fn verify(format: ShaderFormat) -> Result<()> {
    let mut fixture = Fixture::new(format, true)?;
    fixture.cancel_after_binding()?;
    fixture.missed_material()?;
    fixture.moving_probe_schedule()?;
    fixture.continuous_poses()?;
    fixture.close()
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "Vulkan ray query hardware required"]
fn vulkan_managed_ddgi() -> Result<()> {
    verify(ShaderFormat::SpirV)
}
#[cfg(all(feature = "d3d12", windows))]
#[test]
#[ignore = "DXR hardware required"]
fn dxr_managed_ddgi() -> Result<()> {
    verify(ShaderFormat::Dxil)
}
