//! The two meadow stems share a cursor origin. Silent voices keep advancing.
//! Story cues enter from their own downbeat at the next transport pulse.
use super::{Bank, Result};
use crate::{
    Game,
    valley::{ARENA, BELLS, CAMP},
};
use sashiko::audio::{AudioController, BusId, ClipId, MusicTransport, Play, VoiceId};

pub(super) const BEAT: u64 = 28_800;
const BAR: u64 = 4 * BEAT;
const TRANSITION: u32 = 24_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Scene {
    Camp,
    Meadow,
    Listen,
    Guardian,
    Home,
    End,
    Defeat,
}

impl Scene {
    fn gains(self) -> [f32; 2] {
        match self {
            Self::Camp => [1., 0.],
            Self::Meadow => [1., 1.],
            Self::Listen => [0.2, 0.],
            Self::Guardian | Self::Home | Self::End | Self::Defeat => [0., 0.],
        }
    }
    fn for_game(self, g: &Game) -> Self {
        let p = g.progress;
        if p.won {
            Self::End
        } else if g.dead != 0 {
            Self::Defeat
        } else if p.seals == 3 {
            Self::Home
        } else if p.unlocked() && g.near(ARENA, if self == Self::Guardian { 48. } else { 38. }) {
            Self::Guardian
        } else if !p.bridge
            && (g.tune > 0 || g.near(BELLS[1], if self == Self::Listen { 34. } else { 30. }))
        {
            Self::Listen
        } else if g.near(CAMP, if self == Self::Camp { 23. } else { 18. }) {
            Self::Camp
        } else {
            Self::Meadow
        }
    }
}

pub(super) struct Score {
    clock: MusicTransport,
    meadow: [VoiceId; 2],
    guardian: ClipId,
    home: ClipId,
    cue: Option<VoiceId>,
    pub(super) scene: Scene,
}

fn music(at: u64, gain: f32, fade_in: u32) -> Play {
    Play {
        bus: BusId::MUSIC,
        at,
        gain,
        fade_in,
        looping: true,
        ..Default::default()
    }
}

impl Score {
    pub(super) fn prepare(bank: &mut Bank<'_>) -> Result<Self> {
        let hearth = bank.load("hearth", Some(BAR * 56))?;
        let petals = bank.load("petals", Some(BAR * 56))?;
        let guardian = bank.load("guardian", Some(BAR * 20))?;
        let home = bank.load("home", Some(BAR * 24))?;
        let wind = bank.load("wind", Some(38 * 48_000))?;
        Self::start(bank.mixer, [hearth, petals], guardian, home, wind)
    }

    fn start(
        m: &mut AudioController,
        [hearth, petals]: [ClipId; 2],
        guardian: ClipId,
        home: ClipId,
        wind: ClipId,
    ) -> Result<Self> {
        let meadow = [
            m.play(hearth, music(0, 1., 2_400))?,
            m.play(petals, music(0, 0., 0))?,
        ];
        m.play(
            wind,
            Play {
                bus: BusId::AMBIENCE,
                gain: 0.95,
                fade_in: 24_000,
                looping: true,
                ..Default::default()
            },
        )?;
        Ok(Self {
            clock: MusicTransport::new(0, 100_000, 4)?,
            scene: Scene::Camp,
            meadow,
            guardian,
            home,
            cue: None,
        })
    }

    pub(super) fn update(&mut self, m: &mut AudioController, g: &Game) -> Result<()> {
        self.enter(m, self.scene.for_game(g))
    }

    pub(super) fn enter(&mut self, m: &mut AudioController, next: Scene) -> Result<()> {
        if next == self.scene {
            return Ok(());
        }
        let fade = match next {
            Scene::Meadow | Scene::Camp => 72_000,
            Scene::Listen | Scene::Defeat => 9_600,
            _ => TRANSITION,
        };
        let at = self.clock.boundary(m.clock() + 2_400, false);
        let clip = match next {
            Scene::Guardian => Some(self.guardian),
            Scene::Home => Some(self.home),
            _ => None,
        };
        let incoming = if let Some(clip) = clip {
            let start = if next == Scene::Home { at + BEAT } else { at };
            Some(m.play(clip, music(start, 1., 480))?)
        } else {
            None
        };
        if let Some(old) = self.cue {
            m.stop(old, fade)?;
        }
        for (id, gain) in self.meadow.into_iter().zip(next.gains()) {
            m.gain(id, gain, fade)?;
        }
        self.cue = incoming;
        self.scene = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Progress, valley::at};
    use sashiko::{
        audio::{AudioClip, RATE},
        math::Vec3,
    };

    #[test]
    fn crossing_a_threshold_does_not_retrigger_the_music() {
        let mut g = Game::new(Progress::default());
        g.player = at(BELLS[1]) + Vec3::X * 32.;
        assert_eq!(Scene::Meadow.for_game(&g), Scene::Meadow);
        assert_eq!(Scene::Listen.for_game(&g), Scene::Listen);
        g.tune = 180;
        g.player = Vec3::ZERO;
        assert_eq!(Scene::Meadow.for_game(&g), Scene::Listen);
        g.tune = 0;
        g.player = at(ARENA);
        assert_eq!(Scene::Meadow.for_game(&g), Scene::Meadow);
        for j in 0..3 {
            g.progress.blooms.award(j);
        }
        g.progress.bridge = true;
        g.progress.canyon = true;
        assert_eq!(Scene::Meadow.for_game(&g), Scene::Guardian);
        g.player += Vec3::X * 42.;
        assert_eq!(Scene::Guardian.for_game(&g), Scene::Guardian);
        assert_eq!(Scene::Meadow.for_game(&g), Scene::Meadow);
        g.progress.seals = 3;
        assert_eq!(Scene::Guardian.for_game(&g), Scene::Home);
        g.progress.won = true;
        assert_eq!(Scene::Home.for_game(&g), Scene::End);
    }

    #[test]
    fn hidden_stems_keep_time_and_story_cues_wait_for_the_beat() -> Result<()> {
        let (mut m, mut renderer) = AudioController::new(Default::default())?;
        let clip = m.register(AudioClip::mono(&[0.1; 601], RATE)?)?;
        let mut score = Score::start(&mut m, [clip, clip], clip, clip, clip)?;
        let [first, second] = score.meadow;
        let mut frame = [[0.; 2]; 800];
        for _ in 0..13 {
            renderer.render(&mut frame);
        }
        assert!(m.position(first)? > 0);
        assert_eq!(m.position(first)?, m.position(second)?);
        score.enter(&mut m, Scene::Meadow)?;
        renderer.render(&mut frame);
        assert_eq!(m.position(first)?, m.position(second)?);
        score.enter(&mut m, Scene::Guardian)?;
        let cue = score.cue.unwrap();
        while m.clock() < BEAT {
            renderer.render(&mut frame);
        }
        assert_eq!(m.position(cue)?, 0);
        renderer.render(&mut frame);
        assert!(m.position(cue)? > 0);
        score.enter(&mut m, Scene::Home)?;
        let home = score.cue.unwrap();
        while m.clock() < BEAT * 3 {
            renderer.render(&mut frame);
        }
        assert_eq!(m.position(home)?, 0);
        renderer.render(&mut frame);
        assert!(m.position(home)? > 0);
        assert_eq!(m.position(first)?, m.position(second)?);
        Ok(())
    }
}
