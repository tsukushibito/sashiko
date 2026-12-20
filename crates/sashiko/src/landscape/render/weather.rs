use super::*;
use crate::{
    environment::water::{Receiver, Response, SurfaceWater, TerrainWater},
    rain::{Footfall, Footsteps, Patch, Rain, RainContact, RainSurface, RippleField, WetMaterial},
};
use geometry::{ROCK, SHRUB, SOIL};
use sashiko_renderer::passes::water::{WaterImpulses, WaterLevels};

const WAVE_SIZE: u32 = WaterSurface::RIPPLE_SIZE;

pub struct Storm {
    pub water: TerrainWater,
    pub drops: Rain,
    pub sound: crate::audio::ambience::Sound,
    pub rings: RippleField,
    receivers: [SurfaceWater; 2],
    pub levels: WaterLevels,
    pub waves: WaterImpulses,
    pub soil: Vec<[u8; 4]>,
    pub uptake: [f32; 2],

    steps: Footsteps,
    next_step: Option<Footfall>,
    pub foot_impacts: u32,
    pub foot_sprays: u32,
    pub rain_impacts: u32,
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

fn display(level: u8, gloss: u8, uptake: [f32; 2]) -> [u8; 4] {
    [
        (level as f32 * uptake[0]).round() as u8,
        gloss,
        (level as f32 * level as f32 / 255. * uptake[1]).round() as u8,
        255,
    ]
}

impl Storm {
    pub fn new(water: TerrainWater, audio: bool) -> Result<Self> {
        let patch = Patch {
            center: Vec2::ZERO,
            size: Vec2::new(16., 16.),
        };
        let receiver = |response| SurfaceWater::new(Receiver::open(response));
        let drops = Rain::new(
            Patch {
                center: Vec2::ZERO,
                size: Vec2::new(5.2, 5.2),
            },
            6.7,
            426781,
        )?;
        let count = water.map().cells().len();
        Ok(Self {
            water,
            drops,
            sound: crate::audio::ambience::Sound::new(audio)?,
            rings: RippleField::new(patch, [WAVE_SIZE; 2], WaterImpulses::CAPACITY)?,
            receivers: [receiver(Response::ROCK)?, receiver(Response::LEAF)?],
            levels: WaterLevels::default(),
            waves: WaterImpulses::default(),
            soil: vec![[0; 4]; count],
            uptake: [1.; 2],

            steps: Footsteps::default(),
            next_step: None,
            foot_impacts: 0,
            foot_sprays: 0,
            rain_impacts: 0,
            previous: 0,
        })
    }
    pub fn resume(&mut self, pixels: &mut [[u8; 4]], source: &[[u8; 2]]) {
        self.previous = self.water.time();
        for (p, &[level, gloss]) in pixels.iter_mut().zip(source) {
            *p = display(level, gloss, self.uptake);
        }
    }
    pub fn reset(&mut self) {
        self.water.reset(0);
        self.drops.reset();
        self.rings.clear();
        self.steps = Footsteps::default();
        self.next_step = None;
        self.foot_impacts = 0;
        self.foot_sprays = 0;
        self.rain_impacts = 0;
        self.previous = 0;
        for a in &mut self.receivers {
            a.reset();
        }
    }
    pub fn walk(&mut self, from: Vec3, to: Vec3) {
        let xz = |p: Vec3| Vec2::new(p.x(), p.z());
        self.next_step = self.steps.walk(xz(from), xz(to));
    }
    pub fn tick(
        &mut self,
        ground: &Ground,
        s: &Snapshot,
        sky: &SkyFrame,
        camera: (Lens, bool),
        materials: &mut Materials,
        handles: [MaterialHandle; 5],
    ) -> Result<()> {
        let (lens, moving) = camera;
        let eye = lens.eye;
        let elapsed = s.time.weather.saturating_sub(self.previous);
        let initial = self.previous == 0;
        self.previous = s.time.weather;
        let sampled = s.sample(eye);
        for (r, i) in self.receivers.iter_mut().zip([ROCK, SHRUB]) {
            r.advance(sampled, s.sun.direction.y(), elapsed);
            WetMaterial::set(materials, handles[i], r.wetness())?;
        }
        #[cfg(feature = "frame-profiling")]
        let impacts = crate::profiling::zone("terrain_drops");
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
            let ahead = eye + lens.axes()[2] * 1.55
                - Vec3::new(sampled.velocity.x(), 0., sampled.velocity.z()) * 0.39;
            self.drops
                .follow(Vec2::new(ahead.x(), ahead.z()), eye.y() + 4.5)?;
            let radiance = sky.sky_lux / std::f32::consts::PI;
            let levels = self.water.ponds();
            let center = |v: f32| (v * 64.).round() / 64.;
            self.rings
                .follow(Vec2::new(center(eye.x()), center(eye.z())))?;
            let current = |xz| {
                let [x, z] = ground
                    .detail
                    .base()
                    .query(xz)
                    .filter(|q| q.river_depth > 0.)
                    .map_or([0.; 2], |q| q.flow);
                Vec2::new(x, z)
            };
            self.drops.tick(
                s,
                radiance,
                |a, b| {
                    let point = ground.impact(a, b, levels)?;
                    let xz = [point.x(), point.z()];
                    let (_, depth) = ground.contact(xz, levels)?;
                    let q = ground.detail.base().query(xz)?;
                    let water = depth > 0.0005;
                    let surface = if water {
                        if q.river_depth > 0. {
                            RainSurface::River
                        } else {
                            RainSurface::Pool
                        }
                    } else if q.material[0] > 0.45 {
                        RainSurface::Rock
                    } else if q.material[3] > 0.4 {
                        RainSurface::Gravel
                    } else {
                        RainSurface::Soil
                    };
                    let film = self
                        .water
                        .wetness(Vec2::new(point.x(), point.z()))
                        .map_or(0., |w| w.film);
                    Some(RainContact {
                        point,
                        depth_m: depth,
                        surface,
                        film,
                        normal: if water { Vec3::Y } else { q.normal },
                        current: if surface == RainSurface::River {
                            Vec2::from(q.flow)
                        } else {
                            Vec2::ZERO
                        },
                    })
                },
                |hit| {
                    let c = hit.contact;
                    let p = c.point;
                    if c.depth_m > 0.0005
                        && self.rings.disturb(
                            Vec2::new(p.x(), p.z()),
                            c.current,
                            hit.wave_strength(),
                            false,
                        )
                    {
                        self.rain_impacts += 1;
                    }
                },
            )?;
            if let Some(step) = self.next_step.take() {
                let xz = step.position.to_array();
                if let Some((y, depth)) = ground.contact(xz, levels) {
                    let energy = step.energy(depth);
                    if energy > 0. {
                        let origin = Vec3::new(xz[0], y, xz[1]);
                        if self
                            .rings
                            .disturb(step.position, current(xz), 1. + 2.6 * energy, true)
                        {
                            self.foot_impacts += 1;
                        }
                        self.foot_sprays += self.drops.foot_spray(origin, energy)? as u32;
                    }
                }
            }
        } else {
            self.next_step = None;
        }
        #[cfg(feature = "frame-profiling")]
        drop(impacts);
        #[cfg(feature = "frame-profiling")]
        let _zone = crate::profiling::zone("terrain_water_maps");
        let water = materials.frame_pixels_mut(handles[SOIL], "water")?;
        let [n, rows] = self.water.map().dimensions();
        if water.len() != n * rows || self.soil.len() != water.len() {
            return Err("incompatible drainage map".into());
        }
        self.levels.update(
            self.water
                .ponds()
                .iter()
                .zip(ground.pools.pools())
                .map(|(s, b)| {
                    [
                        s.level_m,
                        s.damp_line_m,
                        s.stain,
                        if s.level_m > b.bottom {
                            s.turbidity
                        } else {
                            -1.
                        },
                    ]
                }),
        )?;
        // R controls substrate saturation, G its separate thin-film lobe,
        // B the slower response of exposed gravel. The GI image is the
        // only place where subcell open water becomes area coverage.
        let target = water
            .rchunks_exact_mut(n)
            .flatten()
            .zip(self.soil.rchunks_exact_mut(n).flatten());
        for ((s, c), (p, soil)) in self
            .water
            .soil_water()
            .zip(self.water.map().cells())
            .zip(target)
        {
            // A draining hillside stays dark without becoming a mirror.
            // Coarse pores break up the coherent film even on level gravel.
            let film = (s.film_mm / 0.32).min(1.);
            let sheen = film * (1. - 0.38 * c.permeability) / (1. + 3.5 * c.slope);
            let damp = (s.saturation * 3.2).min(1.).max(film * 0.93);
            let level = film_coverage(soil[3], damp, initial, elapsed != 0);
            let gloss = film_coverage(p[1], sheen, initial, elapsed != 0);
            *p = display(level, gloss, self.uptake);
            let coverage = (s.coverage * 255. + 0.5) as u8;
            *soil = [level.max(coverage), coverage, gloss, level];
        }
        self.waves.update(self.rings.waves())?;
        self.sound.update(sampled.ambience(1.))?;
        Ok(())
    }
    pub fn reflectance(&self, p: &mut WindowProbes, types: &[usize], enabled: bool) -> Result<()> {
        let mut factors = [1.; 2];
        for (f, &i) in factors.iter_mut().zip(types) {
            *f = 1. - self.receivers[i - ROCK].wetness().film * if i == ROCK { 0.48 } else { 0.42 };
        }
        p.set_wetness(enabled, &self.soil, &factors[..types.len()])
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
