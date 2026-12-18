//! A prepared weather timeline sampled at absolute time and position.
//! The game owns the clocks. Streaming, draws and queries never advance them.
#![forbid(unsafe_code)]

mod celestial;
mod clock;
pub mod sky;
pub mod water;
mod weather;
mod wind;

use celestial::Orbit;
pub use celestial::{Site, Sun};
pub use clock::{DAY, Pace, SECOND, Time};
use sashiko_math::{Vec2, Vec3};
use weather::smooth;
pub use weather::{Front, RainBand, Region, Weather};
pub use wind::{Channel, Gust, PreparedPoints, WindField, WindSettings, WindSource};

#[derive(Debug, Clone, Copy)]
pub struct Keyframe {
    /// Absolute units of the weather clock.
    pub at: u64,
    pub weather: Weather,
}

/// Temporarily blend to a target and back into the still-running timeline.
#[derive(Debug, Clone, Copy)]
pub struct WeatherEvent {
    pub start: u64,
    pub end: u64,
    pub fade: u64,
    pub target: Weather,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Settings {
    pub seed: u32,
    pub site: Site,
    pub wind: WindSettings,
    pub rain_band: Option<RainBand>,
    pub region: Option<Region>,
    pub event: Option<WeatherEvent>,
}

#[derive(Debug)]
pub struct Environment {
    keys: Box<[Keyframe]>,
    settings: Settings,
    orbit: Orbit,
}

/// A fixed-size value. Keep one per simulated instant, or evaluate any past
/// instant directly. A renderer separately retains its last displayed state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Snapshot {
    pub time: Time,
    pub sun: Sun,
    pub background: Weather,
    pub cloud_offset_m: Vec2,
    pub front: Front,
    pub wind: WindField,
    region: Option<Region>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Sample {
    /// Local atmospheric and surface conditions, including the regional wind inputs.
    pub weather: Weather,
    /// Wind after gusts, turbulence, height, terrain and local sources, m/s.
    pub velocity: Vec3,
}

/// Linear mix targets at the listener. The host selects sources, smoothing and buses.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ambience {
    pub rain: f32,
    pub wind: f32,
}

impl Sample {
    /// Open sky is 1. A sheltered listener still hears nearby rain and wind.
    pub fn ambience(&self, exposure: f32) -> Ambience {
        let open = exposure.clamp(0., 1.);
        Ambience {
            rain: (self.weather.rain_mm_h / 24.).clamp(0., 1.).sqrt() * (0.26 + 0.74 * open),
            wind: (self.velocity.dot(self.velocity).sqrt() / 12.).clamp(0., 1.)
                * (0.15 + 0.85 * open),
        }
    }
}

impl Environment {
    /// Prepare once. Keys must be strictly ordered. Values outside the track
    /// hold the first or last key, while spatial motion continues.
    pub fn new(settings: Settings, keys: impl Into<Box<[Keyframe]>>) -> Result<Self, &'static str> {
        let orbit = Orbit::new(settings.site)?;
        let keys = keys.into();
        if keys.is_empty()
            || keys.windows(2).any(|pair| pair[0].at >= pair[1].at)
            || keys.iter().any(|k| !k.weather.valid())
        {
            return Err("invalid or unordered weather timeline");
        }
        if !settings.wind.valid()
            || settings.rain_band.is_some_and(|b| !b.valid())
            || settings.region.is_some_and(|r| !r.valid())
        {
            return Err("invalid spatial weather settings");
        }
        if let Some(e) = settings.event
            && (!e.target.valid()
                || e.start >= e.end
                || e.fade == 0
                || e.fade > (e.end - e.start) / 2)
        {
            return Err("invalid weather event");
        }
        Ok(Self {
            settings,
            keys,
            orbit,
        })
    }

    fn weather_at(&self, t: u64) -> Weather {
        let i = self.keys.partition_point(|k| k.at <= t);
        let a = self.keys[i.saturating_sub(1)];
        let mut w = a.weather;
        if i != 0
            && let Some(b) = self.keys.get(i)
        {
            let fraction = (t - a.at) as f64 / (b.at - a.at) as f64;
            w = w.blend(b.weather, smooth(fraction as f32));
        }
        if let Some(e) = self.settings.event
            && (e.start..e.end).contains(&t)
        {
            let weight = (t - e.start).min(e.end - t) as f64 / e.fade as f64;
            w = w.blend(e.target, smooth(weight as f32));
        }
        w
    }

    pub fn snapshot(&self, time: Time) -> Snapshot {
        let s = self.settings;
        let background = self.weather_at(time.weather);
        Snapshot {
            time,
            sun: self.orbit.at(time.solar),
            background,
            wind: WindField::new(s.wind, time, background, s.seed),
            front: s.rain_band.map(|b| b.at(time)).unwrap_or_default(),
            region: s.region,
            cloud_offset_m: s.wind.aloft * (time.wind as f64 / SECOND as f64) as f32,
        }
    }
}

impl Snapshot {
    /// Local weather without evaluating wind gusts, eddies or terrain deflection.
    #[inline]
    pub fn weather_at(&self, position: Vec3) -> Weather {
        self.background.local(position, self.region, self.front)
    }

    /// Right-handed Y-up world positions, in metres. No camera or tile origin.
    #[inline]
    pub fn sample(&self, position: Vec3) -> Sample {
        Sample {
            weather: self.weather_at(position),
            velocity: self.wind.sample(position),
        }
    }

    /// Sample absolute positions in order. A length mismatch leaves the output untouched.
    pub fn sample_many(
        &self,
        positions: &[Vec3],
        output: &mut [Sample],
    ) -> Result<(), &'static str> {
        if positions.len() != output.len() {
            return Err("one output per position required");
        }
        for (&p, value) in positions.iter().zip(output) {
            *value = self.sample(p);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
