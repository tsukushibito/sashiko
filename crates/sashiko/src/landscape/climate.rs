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
