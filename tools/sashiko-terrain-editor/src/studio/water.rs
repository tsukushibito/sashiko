//! Explicit editor publication. The checkpoint is local to this case and
//! requires both its reviewed base and the exact cooked water revision.
use super::*;
use sashiko::environment::water::WaterCheckpoint;
use sashiko_world_review_core::storage;
use serde::{Deserialize, Serialize};

const FILE: &str = "water.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Saved {
    pub(super) base: String,
    pub(super) hour: usize,
    pub(super) rain: usize,
    pub(super) wind: usize,
    pub(super) wind_clock: u64,
    pub(super) paused: bool,
    pub(super) water: WaterCheckpoint,
    // Eased display values lag a rapid rain or dry-down by several ticks.
    // Keep them when resuming a paused shot. Rain particles are transient.
    pub(super) surface: Vec<[u8; 2]>,
}
impl Saved {
    pub(super) fn capture(e: &Editor, s: &Stage) -> Self {
        Self {
            base: e.review.data().base.to_string(),
            hour: e.hour,
            rain: e.rain,
            wind: e.wind,
            wind_clock: s.rt.snapshot.time.wind,
            paused: e.paused,
            water: s.rt.weather.water.checkpoint().clone(),
            surface: s.rt.weather.soil.iter().map(|p| [p[3], p[2]]).collect(),
        }
    }

    pub(super) fn save(&self, review: &TerrainReview) -> Result<()> {
        storage::atomic(&review.folder().join(FILE), &serde_json::to_vec(self)?)?;
        Ok(())
    }

    pub(super) fn open(review: &TerrainReview) -> Result<Option<Self>> {
        let path = review.folder().join(FILE);
        if !path.try_exists()? {
            return Ok(None);
        }
        let saved: Self = storage::read(&path)?;
        if saved.base != review.data().base.to_string() {
            return Ok(None);
        }
        if saved.hour >= HOURS.len()
            || saved.wind >= WIND.len()
            || saved.rain >= RAIN.len()
            || saved.surface.len()
                != review
                    .cook()
                    .hydrology()
                    .ok_or("missing drainage")?
                    .cells()
                    .len()
            || saved.wind_clock > u64::MAX - SECOND
            || saved.water.time() > u64::MAX - u64::from(lab::STEP) * SECOND
        {
            return Err("保存した水の時刻・気象または地表のサイズが不正です".into());
        }
        Ok(Some(saved))
    }
}

impl Editor {
    pub(super) fn resume(&mut self, s: &mut Stage) -> Result<()> {
        let Some(saved) = Saved::open(&self.review)? else {
            return Ok(());
        };
        let water =
            s.rt.materials
                .frame_pixels_mut(s.rt.handles[geometry::SOIL], "water")?;
        s.rt.weather.water.restore(&saved.water)?;
        s.rt.weather.resume(water, &saved.surface);
        self.hour = saved.hour;
        self.wind = saved.wind;
        self.rain = saved.rain;
        self.paused = saved.paused;
        s.rt.snapshot.time.wind = saved.wind_clock;
        self.message = "保存した水と天候を復元しました".to_owned();
        Ok(())
    }
}
