//! Project time and weather shared by a published landscape and its preview.
use crate::{
    environment::{DAY, Site, Time, Weather},
    terrain::Daylight,
};

#[derive(Default, Clone, Copy)]
pub struct Climate(pub Option<Daylight>);
impl Climate {
    pub fn settings(self) -> crate::environment::Settings {
        let site = self.0.map_or_else(Site::default, |d| Site {
            latitude_deg: d.latitude_deg.into(),
            north_deg: d.north_deg.into(),
            ..Default::default()
        });
        crate::environment::Settings {
            site,
            ..Default::default()
        }
    }
    pub fn on_date(self, mut t: Time) -> Time {
        if let Some(d) = self.0 {
            t.solar = u64::from(d.day.saturating_sub(1)) * DAY + t.solar % DAY;
        }
        t
    }
    fn rain_weight(rain_mm_h: f32) -> f32 {
        (rain_mm_h / 25.).clamp(0., 1.)
    }
    /// The zenith optical depth is independent of cloud altitude or thickness.
    /// A rain front gradually replaces the thin fair-weather layer.
    #[cfg(any(test, all(windows, feature = "terrain-rendering")))]
    pub(super) fn cloud_extinction(self, rain_mm_h: f32) -> f32 {
        const RAIN: f32 = 0.048;
        let Some(d) = self.0 else {
            return RAIN;
        };
        let dry = d.cloud_optical_depth / d.cloud_depth_m;
        dry + (RAIN - dry) * Self::rain_weight(rain_mm_h)
    }
    /// Preserve the rain intensity, gusts and drying cycle supplied by the game.
    pub fn weather(self, mut w: Weather) -> Weather {
        if let Some(d) = self.0 {
            let wet = Self::rain_weight(w.rain_mm_h);
            w.cloud_cover = d.cloud_cover + (0.93 - d.cloud_cover) * wet;
            w.cloud_base_m = d.cloud_base_m;
            w.cloud_depth_m = d.cloud_depth_m;
            w.extinction_per_m = d.haze_per_km * 0.001 + wet * 0.0023;
        }
        w
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rain_blends_cover_and_extinction_without_changing_the_rain_rate() {
        for depth in [150., 403.] {
            let climate = Climate(Some(Daylight {
                latitude_deg: 34.8,
                north_deg: 198.,
                day: 144,
                minute: 515,
                cloud_cover: 0.39,
                cloud_base_m: 1460.,
                cloud_depth_m: depth,
                cloud_optical_depth: 1.62,
                wind_mps: 6.85,
                haze_per_km: 0.59,
                haze_height_m: 223.,
                compensation_ev: 0.518,
            }));
            let dry = climate.cloud_extinction(0.);
            assert!((dry * depth - 1.62).abs() < 1e-6);
            for (rain, weight) in [(0., 0.), (12.5, 0.5), (24., 0.96), (90., 1.)] {
                let w = climate.weather(Weather {
                    rain_mm_h: rain,
                    ..Weather::default()
                });
                assert_eq!(w.rain_mm_h, rain);
                assert_eq!(w.cloud_depth_m, depth);
                assert!((w.cloud_cover - (0.39 + 0.54 * weight)).abs() < 1e-6);
                let extinction = climate.cloud_extinction(w.rain_mm_h);
                assert!((extinction - (dry * (1. - weight) + 0.048 * weight)).abs() < 1e-6);
            }
        }
    }
}
