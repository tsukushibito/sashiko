//! The same moving binaural source and two-bar adaptive score run natively and in a browser.
use sashiko_audio::*;
use sashiko_math::{Pose3, Vec3};
pub struct Scene {
    pub audio: AudioController,
    moving: VoiceId,
    layer: VoiceId,
    clips: [ClipId; 4],
    transport: MusicTransport,
    section: u64,
}
impl Scene {
    pub fn section(&self) -> u64 {
        self.section
    }

    pub fn new(clips: [AudioClip; 4]) -> Result<(Self, AudioRenderer), AudioError> {
        let mut graph = MixGraph::default();
        graph.0[2].sends.push((BusId::AMBIENCE, 1.));
        graph.0[7].effects.push(Effect::Reverb(1.));
        let (mut audio, renderer) = AudioController::with_mix(Default::default(), &graph)?;
        let [a, b, c, d] = clips;
        let clips = [
            audio.register(a)?,
            audio.register(b)?,
            audio.register(c)?,
            audio.register(d)?,
        ];
        let transport = MusicTransport::new(0, 120000, 4)?;
        let p = Play {
            bus: BusId::MUSIC,
            looping: true,
            ..Default::default()
        };
        audio.set_bus(BusId::MASTER, 0.15, 0)?;
        let moving = audio.play(
            clips[0],
            Play {
                bus: BusId::GAMEPLAY,
                emitter: AudioEmitter {
                    space: Space::World,
                    binaural: true,
                    ..Default::default()
                },
                ..p
            },
        )?;
        audio.play(clips[1], p)?;
        let layer = audio.play(clips[3], p)?;
        Ok((
            Self {
                audio,
                moving,
                layer,
                clips,
                transport,
                section: 0,
            },
            renderer,
        ))
    }
    pub fn update(&mut self) -> Result<(), AudioError> {
        while self.audio.poll().is_some() {}
        while self.audio.poll_start().is_some() {}
        let now = self.audio.clock();
        let t = now as f32 / RATE as f32;
        let angle = t * 1.8;
        let pos = Vec3::new(angle.sin() * 2., 0., angle.cos() * 2.);
        let emitter = AudioEmitter {
            pose: Pose3::from_translation(pos),
            space: Space::World,
            binaural: true,
            obstruction: (-angle.cos()).max(0.),
            ..Default::default()
        };
        self.audio.emitter(self.moving, emitter)?;
        let listener = AudioListener {
            pose: Pose3::from_translation(Vec3::new(t.sin(), 0., 0.)),
            ..Default::default()
        };
        self.audio.listener(listener)?;
        ReverbZone {
            center: Vec3::X,
            radius: 1.6,
            edge: 1.,
            bus: BusId::AMBIENCE,
        }
        .update(&mut self.audio, &listener)?;
        let section = (now + RATE as u64 / 2) / (RATE as u64 * 2);
        if section > self.section {
            self.layer = self.audio.crossfade(
                self.layer,
                self.clips[2 + ((section + 1) % 2) as usize],
                Play {
                    at: self.transport.boundary(now, true),
                    looping: true,
                    bus: BusId::MUSIC,
                    ..Default::default()
                },
                RATE / 4,
            )?;
            self.section = section;
        }
        Ok(())
    }
}
#[cfg(target_arch = "wasm32")]
mod web;
