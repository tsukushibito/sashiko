use super::meadow::canopy::Canopy;
use super::*;
use crate::vegetation::grass::interaction::{GrassInteractionField, GrassInteractor};
use crate::{
    environment::water::{Receiver, Response, SurfaceWater, TerrainWater},
    rain::{Footfall, Footsteps, Patch, Rain, RainContact, RainSurface, RippleField, WetMaterial},
};
use geometry::{ROCK, SHRUB, SOIL};
use sashiko_renderer_pbr::passes::water::{WaterImpulses, WaterLevels};
use sashiko_renderer_pbr::vfx::rain::RainSpray;
mod stream;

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
    motion: [Option<GrassInteractor>; 8],
    release: Option<Vec3>,
    pub drips: u64,
    grass_tick: u64,
    next_step: Option<(Footfall, f32)>,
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
    pub(super) fn foliage_wetness(&self) -> f32 {
        self.receivers[1].wetness().film
    }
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
        let mut sound = crate::audio::ambience::Sound::new(audio)?;
        sound.prepare_grass()?;
        let count = water.map().cells().len();
        Ok(Self {
            water,
            drops,
            sound,
            rings: RippleField::new(patch, [WAVE_SIZE; 2], WaterImpulses::CAPACITY)?,
            receivers: [receiver(Response::ROCK)?, receiver(Response::LEAF)?],
            levels: WaterLevels::default(),
            waves: WaterImpulses::default(),
            soil: vec![[0; 4]; count],
            uptake: [1.; 2],

            steps: Footsteps::default(),
            motion: [None; 8],
            release: None,
            drips: 0,
            grass_tick: 0,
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
        self.motion.fill(None);
        self.release = None;
        self.drips = 0;
        self.grass_tick = 0;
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
        self.next_step = self.steps.walk(xz(from), xz(to)).map(|step| (step, to.y()));
        self.motion[0] = Some(GrassInteractor {
            id: 0,
            from: xz(from).to_array(),
            to: xz(to).to_array(),
            foot: self.next_step.map(|(p, _)| p.position.to_array()),
            radius: 0.25,
            height: 1.65,
            speed: (xz(to) - xz(from)).length() * 60.,
            grounded: true,
        });
    }
    /// Queue a second character for the next simulation tick. Slot zero
    /// belongs to walk(). Replacing a sweep does not duplicate a footprint.
    pub fn interact(&mut self, actor: GrassInteractor) -> bool {
        if actor.id == 0 || !actor.moving() {
            return false;
        }
        let slots = &mut self.motion[1..];
        let Some(slot) = slots
            .iter()
            .position(|s| s.is_some_and(|p| p.id == actor.id))
            .or_else(|| slots.iter().position(Option::is_none))
        else {
            return false;
        };
        slots[slot] = Some(actor);
        true
    }
    pub(super) fn tick(
        &mut self,
        (canopy, grass): (Canopy<'_>, &mut GrassInteractionField),
        ground: &Ground,
        s: &Snapshot,
        sky: &SkyFrame,
        camera: (Lens, bool),
        (materials, handles, exposed): (
            &mut Materials,
            [MaterialHandle; 5],
            [Option<MaterialHandle>; 3],
        ),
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
        for handle in exposed.into_iter().flatten() {
            WetMaterial::set(materials, handle, self.receivers[0].wetness())?;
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
        let mut gains = [0.; 4];
        let mut pan = 0.;
        if moving {
            let seconds = (s.time.wind as f64 / crate::environment::SECOND as f64) as f32;
            let phase = crate::landscape::StreamSurface::phase(seconds);
            let input = std::mem::take(&mut self.motion);
            if canopy.active() {
                self.grass_tick += 1;
                let drying = (1. - sampled.weather.humidity) * 1.5
                    + sampled.velocity.length() * 0.08
                    + 0.15
                    + s.sun.direction.y().max(0.) * 0.35;
                grass.advance(sampled.weather.rain_mm_h, drying, canopy.profiles());
                let mut closest = f32::INFINITY;
                for i in input.into_iter().flatten().filter(|i| i.moving()) {
                    let dx = i.to[0] - eye.x();
                    let dz = i.to[1] - eye.z();
                    let distance = dx * dx + dz * dz;
                    let levels = canopy.touch(grass, i);
                    for (gain, level) in gains.iter_mut().zip(levels) {
                        *gain += level / (1. + distance * 0.45);
                    }
                    if let Some(p) = i.foot {
                        let right = lens.axes()[0];
                        if distance < closest {
                            pan =
                                ((p[0] - eye.x()) * right.x() + (p[1] - eye.z()) * right.z()) * 3.;
                            closest = distance;
                        }
                        if let Some(leaf) = canopy.trace(p, ground)
                            && grass.water[leaf.kind][leaf.species] > 0.36
                        {
                            self.release = Some(leaf.tip);
                            if i.id == 0
                                && i.speed > 3.
                                && ground
                                    .stream_contact(p, self.water.ponds(), phase)
                                    .is_some_and(|hit| hit.depth < 0.0005)
                            {
                                self.drops.foot_spray(leaf.tip, 0.2)?;
                            }
                        }
                    }
                }
            }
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
            let water = grass.water;
            let drip = self.release.take().filter(|_| canopy.active());
            self.drips += u64::from(drip.is_some());
            self.drops.tick_canopy(
                s,
                radiance,
                |a, b, released| {
                    let floor = ground.stream_impact(a, b, levels, phase);
                    let rock = ground
                        .rock_hit(a, b - a)
                        .or_else(|| ground.structure_hit(a, b - a))
                        .filter(|h| floor.is_none_or(|p| h.point.y() > p.y()));
                    let hit = rock.map(|h| h.point).or(floor);
                    if !released && canopy.active() && (b - eye).length() < 3. {
                        let pos = [b.x(), b.z()];
                        if let Some(leaf) = canopy.trace(pos, ground)
                            && a.y() >= leaf.y
                            && b.y() <= leaf.y
                            && hit.is_none_or(|p| p.y() < leaf.y)
                        {
                            let point =
                                a + (b - a) * ((a.y() - leaf.y) / (a.y() - b.y()).max(1e-6));
                            return Some(RainContact {
                                surface: RainSurface::Leaf,
                                film: water[leaf.kind][leaf.species],
                                ..RainContact::at(point)
                            });
                        }
                    }
                    if let Some(h) = rock {
                        return Some(RainContact {
                            surface: RainSurface::Rock,
                            normal: h.normal,
                            film: self
                                .water
                                .wetness(Vec2::new(h.point.x(), h.point.z()))
                                .map_or(0., |w| w.film),
                            ..RainContact::at(h.point)
                        });
                    }
                    let point = hit?;
                    let xz = [point.x(), point.z()];
                    let sample = ground.stream_contact(xz, levels, phase)?;
                    let depth = sample.depth;
                    let current = sample.current;
                    let q = ground.detail.base().query(xz)?;
                    let water = depth > 0.0005;
                    let surface = if water {
                        if q.river_depth > 0. || current != Vec2::ZERO {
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
                        normal: if water { sample.normal } else { q.normal },
                        current: if water { current } else { Vec2::ZERO },
                    })
                },
                |hit| {
                    let c = hit.contact;
                    let p = c.point;
                    if c.surface == RainSurface::Leaf {
                        let xz = [p.x(), p.z()];
                        if let Some(leaf) = canopy.trace(xz, ground) {
                            grass.hit(
                                xz,
                                [hit.velocity.x(), hit.velocity.z()],
                                (hit.energy_j() / 0.00035).sqrt(),
                                leaf.response,
                            );
                            if water[leaf.kind][leaf.species] > 0.56
                                && self.release.is_none()
                                && grass.strikes.is_multiple_of(13)
                            {
                                self.release = Some(leaf.tip);
                            }
                        }
                    }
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
                drip,
                |p| !ground.sheltered(p),
            )?;
            self.drops
                .stream_spray(ground.stream.spray(eye, seconds).map(|s| {
                    let spray = RainSpray {
                        point: s.origin.to_array(),
                        normal: Vec3::Y.to_array(),
                        drift: [s.current.x() * 0.51, 0., s.current.y() * 0.51],
                        age: s.age,
                        speed: 0.34 + 0.97 * s.energy,
                        diameter_m: (0.004 + 0.006 * s.energy) * s.fade,
                        sediment: 0.,
                        crown: 0.,
                        jet: 0.,
                        film: 0.,
                    };
                    (spray, s.seed)
                }))?;
            if canopy.active() && self.grass_tick.is_multiple_of(7) && self.release.is_none() {
                let n = self.grass_tick as f32;
                let xz = [
                    ahead.x() + 1.3 * (n * 1.13).sin(),
                    ahead.z() + 1.3 * (n * 1.31).cos(),
                ];
                if let Some(leaf) = canopy.trace(xz, ground)
                    && water[leaf.kind][leaf.species] > 0.45
                {
                    self.release = Some(leaf.tip);
                }
            }
            if let Some((step, foot_y)) = self.next_step.take() {
                let xz = step.position.to_array();
                // Walking over the channel on a deck cannot disturb the river below.
                if let Some(sample) = ground.stream_contact(xz, levels, phase)
                    && (foot_y <= sample.elevation + 0.055
                        || ground
                            .structure_hit(Vec3::new(xz[0], foot_y + 0.10, xz[1]), -Vec3::Y * 0.30)
                            .is_none())
                {
                    let energy = step.energy(sample.depth);
                    if energy > 0. {
                        let origin = Vec3::new(xz[0], sample.elevation, xz[1]);
                        if self.rings.disturb(
                            step.position,
                            sample.current,
                            1. + 2.6 * energy,
                            true,
                        ) {
                            self.foot_impacts += 1;
                        }
                        self.foot_sprays += self.drops.foot_spray(origin, energy)? as u32;
                    }
                }
            }
        } else {
            self.next_step = None;
            self.motion.fill(None);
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
        self.sound.rustle(gains, pan)?;
        if let Some(reach) = ground.scene.stream {
            let (levels, direction) = stream::levels(ground, reach, lens);
            self.sound.stream(levels, direction)?;
        }
        self.sound.update(sampled.ambience(1.))?;
        Ok(())
    }
    pub fn reflectance(&self, p: &mut WindowProbes, types: &[usize], enabled: bool) -> Result<()> {
        // WetLayout admits up to 64 disjoint ranges. A receiver can recur
        // in separate terrain and grove blocks.
        let mut factors = [1.; 64];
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
