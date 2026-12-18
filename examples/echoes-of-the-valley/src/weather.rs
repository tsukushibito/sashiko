//! The valley owns this day's choreography. The engine has no knowledge of it.
use sashiko::{
    environment::{
        Channel, DAY, Environment, Gust, Keyframe, Pace, RainBand, Region, SECOND, Settings, Site,
        Snapshot, Time, Weather, WindSettings,
    },
    math::Vec2,
};
use serde::{Deserialize, Serialize};
use std::{ffi::OsString, io};

mod inspect;
pub(crate) use inspect::diagnostics;
#[cfg(all(windows, feature = "visual-qa"))]
pub(crate) use inspect::observation;

const HZ: u64 = 60;
const STEP: u64 = SECOND / HZ;
const INTERVAL: u64 = 20 * SECOND;
const HOURS: [u64; 7] = [360, 480, 660, 780, 840, 960, 1050]; // local solar minutes
const CYCLE: u64 = 240 * SECOND;
const END: u64 = INTERVAL * (HOURS.len() as u64 - 1);

#[cfg(any(test, all(windows, feature = "desktop")))]
pub(crate) const CLEAR_SUN_LUX: f32 = 90_000.;

/// Evaluate the same authored sky for diagnostics and drawing.
pub(crate) fn sky() -> &'static sashiko::environment::sky::PreparedSky {
    use sashiko::environment::sky::{Band, Moon, PreparedSky, Sky};
    static SKY: std::sync::OnceLock<PreparedSky> = std::sync::OnceLock::new();
    SKY.get_or_init(|| {
        Sky {
            moons: vec![Moon::default()],
            milky_way: vec![Band::default()],
            ..Sky::default()
        }
        .prepare()
        .expect("valley sky")
    })
}
pub(crate) fn direct_lux(s: &Snapshot) -> f32 {
    if s.sun.direction.y() > 0. {
        sky().at(s).direct_lux
    } else {
        0.
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Preset {
    #[default]
    Day,
    Cycle,
    Calm,
    Steady,
    Gust,
    Clear,
    Overcast,
    Rain,
    AfterRain,
}

/// Store the recipe and its integer offsets, never a camera-dependent sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playback {
    preset: Preset,
    seed: u32,
    start: u64,
    wind_start: u64,
    step: u32,
}

impl Default for Playback {
    fn default() -> Self {
        // Interactive play begins at 09:30. Ten times longer than the test
        // sequence, with the very same wind speed in metres per second.
        Self {
            start: 30 * SECOND,
            step: 100,
            ..Self::day()
        }
    }
}

impl Playback {
    pub(crate) const fn day() -> Self {
        Self {
            preset: Preset::Day,
            seed: 42,
            start: 0,
            wind_start: 0,
            step: STEP as u32,
        }
    }

    pub(crate) fn validate(&self) -> io::Result<()> {
        if (self.preset != Preset::Cycle && self.start > END) || self.step > 60_000 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid valley weather clock",
            ));
        }
        Ok(())
    }

    pub(crate) fn parse(args: &[OsString]) -> Result<Option<Self>, Box<dyn std::error::Error>> {
        let value = |key: &str| -> Result<Option<&str>, &'static str> {
            let mut indices = args.iter().enumerate().filter(|(_, a)| *a == key);
            let Some((index, _)) = indices.next() else {
                return Ok(None);
            };
            if indices.next().is_some() {
                return Err("duplicate weather option");
            }
            Ok(Some(
                args.get(index + 1)
                    .and_then(|v| v.to_str())
                    .ok_or("missing weather option value")?,
            ))
        };
        let profile = value("--weather")?;
        let tick = value("--weather-tick")?;
        let clock = value("--weather-at")?;
        let rate = value("--weather-speed")?;
        let seed = value("--weather-seed")?;
        if [profile, tick, clock, rate, seed]
            .iter()
            .all(Option::is_none)
        {
            return Ok(None);
        }
        let preset = match profile.unwrap_or("day") {
            "day" => Preset::Day,
            "cycle" => Preset::Cycle,
            "calm" => Preset::Calm,
            "steady" => Preset::Steady,
            "gust" => Preset::Gust,
            "clear" => Preset::Clear,
            "overcast" => Preset::Overcast,
            "rain" => Preset::Rain,
            "after-rain" => Preset::AfterRain,
            _ => {
                return Err(
                    "expected --weather day|cycle|calm|steady|gust|clear|overcast|rain|after-rain"
                        .into(),
                );
            }
        };
        if clock.is_some() && tick.is_some() {
            return Err("select --weather-tick or --weather-at".into());
        }
        let start = if let Some(s) = clock {
            let (h, m) = s.split_once(':').ok_or("expected --weather-at HH:MM")?;
            let minutes: u32 = m.parse()?;
            let hours: u32 = h.parse()?;
            if preset == Preset::Cycle {
                if hours >= 24 || minutes >= 60 {
                    return Err("expected solar time 00:00 to 23:59".into());
                }
                (u64::from(hours * 60 + minutes) * CYCLE).div_ceil(1440)
            } else {
                if hours > 17 || minutes >= 60 {
                    return Err("expected solar time 06:00 to 17:30".into());
                }
                let t = u64::from(hours * 60 + minutes);
                let i = HOURS
                    .windows(2)
                    .position(|a| (a[0]..=a[1]).contains(&t))
                    .ok_or("expected solar time 06:00 to 17:30")?;
                i as u64 * INTERVAL + ((t - HOURS[i]) * INTERVAL).div_ceil(HOURS[i + 1] - HOURS[i])
            }
        } else {
            let first = match preset {
                Preset::Day => 0,
                Preset::Cycle => 60 * HZ,
                _ => 30 * HZ,
            };
            tick.map(str::parse::<u64>)
                .transpose()?
                .unwrap_or(first)
                .checked_mul(STEP)
                .ok_or("weather tick overflow")?
        };
        let speed = rate.unwrap_or("1").parse::<f64>()?;
        if !(0.0..=60.).contains(&speed) {
            return Err("weather speed must be 0..60".into());
        }
        let step = (speed * STEP as f64).round() as u32;
        if step == 0 && speed != 0. {
            return Err("weather speed below clock resolution".into());
        }
        let plan = Self {
            preset,
            seed: seed
                .map(str::parse)
                .transpose()?
                .unwrap_or(Self::day().seed),
            start,
            wind_start: start,
            step,
        };
        plan.validate()?;
        Ok(Some(plan))
    }

    pub fn resume(self, tick: u64) -> Self {
        let time = Time {
            weather: self.start,
            wind: self.wind_start,
            ..Default::default()
        }
        .after(
            tick,
            Pace {
                weather: self.step,
                wind: if self.step == 0 {
                    0
                } else {
                    Pace::REALTIME_60HZ.wind
                },
                ..Default::default()
            },
        );
        Self {
            start: if self.preset == Preset::Cycle {
                time.weather
            } else {
                time.weather.min(END)
            },
            wind_start: time.wind,
            ..self
        }
    }

    fn time(self, tick: u64) -> Time {
        let t = self.resume(tick);
        if self.preset == Preset::Cycle {
            return Time {
                solar: (79 * DAY).saturating_add(t.start.saturating_mul(DAY / CYCLE)),
                weather: t.start % CYCLE,
                wind: t.wind_start,
            };
        }
        let i = (t.start / INTERVAL).min(HOURS.len() as u64 - 2) as usize;
        let a = HOURS[i] * 60 * SECOND;
        let span = (HOURS[i + 1] - HOURS[i]) * 60 * SECOND;
        let solar = 79 * DAY + a + (t.start - i as u64 * INTERVAL) * span / INTERVAL;
        Time {
            solar,
            weather: t.start,
            wind: t.wind_start,
        }
    }
}

pub struct ValleyWeather {
    plan: Playback,
    environment: Environment,
}

impl Default for ValleyWeather {
    fn default() -> Self {
        Self::new(Playback::default())
    }
}

impl ValleyWeather {
    pub fn new(plan: Playback) -> Self {
        let fixed_wind = matches!(plan.preset, Preset::Calm | Preset::Steady);
        let settings = Settings {
            seed: plan.seed,
            site: Site {
                latitude_deg: -35.5,
                ..Default::default()
            },
            wind: WindSettings {
                gust: Gust {
                    direction: Vec2::new(1., 0.42),
                    wavelength_m: 108.,
                    period_s: 12,
                },
                channel: (!fixed_wind).then_some(Channel {
                    center: Vec2::new(0., 35.),
                    radius_m: 155.,
                    axis: Vec2::new(0.2, 1.),
                    along: 1.2,
                    across: 0.56,
                }),
                shear: if fixed_wind { 0. } else { 0.35 },
                aloft: match plan.preset {
                    Preset::Calm => Vec2::ZERO,
                    Preset::Steady => Vec2::new(5., 0.),
                    _ => Vec2::new(2.6, 0.84),
                },
                ..Default::default()
            },
            rain_band: (plan.preset == Preset::Day).then_some(RainBand {
                origin: Vec2::new(-1920., 0.),
                velocity: Vec2::new(24., 0.),
                half_width_m: 325.,
                extra_cover: 0.28,
            }),
            region: Some(Region {
                center: Vec2::new(55., 90.),
                radius_m: 126.,
                temperature_delta_c: -1.4,
                humidity_delta: 0.06,
                extra_extinction_per_m: 0.0006,
            }),
            ..Default::default()
        };
        let mut track = day();
        if plan.preset != Preset::Day {
            let w = match plan.preset {
                Preset::Overcast => track[3].weather,
                Preset::Rain => Weather {
                    cloud_cover: 0.98,
                    ..track[4].weather
                },
                Preset::AfterRain => track[5].weather,
                Preset::Calm => Weather {
                    wind: Vec2::ZERO,
                    gust_mps: 0.,
                    turbulence_mps: 0.,
                    ..track[1].weather
                },
                Preset::Steady => Weather {
                    wind: Vec2::new(5., 0.),
                    gust_mps: 0.,
                    turbulence_mps: 0.,
                    ..track[1].weather
                },
                Preset::Gust => Weather {
                    gust_mps: 9.,
                    ..track[1].weather
                },
                _ => track[1].weather,
            };
            for key in &mut track {
                key.weather = w;
            }
        }
        Self {
            plan,
            environment: Environment::new(settings, track).expect("authored valley forecast"),
        }
    }
    pub fn playback(&self) -> Playback {
        self.plan
    }
    pub fn at(&self, tick: u64) -> Snapshot {
        self.environment.snapshot(self.plan.time(tick))
    }
}

fn day() -> [Keyframe; 7] {
    // Temperature, RH, pressure, cloud cover, rain potential, mist,
    // baseline moisture, horizontal wind, gust strength and eddy strength.
    let keys = [
        (
            10.,
            0.95,
            101500.,
            0.36,
            0.,
            0.0070,
            0.32,
            [0.5, 0.1],
            0.3,
            0.07,
        ),
        (
            16.,
            0.62,
            101400.,
            0.30,
            0.,
            0.0005,
            0.16,
            [1.6, 0.5],
            1.2,
            0.18,
        ),
        (
            23.,
            0.47,
            101100.,
            0.55,
            0.,
            0.0005,
            0.09,
            [3.4, 1.1],
            2.3,
            0.38,
        ),
        (
            20.,
            0.76,
            100800.,
            0.74,
            0.,
            0.0015,
            0.12,
            [4.7, 2.1],
            4.7,
            0.77,
        ),
        (
            15.,
            0.98,
            100600.,
            0.70,
            15.,
            0.0042,
            0.84,
            [6.1, 2.9],
            5.3,
            0.96,
        ),
        (
            17.,
            0.87,
            100900.,
            0.55,
            0.,
            0.0023,
            0.72,
            [2.1, 1.6],
            1.8,
            0.32,
        ),
        (
            15.,
            0.73,
            101200.,
            0.38,
            0.,
            0.0009,
            0.49,
            [0.8, -0.3],
            0.6,
            0.12,
        ),
    ];
    std::array::from_fn(|i| {
        let (
            temperature_c,
            humidity,
            pressure_pa,
            cloud_cover,
            rain_mm_h,
            extinction_per_m,
            moisture,
            wind,
            gust_mps,
            turbulence_mps,
        ) = keys[i];
        Keyframe {
            at: i as u64 * INTERVAL,
            weather: Weather {
                temperature_c,
                humidity,
                pressure_pa,
                cloud_cover,
                cloud_base_m: 64.,
                cloud_depth_m: 46.,
                rain_mm_h,
                extinction_per_m,
                moisture,
                wind: wind.into(),
                gust_mps,
                turbulence_mps,
            },
        }
    })
}

#[cfg(test)]
mod tests;
