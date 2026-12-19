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

// A 30 s weather step can saturate many 2 m cells simultaneously. Ease
// the visible wetting of the pores over several steps. Keep the exposed
// water level independent of the colour and roughness response.
fn film_coverage(old: u8, film: f32, initial: bool, advance: bool) -> u8 {
    let target = (film * 255. + 0.5) as u8;
    if initial {
        target
    } else if !advance {
        old
    } else if target > old {
        old + (target - old).div_ceil(4)
    } else {
        target.max(old.saturating_sub(12))
    }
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
        let mut drops = Rain::with_particle_scale(patch, 6.7, 426781, 0.18)?;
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
        ground: &Ground,
        s: &Snapshot,
        sky: &SkyFrame,
        camera: (Lens, bool),
        materials: &mut Materials,
        handles: [MaterialHandle; 8],
    ) -> Result<()> {
        let (lens, moving) = camera;
        let eye = lens.eye;
        let elapsed = s.time.weather.saturating_sub(self.previous);
        let initial = self.previous == 0;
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
            let levels = ground.levels(&self.water);
            self.drops.tick(
                s,
                radiance,
                |a, b| ground.impact(a, b, levels),
                |p| {
                    if ground
                        .contact([p.x(), p.z()], levels)
                        .is_some_and(|(_, pool)| pool)
                    {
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
                // R is the film shared by soil and DDGI. Exposed gravel
                // crowns (B) wet later.
                let film = film_coverage(p[0], w.film, initial, elapsed != 0);
                *p = [
                    film,
                    (edge * edge * (3. - 2. * edge) * 255. + 0.5) as u8,
                    ((u16::from(film) * u16::from(film) + 127) / 255) as u8,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_wetness_eases_to_saturation_and_freezes_with_the_clock() {
        assert_eq!(film_coverage(255, 0., true, false), 0);
        assert_eq!(film_coverage(0, 1., true, false), 255);
        let mut film = 0;
        for _ in 0..24 {
            let next = film_coverage(film, 1., false, true);
            assert!((film..=film.saturating_add(64)).contains(&next));
            assert_eq!(film_coverage(next, 1., false, false), next);
            film = next;
        }
        assert_eq!(film, 255);
        for _ in 0..24 {
            let next = film_coverage(film, 0., false, true);
            assert!((film.saturating_sub(12)..=film).contains(&next));
            assert_eq!(film_coverage(next, 0., false, false), next);
            film = next;
        }
        assert_eq!(film, 0);
    }
}
