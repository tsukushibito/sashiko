use super::{Patch, RainContact, RainImpact, RainModel, RainSurface, model::CLASSES};
use crate::{
    environment::{Sample, Snapshot},
    math::Vec3,
    vfx::{Emitter, Sprite, VfxAsset, VfxCapacity, VfxDefinition, VfxLayer, VfxLibrary, VfxWorld},
};
use sashiko_renderer_pbr::{
    PipelineResult,
    vfx::rain::{RainRenderer, RainSpray, RainVolume},
};
use std::{collections::BTreeMap, sync::Arc};

const BIRTHS: usize = 20;
const TICKS: usize = 84;
const SPLASH_TICKS: usize = 10;
// At most one released drop per tick. It shares the optical path but
// never feeds interception or changes the precipitation budget.
const RIBBONS: usize = (BIRTHS + 1) * TICKS;
const STEP_TICKS: usize = 19;
const STEP_FANS: usize = 4;
const STREAM_FANS: usize = 48;
const STREAM_DROPS: usize = 7;
const SPLASHES: usize = RIBBONS + (BIRTHS + 1) * (SPLASH_TICKS - 1);
const VOLUME_LIMIT: u32 = 32768;

#[derive(Debug, Clone, Copy)]
pub struct RainSettings {
    /// Optical integration only. Does not affect exposure or the water budget.
    pub shutter_s: f32,
    pub near_m: f32,
    pub far_m: f32,
    pub volume_samples: u32,
    /// The horizontal shelter bounds are [min X,min Z,max X,max Z].
    pub roof: Option<(f32, [f32; 4])>,
}
impl Default for RainSettings {
    fn default() -> Self {
        Self {
            shutter_s: 1. / 120.,
            near_m: 5.,
            far_m: 30.,
            volume_samples: VOLUME_LIMIT,
            roof: None,
        }
    }
}
struct Drop {
    released: bool,
    position: Vec3,
    velocity: Vec3,
    diameter_mm: f32,
    age: usize,
    seed: u32,
}
struct Splash {
    spray: RainSpray,
    seed: u32,
    count: u32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RainStats {
    pub falling: usize,
    pub hits: usize,
    pub splashing: usize,
    pub secondary: usize,
    pub volume_samples: u32,
    pub rejected: u64,
}

pub struct Rain {
    patch: Patch,
    ceiling: f32,
    seed: u32,
    ticks: u32,
    settings: RainSettings,
    layer: VfxLayer,
    drops: Vec<Drop>,
    splashes: Vec<Splash>,
    phase: [[Vec3; CLASSES]; 3],
    breeze: Vec3,
    hits: usize,
    samples: u32,
}
fn random(mut x: u32) -> f32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    ((x ^ (x >> 16)) >> 8) as f32 / 16777216.
}

impl RainImpact {
    fn splash(self, seed: u32) -> Splash {
        use RainSurface::*;
        let c = self.contact;
        let liquid = matches!(c.surface, Pool | River);
        let film = c.film.clamp(0., 1.);
        let energy = (self.energy_j() / 0.00035).sqrt().clamp(0., 2.);
        let (bounce, mud) = match c.surface {
            Soil => (0.31 + 0.50 * film, 0.93 - 0.5 * film),
            Gravel => (0.58 + 0.24 * film, 0.43 - 0.22 * film),
            Rock => (0.90, 0.03),
            Leaf => (0.44, 0.04),
            Pool | River => (0.84, 0.),
        };
        let speed = (bounce * (0.38 + 0.73 * energy)).min(1.55);
        let size = self.diameter_mm * 0.001;
        let depth = c.depth_m / size;
        let crown = if liquid && random(seed ^ 0xd0c1) < energy * 0.82 {
            (energy * (0.38 + depth.min(1.) * 0.58)).min(1.4)
        } else {
            0.
        };
        let jet = crown * ((depth - 1.5) * 0.18).clamp(0., 1.);
        let relative = self.relative();
        let tangent = relative - c.normal * relative.dot(c.normal);
        let drift = Vec3::new(c.current.x(), 0., c.current.y()) + tangent * 0.074;
        let secondary = (1. + (2. + random(seed ^ 0x5421) * 3.) * speed).round() as u32;
        Splash {
            seed,
            count: secondary + if crown > 0. { 13 } else { 1 },
            spray: RainSpray {
                point: c.point.to_array(),
                normal: c.normal.to_array(),
                drift: drift.to_array(),
                age: (1. - self.fraction) / 60.,
                speed,
                diameter_m: size,
                sediment: mud,
                crown,
                jet,
                film: if liquid { 0. } else { 1. - film * 0.5 },
            },
        }
    }
}

impl Rain {
    // All active drops can hit together. The previous nine ticks of spray
    // and the independent foot fans still fit alongside every last segment.
    pub const CAPACITY: VfxCapacity = VfxCapacity {
        instances: STEP_FANS * STEP_TICKS,
        batches: RIBBONS.div_ceil(4)
            + SPLASHES
            + STEP_TICKS * STEP_FANS
            + 3 * CLASSES
            + STREAM_FANS,
        particles: VOLUME_LIMIT
            + (RIBBONS + 22 * SPLASHES + 5 * STEP_TICKS * STEP_FANS + STREAM_FANS * STREAM_DROPS)
                as u32,
    };
    pub const ATLAS: [u32; 2] = [32, 32];

    /// Foot fans share an immutable radial profile. Rain uses analytic coverage.
    pub fn atlas() -> Vec<u8> {
        let mut pixels = Vec::with_capacity(32 * 32 * 4);
        for y in 0..32 {
            for x in 0..32 {
                let u = (x as f32 + 0.5) / 16. - 1.;
                let v = (y as f32 + 0.5) / 16. - 1.;
                let a = (1. - u * u - v * v).max(0.).powi(2);
                pixels.extend([255, 255, 255, (255. * a).round() as u8]);
            }
        }
        pixels
    }

    pub fn new(patch: Patch, ceiling: f32, seed: u32) -> PipelineResult<Self> {
        Self::with_settings(patch, ceiling, seed, RainSettings::default())
    }
    pub fn with_settings(
        patch: Patch,
        ceiling: f32,
        seed: u32,
        settings: RainSettings,
    ) -> PipelineResult<Self> {
        if !(0.0001..=1. / 60.).contains(&settings.shutter_s)
            || !(1.0..=16.).contains(&settings.near_m)
            || !(settings.far_m > settings.near_m && settings.far_m <= 100.)
            || settings.volume_samples > VOLUME_LIMIT
            || settings.roof.is_some_and(|(y, [a, b, c, d])| {
                ![a, b, c, d, y].iter().all(|x| x.is_finite()) || a >= c || b >= d
            })
            || !ceiling.is_finite()
            || !patch.center.length().is_finite()
            || !patch
                .size
                .to_array()
                .iter()
                .all(|v| (0.01..=10000.).contains(v))
        {
            return Err("invalid rain settings".into());
        }
        let foot = Emitter {
            sprite: "splash".into(),
            count: 5,
            lifetime: STEP_TICKS as u32,
            velocity: [0., 1.4, 0.],
            scatter: [1.05, 0.76, 1.05],
            gravity: [0., -9.81, 0.],
            size: [0.00954, 0.0027],
            softness: 0.009,
            color: [[0.95, 0.98, 1., 0.50], [0.72, 0.77, 0.83, 0.]],
            ..Default::default()
        };
        let library = VfxLibrary::new(VfxAsset {
            atlas: "rain".into(),
            sprites: BTreeMap::from([(
                "splash".into(),
                Sprite {
                    rect: [0., 0., 1., 1.],
                    frames: 1,
                },
            )]),
            effects: BTreeMap::from([(
                "foot".into(),
                VfxDefinition {
                    emitters: vec![foot],
                },
            )]),
        })?;
        library.validate_atlas("rain", Self::ATLAS)?;
        let world = VfxWorld::new(Arc::new(library), Self::CAPACITY, 60.try_into()?);
        let mut layer = VfxLayer::new(world)?;
        layer.rain = RainRenderer::prepare(Self::CAPACITY);
        layer.rain.shutter_s = settings.shutter_s;
        Ok(Self {
            patch,
            ceiling,
            seed,
            settings,
            ticks: 0,
            layer,
            drops: Vec::with_capacity(RIBBONS),
            splashes: Vec::with_capacity(SPLASHES),
            phase: [[Vec3::ZERO; CLASSES]; 3],
            breeze: Vec3::ZERO,
            hits: 0,
            samples: 0,
        })
    }
    pub fn follow(&mut self, center: crate::math::Vec2, ceiling: f32) -> PipelineResult<()> {
        if !ceiling.is_finite() || !center.length().is_finite() {
            return Err("invalid rain origin".into());
        }
        self.patch.center = center;
        self.ceiling = ceiling;
        Ok(())
    }
    pub fn reset(&mut self) {
        self.ticks = 0;
        self.drops.clear();
        self.hits = 0;
        self.splashes.clear();
        self.layer.world.clear();
        self.layer.rain.clear();
        self.phase = [[Vec3::ZERO; CLASSES]; 3];
        self.breeze = Vec3::ZERO;
        self.samples = 0;
    }
    pub fn stats(&self) -> RainStats {
        let s = self.layer.world.stats();
        RainStats {
            falling: self.drops.len(),
            hits: self.hits,
            splashing: self.splashes.len(),
            secondary: self
                .splashes
                .iter()
                .map(|p| (p.count - if p.spray.crown > 0. { 13 } else { 1 }) as usize)
                .sum(),
            volume_samples: self.samples,
            rejected: s.rejected + s.dropped,
        }
    }
    pub fn layer(&mut self) -> &mut VfxLayer {
        &mut self.layer
    }

    /// Only the airborne droplets. Static boulders do not generate
    /// raindrop crowns or consume the rain, step or ripple slots.
    #[cfg(all(windows, feature = "terrain-rendering"))]
    pub(crate) fn stream_spray(
        &mut self,
        jets: impl Iterator<Item = (RainSpray, u32)>,
    ) -> PipelineResult<()> {
        for (spray, seed) in jets.take(STREAM_FANS) {
            self.layer.rain.spray(spray, STREAM_DROPS as u32, seed)?;
        }
        Ok(())
    }

    /// Up to four five-droplet fans, once per fixed tick. Does not depend
    /// on current rainfall and shares lighting and depth fades with rain.
    pub fn foot_spray(&mut self, p: Vec3, energy: f32) -> PipelineResult<usize> {
        let mut emitted = 0;
        let count = (energy.clamp(0., 1.) * STEP_FANS as f32).ceil() as usize;
        for i in 0..count {
            let seed = self.seed ^ self.ticks.wrapping_mul(0x9e3779b9) ^ i as u32;
            let d = Vec3::new(random(seed) - 0.5, 0., random(seed.wrapping_add(21)) - 0.5);
            if self
                .layer
                .world
                .play_optional("foot", 0, (p + Vec3::Y * 0.008 + d * 0.14).to_array(), seed)?
                .is_some()
            {
                emitted += 1;
            }
        }
        Ok(emitted)
    }

    fn volume(&mut self, local: Sample, model: &RainModel, front: [f32; 4]) -> PipelineResult<()> {
        let rate = local.weather.rain_mm_h;
        self.samples = 0;
        let wind = local.velocity;
        self.breeze = if self.ticks == 0 {
            wind
        } else {
            self.breeze + (wind - self.breeze) * 0.13
        };
        // Allocate by projected area. A class keeps the same seed and
        // phase as intensity changes, even if it temporarily has no samples.
        let density = (rate / 90.).clamp(0., 1.).powf(0.57);
        let settings = self.settings;
        let mut end = 0.;
        let middle = (settings.near_m * settings.far_m).sqrt();
        for (layer, (inner, radius, share, opacity)) in [
            (0., settings.near_m, 0.44, 2.3),
            (settings.near_m, middle, 0.32, 4.6),
            (middle, settings.far_m, 0.24, 7.2),
        ]
        .into_iter()
        .enumerate()
        {
            for (i, &c) in model.classes().iter().enumerate() {
                let velocity = c.velocity(self.breeze);
                let phase = &mut self.phase[layer][i];
                *phase = Vec3::from(
                    (*phase + velocity * (1. / 60.))
                        .to_array()
                        .map(|x| x.rem_euclid(2. * radius)),
                );
                end +=
                    settings.volume_samples as f32 * density * share * model.projected_fraction(c);
                let count = (end.round() as u32).min(settings.volume_samples) - self.samples;
                if count == 0 {
                    continue;
                }
                let seed = self.seed ^ ((layer * CLASSES + i + 1) as u32).wrapping_mul(0x9e3779b9);
                self.layer.rain.volume(
                    RainVolume {
                        radius,
                        inner,
                        offset: phase.to_array(),
                        velocity: velocity.to_array(),
                        diameter_m: c.diameter_mm * 0.001,
                        opacity,
                        front,
                        roof: settings.roof,
                    },
                    count,
                    seed,
                )?;
                self.samples += count;
            }
        }
        Ok(())
    }

    /// Advance once per accepted 60 Hz tick. The trace returns the nearest
    /// exposed contact. Only the first swept hit may notify the water solver.
    pub fn tick(
        &mut self,
        weather: &Snapshot,
        radiance: f32,
        mut trace: impl FnMut(Vec3, Vec3) -> Option<RainContact>,
        on_impact: impl FnMut(RainImpact),
    ) -> PipelineResult<()> {
        self.tick_canopy(
            weather,
            radiance,
            |a, b, _| trace(a, b),
            on_impact,
            None,
            |_| true,
        )
    }
    pub fn tick_canopy(
        &mut self,
        weather: &Snapshot,
        radiance: f32,
        mut trace: impl FnMut(Vec3, Vec3, bool) -> Option<RainContact>,
        mut on_impact: impl FnMut(RainImpact),
        drip: Option<Vec3>,
        mut open_sky: impl FnMut(Vec3) -> bool,
    ) -> PipelineResult<()> {
        self.layer.set_radiance_scale(radiance)?;
        self.layer.rain.clear();
        self.layer.world.tick();
        let center = self.patch.center;
        let local = Sample {
            weather: weather.background,
            velocity: weather
                .wind
                .sample(Vec3::new(center.x(), self.ceiling, center.y())),
        };
        let model = RainModel::new(local.weather.rain_mm_h);
        self.volume(local, &model, weather.front.plane())?;
        self.splashes.retain_mut(|s| {
            s.spray.age += 1. / 60.;
            s.spray.age < SPLASH_TICKS as f32 / 60.
        });
        self.hits = 0;
        let shutter = self.settings.shutter_s * 60.;
        let mut i = 0;
        while i < self.drops.len() {
            let d = &mut self.drops[i];
            let target = Vec3::new(self.breeze.x(), 0., self.breeze.z())
                * (1. / (1. + d.diameter_mm * 0.22));
            let old = Vec3::new(d.velocity.x(), 0., d.velocity.z());
            d.velocity += (target - old) * (0.09 / d.diameter_mm);
            if d.released {
                d.velocity = d.velocity - Vec3::Y * (9.81 / 60.);
            }
            let step = d.velocity * (1. / 60.);
            let next = d.position + step;
            let hit = trace(d.position, next, d.released);
            let head = hit.map_or(next, |c| c.point);
            let fraction = ((d.position.y() - head.y()) / (-step.y())).clamp(0., 1.);
            let visible = (fraction + shutter - 1.).max(0.);
            if visible > 0. {
                self.layer.rain.segment(
                    head.to_array(),
                    (head - step * visible).to_array(),
                    d.diameter_mm * 0.001,
                    visible / shutter,
                )?;
            }
            d.position = head;
            d.age += 1;
            if let Some(contact) = hit {
                let impact = RainImpact {
                    contact,
                    tick: self.ticks,
                    fraction,
                    velocity: d.velocity,
                    diameter_mm: d.diameter_mm,
                };
                self.hits += 1;
                on_impact(impact);
                self.splashes.push(impact.splash(d.seed));
            } else if d.age < TICKS {
                i += 1;
                continue;
            }
            self.drops.swap_remove(i);
        }
        for s in &self.splashes {
            self.layer.rain.spray(s.spray, s.count, s.seed)?;
        }
        let base = self.ticks.wrapping_mul(0x9e3779b9) ^ self.seed;
        self.ticks = self.ticks.wrapping_add(1);
        if let Some(position) = drip {
            self.drops.push(Drop {
                released: true,
                position,
                velocity: Vec3::Y * -0.27,
                diameter_mm: 2.8,
                age: 0,
                seed: base ^ 0xa4ab,
            });
        }
        if weather.background.rain_mm_h == 0. {
            return Ok(());
        }
        let seed = |i: usize| base.wrapping_add(i as u32 * 4);
        let positions = std::array::from_fn::<_, BIRTHS, _>(|i| {
            let h = seed(i);
            let p = self.patch.at(random(h), random(h.wrapping_add(1)));
            Vec3::new(p.x(), self.ceiling, p.y())
        });
        let mut samples = [Sample::default(); BIRTHS];
        weather.sample_many(&positions, &mut samples)?;
        for (i, (position, s)) in positions.into_iter().zip(samples).enumerate() {
            let h = seed(i);
            let rate = s.weather.rain_mm_h;
            // Stratify the expected count to avoid noisy on/off changes.
            if (i as f32 + random(h.wrapping_add(2))) / BIRTHS as f32 >= (rate / 90.).sqrt()
                || !open_sky(position)
            {
                continue;
            }
            let u = random(h.wrapping_add(3));
            let class = if rate == local.weather.rain_mm_h {
                model.resolved_drop(u)
            } else {
                RainModel::new(rate).resolved_drop(u)
            };
            self.drops.push(Drop {
                released: false,
                position,
                velocity: class.velocity(s.velocity),
                diameter_mm: class.diameter_mm,
                age: 0,
                seed: h,
            });
        }
        Ok(())
    }
}
