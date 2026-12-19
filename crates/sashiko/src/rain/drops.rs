use super::Patch;
use crate::{
    environment::{Sample, Snapshot},
    math::Vec3,
    vfx::{
        Emitter, Kind, Sprite, VfxAsset, VfxCapacity, VfxDefinition, VfxHandle, VfxLayer,
        VfxLibrary, VfxWorld,
    },
};
use sashiko_renderer::PipelineResult;
use std::{collections::BTreeMap, sync::Arc};

const BIRTHS: usize = 12;
const TICKS: usize = 60;
const SPLASH_TICKS: usize = 10;
const SPRAY: u32 = 5;
const RIBBONS: usize = BIRTHS * TICKS;
// Every airborne drop might strike in the same tick. The last segment is
// still drawn and spray from the preceding ticks is still alive.
const STEP_TICKS: usize = 19;
const STEP_FANS: usize = 4;
const SPLASHES: usize = RIBBONS + BIRTHS * (SPLASH_TICKS - 1) + STEP_TICKS * STEP_FANS;

struct Drop {
    handle: VfxHandle,
    position: Vec3,
    step: Vec3,
    hit: Option<Vec3>,
    age: usize,
    seed: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RainStats {
    pub falling: usize,
    pub hits: usize,
    pub splashing: usize,
    pub rejected: u64,
}

/// A fixed area of world-space rainfall. Ribbons span exactly the swept
/// segment tested against the scene. Splash sprites are expanded on the GPU.
pub struct Rain {
    patch: Patch,
    ceiling: f32,
    seed: u32,
    ticks: u32,
    layer: VfxLayer,
    drops: Vec<Drop>,
    hits: usize,
}

fn random(mut x: u32) -> f32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    ((x ^ (x >> 16)) >> 8) as f32 / 16777216.
}

impl Rain {
    pub const CAPACITY: VfxCapacity = VfxCapacity {
        instances: RIBBONS + SPLASHES + BIRTHS,
        batches: RIBBONS + SPLASHES,
        particles: RIBBONS as u32 + SPRAY * SPLASHES as u32,
    };
    pub const ATLAS: [u32; 2] = [64, 32];

    /// Soft tapered streak and splash point. Upload once as linear RGBA8.
    pub fn atlas() -> Vec<u8> {
        let mut pixels = Vec::with_capacity(64 * 32 * 4);
        for y in 0..32 {
            for x in 0..64 {
                let u = ((x % 32) as f32 + 0.5) / 16. - 1.;
                let v = (y as f32 + 0.5) / 16. - 1.;
                let a = if x < 32 {
                    (1. - u * u).sqrt() * (-3.5 * v * v).exp()
                } else {
                    (1. - u * u - v * v).max(0.).powi(2)
                };
                pixels.extend([255, 255, 255, (255. * a).round() as u8]);
            }
        }
        pixels
    }

    /// Supply a patch seed stable across visibility changes. The nominal
    /// streak domain extends seven metres below the launch plane.
    pub fn new(patch: Patch, ceiling: f32, seed: u32) -> PipelineResult<Self> {
        Self::with_particle_scale(patch, ceiling, seed, 1.)
    }

    /// Scale the apparent streak width and spray diameter without changing
    /// trajectories, collision points, rain flux or the fixed emitter budget.
    pub fn with_particle_scale(
        patch: Patch,
        ceiling: f32,
        seed: u32,
        scale: f32,
    ) -> PipelineResult<Self> {
        if !scale.is_finite() || scale <= 0. {
            return Err("invalid rain particle scale".into());
        }
        if !ceiling.is_finite()
            || !patch.center.length().is_finite()
            || !patch
                .size
                .to_array()
                .iter()
                .all(|v| (0.01..=10000.).contains(v))
        {
            return Err("invalid rain patch".into());
        }
        let streak = Emitter {
            sprite: "rain".into(),
            kind: Kind::Ribbon,
            lifetime: 1,
            interval: 1,
            color: [[0.86, 0.93, 1., 0.5]; 2],
            size: [0.018 * scale; 2],
            softness: 0.05,
            ..Default::default()
        };
        let splash = Emitter {
            sprite: "splash".into(),
            count: SPRAY,
            lifetime: SPLASH_TICKS as u32,
            color: [[1.05, 1.12, 1.2, 0.72], [0.8, 0.87, 1., 0.]],
            velocity: [0., 0.82, 0.],
            scatter: [0.89, 0.26, 0.89],
            gravity: [0., -9.81, 0.],
            size: [0.034 * scale, 0.012 * scale],
            softness: 0.008,
            ..Default::default()
        };
        let foot = Emitter {
            lifetime: STEP_TICKS as u32,
            velocity: [0., 1.4, 0.],
            scatter: [1.05, 0.76, 1.05],
            size: [0.053 * scale, 0.015 * scale],
            softness: 0.009,
            color: [[0.95, 0.98, 1., 0.50], [0.72, 0.77, 0.83, 0.]],
            ..splash.clone()
        };
        let library = VfxLibrary::new(VfxAsset {
            atlas: "rain".into(),
            sprites: BTreeMap::from([
                (
                    "rain".into(),
                    Sprite {
                        rect: [0., 0., 0.5, 1.],
                        frames: 1,
                    },
                ),
                (
                    "splash".into(),
                    Sprite {
                        rect: [0.5, 0., 0.5, 1.],
                        frames: 1,
                    },
                ),
            ]),
            effects: BTreeMap::from([
                (
                    "foot".into(),
                    VfxDefinition {
                        emitters: vec![foot],
                    },
                ),
                (
                    "drop".into(),
                    VfxDefinition {
                        emitters: vec![streak],
                    },
                ),
                (
                    "splash".into(),
                    VfxDefinition {
                        emitters: vec![splash],
                    },
                ),
            ]),
        })?;
        library.validate_atlas("rain", Self::ATLAS)?;
        let world = VfxWorld::new(Arc::new(library), Self::CAPACITY, 60.try_into()?);
        Ok(Self {
            patch,
            ceiling,
            seed,
            ticks: 0,
            layer: VfxLayer::new(world)?,
            drops: Vec::with_capacity(RIBBONS),
            hits: 0,
        })
    }

    /// Move only the birth plane, preserving existing world-space trajectories.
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
        self.layer.world.clear();
    }
    pub fn stats(&self) -> RainStats {
        let s = self.layer.world.stats();
        RainStats {
            falling: self.drops.len(),
            hits: self.hits,
            splashing: self
                .layer
                .world
                .batches()
                .filter(|b| b.emitter.kind == Kind::Sprite)
                .count(),
            rejected: s.rejected + s.dropped,
        }
    }

    pub fn layer(&mut self) -> &mut VfxLayer {
        &mut self.layer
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

    /// One accepted 60 Hz tick. Trace must return the nearest hit on the
    /// closed segment. Only first impacts emit spray and notify the caller.
    pub fn tick(
        &mut self,
        weather: &Snapshot,
        radiance: f32,
        mut trace: impl FnMut(Vec3, Vec3) -> Option<Vec3>,
        mut on_impact: impl FnMut(Vec3),
    ) -> PipelineResult<()> {
        self.layer.set_radiance_scale(radiance)?;
        let world = &mut self.layer.world;
        for drop in &mut self.drops {
            let next = drop.position + drop.step;
            drop.hit = trace(drop.position, next);
            drop.position = drop.hit.unwrap_or(next);
            drop.age += 1;
            if !world.set_transform(drop.handle, drop.position.to_array()) {
                return Err("invalid drop position or expired ribbon".into());
            }
        }
        world.tick();
        self.hits = 0;
        let mut i = 0;
        while i < self.drops.len() {
            if self.drops[i].hit.is_none() && self.drops[i].age < TICKS {
                i += 1;
                continue;
            }
            let drop = self.drops.swap_remove(i);
            world.stop(drop.handle);
            if let Some(p) = drop.hit {
                self.hits += 1;
                on_impact(p);
                world.play_optional("splash", 0, (p + Vec3::Y * 0.009).to_array(), drop.seed)?;
            }
        }
        let base = self.ticks.wrapping_mul(0x9e3779b9) ^ self.seed;
        self.ticks = self.ticks.wrapping_add(1);
        if weather.background.rain_mm_h == 0. {
            return Ok(());
        }
        // Sample an upwind launch point for each candidate, independently
        // thinning by local intensity as the rain band moves over the patch.
        let seed = |i: usize| base.wrapping_add(i as u32 * 4);
        let positions = std::array::from_fn::<_, BIRTHS, _>(|i| {
            let h = seed(i);
            let xz = self.patch.at(random(h), random(h.wrapping_add(1)));
            Vec3::new(xz.x(), self.ceiling, xz.y())
        });
        let mut samples = [Sample::default(); BIRTHS];
        weather.sample_many(&positions, &mut samples)?;
        for (i, (position, s)) in positions.into_iter().zip(samples).enumerate() {
            let h = seed(i);
            if random(h.wrapping_add(2)) * 24. >= s.weather.rain_mm_h {
                continue;
            }
            let fall = 7. + 3. * random(h.wrapping_add(3));
            let velocity = Vec3::new(s.velocity.x() * 0.65, -fall, s.velocity.z() * 0.65);
            if let Some(handle) = world.play_optional("drop", 0, position.to_array(), h)? {
                self.drops.push(Drop {
                    handle,
                    position,
                    step: velocity * (1. / 60.),
                    hit: None,
                    age: 0,
                    seed: h,
                });
            }
        }
        Ok(())
    }
}
