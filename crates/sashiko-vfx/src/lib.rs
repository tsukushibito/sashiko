//! Fixed-step, GPU-independent VFX authoring and emission.
//! One batch describes all particles born at one emitter on a tick. Drawing is
//! a read-only snapshot. Dropping a frame or drawing another camera is harmless.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt, sync::Arc};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Sprite,
    Ribbon,
    Decal,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    #[default]
    Alpha,
    Additive,
}

/// Normalized atlas rectangle [left, top, width, height] including all
/// horizontal frames. Playback covers the lifetime of one particle.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Sprite {
    pub rect: [f32; 4],
    pub frames: u16,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Emitter {
    pub kind: Kind,
    pub blend: Blend,
    pub sprite: String,
    pub delay: u32,
    /// Repeat every N ticks, or emit once if zero.
    pub interval: u32,
    pub count: u32,
    pub lifetime: u32,
    pub local: bool,
    pub offset: [f32; 3],
    pub spread: [f32; 3],
    pub velocity: [f32; 3],
    pub scatter: [f32; 3],
    pub gravity: [f32; 3],
    pub wind: [f32; 3],
    pub drag: f32,
    /// Linear RGBA, start and end.
    pub color: [[f32; 4]; 2],
    /// Diameter in world units or logical screen pixels, start and end.
    pub size: [f32; 2],
    /// Radians at birth and death.
    pub rotation: [f32; 2],
    pub stretch: f32,
    pub softness: f32,
    /// Projector normal and half-depth for a decal.
    pub normal: [f32; 3],
    pub depth: f32,
    pub scroll: f32,
}

impl Default for Emitter {
    fn default() -> Self {
        Self {
            kind: Kind::Sprite,
            blend: Blend::Alpha,
            sprite: String::new(),
            delay: 0,
            interval: 0,
            count: 1,
            lifetime: 60,
            local: false,
            offset: [0.; 3],
            spread: [0.; 3],
            velocity: [0.; 3],
            scatter: [0.; 3],
            gravity: [0.; 3],
            wind: [0.; 3],
            drag: 0.,
            color: [[1.; 4], [1., 1., 1., 0.]],
            size: [1., 1.],
            rotation: [0.; 2],
            stretch: 0.,
            softness: 0.,
            normal: [0., 1., 0.],
            depth: 0.2,
            scroll: 0.,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VfxDefinition {
    pub emitters: Vec<Emitter>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VfxAsset {
    pub atlas: String,
    pub sprites: BTreeMap<String, Sprite>,
    pub effects: BTreeMap<String, VfxDefinition>,
}

#[derive(Debug)]
pub struct VfxError(String);
impl fmt::Display for VfxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
impl std::error::Error for VfxError {}

struct Source {
    emitter: Emitter,
    sprite: Sprite,
}

/// Immutable, resolved references shared by worlds. Bind the named atlas once
/// at scene preparation. The game resolves asset IDs through its own package.
pub struct VfxLibrary {
    atlas: String,
    effects: BTreeMap<String, std::ops::Range<usize>>,
    sources: Vec<Source>,
}
impl VfxLibrary {
    pub fn from_json(bytes: &[u8]) -> Result<Self, VfxError> {
        Self::new(serde_json::from_slice(bytes).map_err(|e| VfxError(e.to_string()))?)
    }
    pub fn new(asset: VfxAsset) -> Result<Self, VfxError> {
        if asset.atlas.trim().is_empty() || asset.effects.is_empty() {
            return Err(VfxError("missing VFX atlas or effects".into()));
        }
        for (name, s) in &asset.sprites {
            let [x, y, w, h] = s.rect;
            if name.is_empty()
                || s.frames == 0
                || !(x >= 0. && y >= 0. && w > 0. && h > 0. && x + w <= 1. && y + h <= 1.)
            {
                return Err(VfxError(format!("invalid sprite {name}")));
            }
        }
        let mut sources = Vec::new();
        let mut effects = BTreeMap::new();
        for (name, def) in asset.effects {
            if name.is_empty() || def.emitters.is_empty() {
                return Err(VfxError(format!("empty effect {name}")));
            }
            let start = sources.len();
            for mut e in def.emitters {
                let sprite = asset
                    .sprites
                    .get(&e.sprite)
                    .ok_or_else(|| VfxError(format!("{name}: unknown sprite {}", e.sprite)))?
                    .clone();
                let len = e.normal.iter().map(|x| x * x).sum::<f32>().sqrt();
                let vectors = [
                    e.offset, e.spread, e.velocity, e.scatter, e.gravity, e.wind, e.normal,
                ];
                let scalars = [e.drag, e.softness, e.depth, e.stretch, e.scroll];
                if e.count == 0
                    || e.lifetime == 0
                    || e.size.iter().any(|&x| x < 0.)
                    || !vectors
                        .as_flattened()
                        .iter()
                        .chain(e.color.as_flattened())
                        .chain(&e.size)
                        .chain(&e.rotation)
                        .chain(&scalars)
                        .all(|v| v.is_finite() && v.abs() <= 1.0e8)
                    || e.color.iter().any(|c| !(0.0..=1.0).contains(&c[3]))
                    || e.drag < 0.
                    || e.softness < 0.
                    || e.stretch < 0.
                    || e.depth <= 0.
                    || (e.kind != Kind::Sprite && e.count != 1)
                    || (e.kind == Kind::Ribbon && (e.interval == 0 || e.local))
                    || (e.kind == Kind::Decal && (e.blend != Blend::Alpha || len < 1e-6))
                {
                    return Err(VfxError(format!("invalid emitter in {name}")));
                }
                if e.kind == Kind::Decal {
                    e.normal = e.normal.map(|x| x / len);
                }
                sources.push(Source { emitter: e, sprite });
            }
            effects.insert(name, start..sources.len());
        }
        Ok(Self {
            atlas: asset.atlas,
            effects,
            sources,
        })
    }
    pub fn contains(&self, name: &str) -> bool {
        self.effects.contains_key(name)
    }
    /// Verify the named atlas at the upload boundary, including the smallest
    /// flipbook frame. Runtime sprite lookup never touches the filesystem.
    pub fn validate_atlas(&self, name: &str, [w, h]: [u32; 2]) -> Result<(), VfxError> {
        if name != self.atlas
            || self.sources.iter().any(|source| {
                let sprite = &source.sprite;
                sprite.rect[2] * (w as f32) < f32::from(sprite.frames)
                    || sprite.rect[3] * (h as f32) < 1.
            })
        {
            return Err(VfxError(format!("invalid or undersized VFX atlas {name}")));
        }
        Ok(())
    }
    pub fn atlas(&self) -> &str {
        &self.atlas
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VfxHandle {
    world: usize,
    slot: usize,
    serial: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct VfxCapacity {
    pub instances: usize,
    pub batches: usize,
    pub particles: u32,
}
impl Default for VfxCapacity {
    fn default() -> Self {
        Self {
            instances: 128,
            batches: 128,
            particles: 4096,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VfxStats {
    pub playing: usize,
    pub batches: usize,
    pub particles: u32,
    pub decals: u32,
    pub dropped: u64,
    pub rejected: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayError {
    UnknownEffect,
    InvalidPosition,
    Full,
    /// No fresh handle can be issued, even after a slot is released.
    Exhausted,
}
impl fmt::Display for PlayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VFX request rejected ({self:?})")
    }
}
impl std::error::Error for PlayError {}

type Point = [f32; 3];
struct Playing {
    owner: u64,
    wind: Option<Point>,
    serial: u64,
    seed: u32,
    angle: f32,
    start: u64,
    position: Point,
    sources: std::ops::Range<usize>,
    emitting: bool,
    live: usize,
}
struct Birth {
    source: usize,
    wind: Point,
    slot: usize,
    tick: u64,
    seed: u32,
    count: u32,
    position: Point,
    end: Point,
}

/// A renderer expands this compact record on the device.
pub struct Batch<'a> {
    pub emitter: &'a Emitter,
    /// Velocity of the surrounding air when this batch was emitted (m/s).
    pub wind: Point,
    pub sprite: &'a Sprite,
    pub count: u32,
    pub seed: u32,
    pub angle: f32,
    pub age: f32,
    pub fraction: f32,
    pub position: Point,
    pub end: Point,
}

pub struct VfxWorld {
    id: usize,
    library: Arc<VfxLibrary>,
    capacity: VfxCapacity,
    seconds: f32,
    clock: u64,
    serial: u64,
    slots: Vec<Option<Playing>>,
    births: Vec<Birth>,
    /// Stable range per instance, in the order of the effect's ribbon
    /// emitters. Delayed and stationary ribbons keep their own history.
    tracks: Vec<Option<Point>>,
    ribbons_per_slot: usize,
    stats: VfxStats,
}
fn offset(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] + b[i])
}

impl VfxWorld {
    pub fn new(
        library: Arc<VfxLibrary>,
        capacity: VfxCapacity,
        ticks_per_second: std::num::NonZeroU32,
    ) -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let id = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |x| x.checked_add(1))
            .expect("VFX world identities exhausted");
        let ribbons = library
            .effects
            .values()
            .map(|r| {
                library.sources[r.clone()]
                    .iter()
                    .filter(|s| s.emitter.kind == Kind::Ribbon)
                    .count()
            })
            .max()
            .unwrap_or_default();
        Self {
            id,
            library,
            capacity,
            seconds: 1. / ticks_per_second.get() as f32,
            clock: 0,
            serial: 0,
            slots: std::iter::repeat_with(|| None)
                .take(capacity.instances)
                .collect(),
            births: Vec::with_capacity(capacity.batches),
            tracks: vec![None; capacity.instances * ribbons],
            ribbons_per_slot: ribbons,
            stats: VfxStats::default(),
        }
    }
    pub fn atlas(&self) -> &str {
        self.library.atlas()
    }
    pub fn library(&self) -> &VfxLibrary {
        &self.library
    }
    pub fn stats(&self) -> VfxStats {
        self.stats
    }
    pub fn capacity(&self) -> VfxCapacity {
        self.capacity
    }
    /// Drop a time-sensitive cue if all slots are in use. Rejections are
    /// counted by the world and the cue is never replayed on a later tick.
    pub fn play_optional(
        &mut self,
        name: &str,
        owner: u64,
        position: Point,
        seed: u32,
    ) -> Result<Option<VfxHandle>, PlayError> {
        match self.play(name, owner, position, seed) {
            Ok(handle) => Ok(Some(handle)),
            Err(PlayError::Full) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn play(
        &mut self,
        name: &str,
        owner: u64,
        position: Point,
        seed: u32,
    ) -> Result<VfxHandle, PlayError> {
        let sources = self
            .library
            .effects
            .get(name)
            .ok_or(PlayError::UnknownEffect)?
            .clone();
        if !position.iter().all(|v| v.is_finite()) {
            return Err(PlayError::InvalidPosition);
        }
        let serial = self.serial.checked_add(1).ok_or(PlayError::Exhausted)?;
        let Some(slot) = self.slots.iter().position(Option::is_none) else {
            self.stats.rejected += 1;
            return Err(PlayError::Full);
        };
        self.serial = serial;
        self.slots[slot] = Some(Playing {
            owner,
            wind: None,
            serial: self.serial,
            seed,
            angle: 0.,
            start: self.clock,
            position,
            sources,
            emitting: true,
            live: 0,
        });
        self.stats.playing += 1;
        self.emit(slot);
        Ok(VfxHandle {
            world: self.id,
            slot,
            serial: self.serial,
        })
    }
    fn get(&mut self, h: VfxHandle) -> Option<&mut Playing> {
        if h.world != self.id {
            return None;
        }
        self.slots
            .get_mut(h.slot)?
            .as_mut()
            .filter(|s| s.serial == h.serial)
    }
    pub fn set_transform(&mut self, h: VfxHandle, position: Point) -> bool {
        if !position.iter().all(|v| v.is_finite()) {
            return false;
        }
        let Some(s) = self.get(h) else { return false };
        s.position = position;
        true
    }
    /// Apply a local wind to batches born this tick and future ticks. Older
    /// trajectories retain their launch parameters even during abrupt gusts.
    pub fn set_wind(&mut self, h: VfxHandle, wind: Point) -> bool {
        if !wind.iter().all(|v| v.abs() <= 1.0e8) {
            return false;
        }
        let Some(s) = self.get(h) else {
            return false;
        };
        s.wind = Some(wind);
        for b in self
            .births
            .iter_mut()
            .rev()
            .take_while(|b| b.tick == self.clock)
        {
            if b.slot == h.slot {
                b.wind = wind;
            }
        }
        true
    }
    /// Rotate a projected footprint or sprite about its surface normal.
    pub fn set_angle(&mut self, h: VfxHandle, radians: f32) -> bool {
        if !radians.is_finite() {
            return false;
        }
        let Some(s) = self.get(h) else { return false };
        s.angle = radians;
        true
    }
    /// Stop emission. Previously born particles and trails fade naturally.
    pub fn stop(&mut self, h: VfxHandle) -> bool {
        let Some(s) = self.get(h) else { return false };
        s.emitting = false;
        self.release(h.slot);
        true
    }
    pub fn cancel_owner(&mut self, owner: u64) {
        self.births.retain(|b| {
            if self.slots[b.slot].as_ref().unwrap().owner != owner {
                return true;
            }
            self.stats.particles -= b.count;
            self.stats.decals -=
                u32::from(self.library.sources[b.source].emitter.kind == Kind::Decal);
            false
        });
        for i in 0..self.slots.len() {
            if let Some(s) = &mut self.slots[i]
                && s.owner == owner
            {
                s.live = 0;
                s.emitting = false;
                self.release(i);
            }
        }
        self.stats.batches = self.births.len();
    }
    pub fn clear(&mut self) {
        self.slots.fill_with(|| None);
        self.tracks.fill(None);
        self.births.clear();
        self.stats = VfxStats::default();
    }
    fn release(&mut self, i: usize) {
        if self.slots[i]
            .as_ref()
            .is_some_and(|s| !s.emitting && s.live == 0)
        {
            self.stats.playing -= 1;
            let start = i * self.ribbons_per_slot;
            self.tracks[start..start + self.ribbons_per_slot].fill(None);
            self.slots[i] = None;
        }
    }
    fn emit(&mut self, i: usize) {
        let s = self.slots[i].as_mut().unwrap();
        let age = self.clock - s.start;
        s.emitting = false;
        let mut track = i * self.ribbons_per_slot;
        for source in s.sources.clone() {
            let e = &self.library.sources[source].emitter;
            let ribbon = track;
            track += usize::from(e.kind == Kind::Ribbon);
            let Some(elapsed) = age.checked_sub(e.delay as u64) else {
                s.emitting = true;
                continue;
            };
            s.emitting |= e.interval != 0;
            if elapsed != 0 && (e.interval == 0 || !elapsed.is_multiple_of(e.interval as u64)) {
                continue;
            }
            let end = offset(s.position, e.offset);
            let position = if e.kind == Kind::Ribbon {
                let Some(last) = self.tracks[ribbon].replace(end) else {
                    continue;
                };
                if end == last {
                    continue;
                }
                last
            } else {
                end
            };
            let n = if self.births.len() == self.capacity.batches {
                0
            } else {
                e.count.min(self.capacity.particles - self.stats.particles)
            };
            self.stats.dropped += u64::from(e.count - n);
            if n == 0 {
                continue;
            }
            self.stats.particles += n;
            self.stats.decals += u32::from(e.kind == Kind::Decal);
            self.births.push(Birth {
                source,
                wind: s.wind.unwrap_or(e.wind),
                slot: i,
                tick: self.clock,
                seed: s.seed
                    ^ (age as u32).wrapping_mul(0x9e3779b9)
                    ^ (source as u32).wrapping_mul(0x85ebca6b),
                count: n,
                position,
                end,
            });
            s.live += 1;
        }
        self.stats.batches = self.births.len();
        self.release(i);
    }
    /// Call once per simulation tick, after setting tracked positions.
    pub fn tick(&mut self) {
        self.clock += 1;
        self.births.retain(|b| {
            let e = &self.library.sources[b.source].emitter;
            if self.clock - b.tick < u64::from(e.lifetime) {
                return true;
            }
            self.stats.particles -= b.count;
            self.stats.decals -= u32::from(e.kind == Kind::Decal);
            self.slots[b.slot].as_mut().unwrap().live -= 1;
            false
        });
        self.stats.batches = self.births.len();
        for i in 0..self.slots.len() {
            if self.slots[i].as_ref().is_some_and(|s| s.emitting) {
                self.emit(i)
            } else {
                self.release(i)
            }
        }
    }
    pub fn batches(&self) -> impl ExactSizeIterator<Item = Batch<'_>> {
        self.births.iter().map(|b| {
            let source = &self.library.sources[b.source];
            let e = &source.emitter;
            let delta = (self.clock - b.tick) as f32;
            let position = if e.local {
                offset(self.slots[b.slot].as_ref().unwrap().position, e.offset)
            } else {
                b.position
            };
            Batch {
                emitter: e,
                wind: b.wind,
                angle: self.slots[b.slot].as_ref().unwrap().angle,
                sprite: &source.sprite,
                seed: b.seed,
                count: b.count,
                age: delta * self.seconds,
                fraction: delta / e.lifetime as f32,
                position,
                end: b.end,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn library(emitters: Vec<Emitter>) -> Result<VfxLibrary, VfxError> {
        let asset = VfxAsset {
            atlas: "sheet".into(),
            sprites: BTreeMap::from([(
                "dot".into(),
                Sprite {
                    rect: [0., 0., 1., 1.],
                    frames: 3,
                },
            )]),
            effects: BTreeMap::from([("play".into(), VfxDefinition { emitters })]),
        };
        VfxLibrary::from_json(&serde_json::to_vec(&asset).unwrap())
    }
    fn world(e: Emitter, limit: u32) -> VfxWorld {
        VfxWorld::new(
            Arc::new(library(vec![e]).unwrap()),
            VfxCapacity {
                instances: 1,
                batches: 4,
                particles: limit,
            },
            60.try_into().unwrap(),
        )
    }
    fn basic() -> Emitter {
        Emitter {
            sprite: "dot".into(),
            ..Default::default()
        }
    }
    #[test]
    fn validated_once_on_import() {
        assert!(library(vec![Emitter::default()]).is_err());
        assert!(
            library(vec![Emitter {
                kind: Kind::Decal,
                normal: [0.; 3],
                ..basic()
            }])
            .is_err()
        );
        assert!(
            library(vec![Emitter {
                kind: Kind::Ribbon,
                ..basic()
            }])
            .is_err()
        );
        assert!(
            library(vec![Emitter {
                lifetime: 0,
                ..basic()
            }])
            .is_err()
        );
        let lib = library(vec![basic()]).unwrap();
        assert!(lib.validate_atlas("sheet", [3, 1]).is_ok());
        assert!(lib.validate_atlas("sheet", [2, 1]).is_err());
        assert!(lib.validate_atlas("missing", [8, 1]).is_err());
    }
    #[test]
    fn optional_cues_only_skip_transient_pressure() {
        let mut w = world(basic(), 1);
        assert!(w.play_optional("play", 1, [0.; 3], 0).unwrap().is_some());
        assert_eq!(w.play_optional("play", 2, [0.; 3], 0), Ok(None));
        assert_eq!(w.stats().rejected, 1);
        assert_eq!(
            w.play_optional("absent", 3, [0.; 3], 0),
            Err(PlayError::UnknownEffect)
        );
        w.clear();
        w.tick();
        assert_eq!(w.stats().playing, 0);
        w.serial = u64::MAX;
        assert_eq!(
            w.play_optional("play", 2, [0.; 3], 0),
            Err(PlayError::Exhausted)
        );
    }
    #[test]
    fn wind_is_frozen_at_birth_and_stale_handles_cannot_redirect_it() {
        let mut w = world(
            Emitter {
                interval: 1,
                lifetime: 10,
                ..basic()
            },
            4,
        );
        let h = w.play("play", 0, [0.; 3], 0).unwrap();
        assert!(w.set_wind(h, [1.; 3]));
        w.tick();
        assert!(w.set_wind(h, [2.; 3]));
        assert!(!w.set_wind(h, [f32::NAN; 3]));
        w.tick();
        assert_eq!(
            w.batches().map(|b| b.wind).collect::<Vec<_>>(),
            [[1.; 3], [2.; 3], [2.; 3]]
        );
        w.clear();
        assert!(!w.set_wind(h, [0.; 3]));
    }
    #[test]
    fn limited_delayed_emission_stops_and_reuses_slot() {
        let mut w = world(
            Emitter {
                delay: 1,
                interval: 2,
                count: 4,
                lifetime: 3,
                local: true,
                ..basic()
            },
            5,
        );
        let h = w.play("play", 17, [1.; 3], 3).unwrap();
        assert!(w.batches().next().is_none());
        assert_eq!(w.play("play", 4, [0.; 3], 0), Err(PlayError::Full));
        w.tick();
        assert!(w.set_transform(h, [2.; 3]));
        let seed = w.batches().next().unwrap().seed;
        w.tick();
        w.tick();
        let mut b = w.batches();
        let one = b.next().unwrap();
        assert_eq!((one.seed, one.position, one.count), (seed, [2.; 3], 4));
        assert_eq!(b.next().unwrap().count, 1);
        drop(b);
        assert_eq!(w.stats().dropped, 3);
        w.stop(h);
        w.tick();
        assert_eq!(w.stats().particles, 1);
        w.tick();
        w.tick();
        assert_eq!(w.stats().playing, 0);
        let h2 = w.play("play", 17, [1.; 3], 3).unwrap();
        assert!(!w.stop(h));
        w.tick();
        assert_eq!(w.batches().next().unwrap().seed, seed);
        w.clear();
        assert!(!w.stop(h2));
    }
    #[test]
    fn world_and_overlay_handles_cannot_alias() {
        let mut a = world(basic(), 1);
        let mut b = world(basic(), 1);
        let h = a.play("play", 0, [0.; 3], 0).unwrap();
        let other = b.play("play", 0, [0.; 3], 0).unwrap();
        assert_ne!(h, other);
        assert!(!a.set_transform(other, [1.; 3]));
        assert!(!b.stop(h));
    }
    #[test]
    fn delayed_ribbons_keep_their_own_track_across_slot_reuse() {
        let ribbon = |delay, offset| Emitter {
            kind: Kind::Ribbon,
            interval: 1,
            lifetime: 1,
            delay,
            offset: [offset, 0., 0.],
            ..basic()
        };
        let lib = library(vec![ribbon(1, 10.), ribbon(0, 0.)]).unwrap();
        let mut w = VfxWorld::new(
            Arc::new(lib),
            VfxCapacity {
                instances: 2,
                ..Default::default()
            },
            60.try_into().unwrap(),
        );
        let a = w.play("play", 1, [0.; 3], 1).unwrap();
        let b = w.play("play", 2, [5.; 3], 2).unwrap();
        w.set_transform(a, [1.; 3]);
        w.set_transform(b, [6.; 3]);
        w.tick();
        assert_eq!(
            w.batches().map(|b| b.position[0]).collect::<Vec<_>>(),
            [0., 5.]
        );
        w.cancel_owner(1);
        let c = w.play("play", 3, [30.; 3], 3).unwrap();
        w.set_transform(c, [31.; 3]);
        w.set_transform(b, [7.; 3]);
        w.tick();
        assert_eq!(
            w.batches()
                .map(|b| (b.position[0], b.end[0]))
                .collect::<Vec<_>>(),
            [(30., 31.), (16., 17.), (6., 7.)]
        );
        w.clear();
        w.play("play", 4, [20.; 3], 4).unwrap();
        assert_eq!(w.batches().len(), 0);
    }

    #[test]
    fn moving_trail_retains_its_previous_point_until_cancelled() {
        let mut w = world(
            Emitter {
                kind: Kind::Ribbon,
                interval: 1,
                ..basic()
            },
            30,
        );
        let h = w.play("play", 5, [0.; 3], 1).unwrap();
        w.tick();
        assert_eq!(w.stats().particles, 0);
        w.set_transform(h, [1.; 3]);
        w.tick();
        for _ in 0..2 {
            let b = w.batches().next().unwrap();
            assert_eq!((b.position, b.end), ([0.; 3], [1.; 3]));
        }
        w.cancel_owner(1);
        assert_eq!(w.stats().particles, 1);
        w.cancel_owner(5);
        assert_eq!(w.stats(), VfxStats::default());
    }
}
