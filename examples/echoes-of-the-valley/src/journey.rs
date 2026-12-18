//! A checkpoint restarts the hero's clock but preserves the world's clocks.
use crate::{Game, Progress, weather::Playback};
use sashiko::save::SaveData;
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Journey {
    pub progress: Progress,
    pub weather: Playback,
}

impl Journey {
    pub fn checkpoint(game: &Game) -> Self {
        Self {
            progress: game.progress,
            weather: game.weather.playback().resume(game.clock),
        }
    }
}

impl SaveData for Journey {
    const VERSION: u32 = 2;

    fn migrate(version: u32, data: serde_json::Value) -> io::Result<Self> {
        // Version 1 recorded progress only. Keep it and start at the usual morning.
        if version != Progress::VERSION {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unknown valley checkpoint",
            ));
        }
        Ok(Self {
            progress: serde_json::from_value(data)?,
            weather: Playback::default(),
        })
    }

    fn validate(&self) -> io::Result<()> {
        self.progress.validate()?;
        self.weather.validate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_only_and_current_checkpoints_resume_at_the_expected_time() {
        let progress = Progress {
            bridge: true,
            checkpoint: 4,
            ..Default::default()
        };
        let old = Journey::migrate(1, serde_json::to_value(progress).unwrap()).unwrap();
        old.validate().unwrap();
        assert_eq!(old.progress, progress);
        assert_eq!(old.weather, Playback::default());
        assert!(Journey::migrate(0, serde_json::Value::Null).is_err());
        let mut game = Game::new(progress);
        game.clock = 17_209;
        let checkpoint = Journey::checkpoint(&game);
        let bytes = serde_json::to_vec(&checkpoint).unwrap();
        let loaded: Journey = serde_json::from_slice(&bytes).unwrap();
        loaded.validate().unwrap();
        let weather = crate::weather::ValleyWeather::new(loaded.weather);
        assert_eq!(loaded.progress, progress);
        assert_eq!(weather.at(0), game.environment());
        assert_eq!(weather.at(611), game.weather.at(game.clock + 611));
        let mut bad = serde_json::to_value(loaded).unwrap();
        bad["weather"]["step"] = 60_001.into();
        assert!(
            serde_json::from_value::<Journey>(bad)
                .unwrap()
                .validate()
                .is_err()
        );
    }
}
