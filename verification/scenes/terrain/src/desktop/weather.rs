use super::*;
use geometry::{GRASS, RIVER, ROCK, SHRUB, SOIL};
use sashiko::{
    environment::{
        SECOND,
        water::{Receiver, Response, SurfaceWater, TerrainWater},
    },
    rain::{Patch, Rain, RippleField, WetMaterial},
};
use textures::{FLOW_SIZE, WATER_SIZE, WAVE_SIZE};

pub(super) struct Storm {
    pub water: TerrainWater,
    pub drops: Rain,
    pub sound: ambience::Sound,
    pub rings: RippleField,
    receivers: [SurfaceWater; 3],
    flow: Vec<[u8; 4]>,
    previous: u64,
}

fn flow_atlas() -> Vec<[u8; 4]> {
    // Periodic shallow current and smaller capillary waves. Advect the map
    // at the authored centreline speed without allocating per frame.
    let n = FLOW_SIZE as usize;
    let mut atlas = Vec::with_capacity(n * n);
    for z in 0..n {
        for x in 0..n {
            let phase = |k| std::f32::consts::TAU * k as f32 / n as f32;
            let (u, v) = (phase(x), phase(z));
            let mut p = 0.;
            let mut q = 0.;
            for (a, b, gain) in [
                (3., 7., 6.),
                (-6., 10., 4.),
                (7., 18., 3.),
                (11., -14., 2.7),
                (-13., 27., 2.),
                (24., 9., 2.),
            ] {
                let w = (u * a + v * b + (u * 3. + v).sin() * 1.7 + (v * 4. - u * 2.).cos()).cos()
                    * gain;
                p += w * a / 14.;
                q += w * b / 13.;
            }
            atlas.push([(128. + p) as u8, (128. + q) as u8, 255, 255]);
        }
    }
    atlas
}

impl Storm {
    pub fn new(cook: &TerrainCook, audio: bool) -> Result<Self> {
        let patch = Patch {
            center: Vec2::ZERO,
            size: Vec2::new(16., 16.),
        };
        let receiver = |response| SurfaceWater::new(Receiver::open(response));
        let mut drops = Rain::new(patch, 6.7, 426781)?;
        drops.layer().set_ribbon_near_fade(Some([0.4, 1.2]))?;
        Ok(Self {
            water: lab::water(cook)?,
            drops,
            sound: ambience::Sound::new(audio)?,
            rings: RippleField::new(patch, [WAVE_SIZE; 2], 256)?,
            receivers: [
                receiver(Response::ROCK)?,
                receiver(Response::LEAF)?,
                receiver(Response::GRASS)?,
            ],
            flow: flow_atlas(),
            previous: 0,
        })
    }
    pub fn reset(&mut self) {
        self.water.reset(0);
        self.drops.reset();
        self.rings.clear();
        self.previous = 0;
        for a in &mut self.receivers {
            a.reset();
        }
    }
    pub fn tick(
        &mut self,
        ground: &TerrainSnapshot,
        s: &Snapshot,
        sky: &SkyFrame,
        camera: (Lens, bool),
        materials: &mut Materials,
        handles: [MaterialHandle; 8],
    ) -> Result<()> {
        let (lens, moving) = camera;
        let eye = lens.eye;
        let elapsed = s.time.weather.saturating_sub(self.previous);
        self.previous = s.time.weather;
        let sampled = s.sample(eye);
        for (r, i) in self.receivers.iter_mut().zip([ROCK, SHRUB, GRASS]) {
            r.advance(sampled, s.sun.direction.y(), elapsed);
            WetMaterial::set(materials, handles[i], r.wetness())?;
        }
        let impacts = sashiko::profiling::zone("terrain_drops");
        WetMaterial::set(
            materials,
            handles[geometry::BARK],
            self.receivers[0].wetness(),
        )?;
        WetMaterial::set(
            materials,
            handles[geometry::TWIGS],
            self.receivers[1].wetness(),
        )?;
        if moving {
            self.rings.tick();
            let ahead = eye + lens.axes()[2] * 3.;
            self.drops
                .follow(Vec2::new(ahead.x(), ahead.z()), eye.y() + 4.5)?;
            let radiance = (sky.sky_lux + sky.direct_lux * 0.13) / std::f32::consts::PI;
            self.drops.tick(
                s,
                radiance,
                |a, b| {
                    let at = |p: Vec3| -> Option<f32> {
                        let xz = [p.x(), p.z()];
                        let q = ground.query(xz)?;
                        let mut height = q.elevation + q.river_depth;
                        let map = self.water.map();
                        if let Some(j) = map.index(xz) {
                            let depth = self.water.levels()[j].pool_mm;
                            if depth > 0.6 {
                                height = height.max(map.cells()[j].elevation + depth * 0.001);
                            }
                        }
                        Some(p.y() - height)
                    };
                    let d = at(b)?;
                    if d > 0. {
                        return None;
                    }
                    let before = at(a)?;
                    if before < 0. {
                        return None;
                    }
                    Some(a + (b - a) * (before / (before - d).max(0.0001)))
                },
                |p| {
                    let hit = Vec2::new(p.x(), p.z());
                    if self.water.wetness(hit).is_some_and(|q| q.pool_mm > 0.15) {
                        self.rings.impact(Vec2::new(
                            p.x().rem_euclid(16.) - 8.,
                            p.z().rem_euclid(16.) - 8.,
                        ));
                    }
                },
            )?;
        }
        drop(impacts);
        let _zone = sashiko::profiling::zone("terrain_water_maps");
        let water = materials.frame_pixels_mut(handles[SOIL], "water")?;
        let n = WATER_SIZE as usize;
        if self.water.map().dimensions() != [n, n] {
            return Err("expected a 128² drainage map".into());
        }
        for (row, levels) in water
            .chunks_exact_mut(n)
            .zip(self.water.levels().rchunks_exact(n))
        {
            for (p, w) in row.iter_mut().zip(levels) {
                // The unresolved water fraction covers a 2 m cell. Reserve
                // mirror-like coverage for deeper pools. The two foreground
                // sheets already resolve the actual shoreline.
                let edge = ((w.pool_mm - 0.4) / 48.).clamp(0., 1.);
                // A residual sheen outlasts a rapidly draining pool. Keep
                // physical water volume and the two lighting paths in sync.
                let film = (w.film * 255. + 0.5) as u8;
                let residual = if self.previous == 0 {
                    0
                } else if elapsed == 0 {
                    p[0]
                } else {
                    p[0].saturating_sub(12)
                };
                // RG is the shared DDGI mask. The falloff in BA modulates
                // roughness on soil / woodland & stone, so each substrate
                // needs a single evaluation across dry and wet weather.
                let film = film.max(residual);
                *p = [
                    film,
                    (edge * edge * (3. - 2. * edge) * 255. + 0.5) as u8,
                    255 - ((u16::from(film) * 131 + 128) >> 8) as u8,
                    255 - ((u16::from(film) * 97 + 128) >> 8) as u8,
                ];
            }
        }
        // Resolve impact normals on the actual pool sheets. Local impact
        // positions must not repeat across the entire 256 m terrain.
        self.rings
            .write(materials.frame_pixels_mut(handles[geometry::POOL], "waves")?)?;
        let flow = materials.frame_pixels_mut(handles[RIVER], "flow")?;
        let size = FLOW_SIZE as usize;
        let offset =
            ((s.time.wind as f64 / SECOND as f64 * 0.83 / 3. * size as f64) as usize % size) * size;
        let (a, b) = self.flow.split_at(offset);
        flow[..b.len()].copy_from_slice(b);
        flow[b.len()..].copy_from_slice(a);
        self.sound.update(sampled.ambience(1.))?;
        Ok(())
    }
    pub fn reflectance(
        &self,
        p: &mut WindowProbes,
        types: &[usize],
        materials: &mut Materials,
        handle: MaterialHandle,
        enabled: bool,
    ) -> Result<()> {
        let mut factors = [1.; 2];
        for (f, &i) in factors.iter_mut().zip(types) {
            *f = 1. - self.receivers[i - ROCK].wetness().film * if i == ROCK { 0.48 } else { 0.42 };
        }
        p.set_wetness(
            enabled,
            materials.frame_pixels_mut(handle, "water")?,
            &factors[..types.len()],
        )
    }
}
