use super::Result;
use echoes_of_the_valley::{
    Game, Sound,
    streaming::{
        AMBIENT, AMBIENT_FILE, AMBIENT_PCM, AUDIO_IO, FLOOR, Kind, Lease, Loaded, Stage, Streams,
        TAILS,
    },
    valley::{BELLS, at},
};
use sashiko::{
    audio::{
        AudioClip, AudioController, AudioEmitter, AudioError, AudioListener, AudioOutput,
        AudioRenderer, BusId, ClipId, Play, Space, VoiceId,
    },
    math::{Pose3, Rotation3, Vec3},
    regions::{RegionId, RegionLoader, Regions, StreamMemory},
};
use std::f32::consts::TAU;

pub struct Music {
    mixer: AudioController,
    _out: Option<AudioOutput>,
    sounds: Vec<ClipId>,
    ambient: Ambient,
}

const FADE: u32 = 12000;

fn load_ambient(root: &std::path::Path, r: RegionId) -> Result<AudioClip> {
    let i = (r.z * 5 + r.x) as usize;
    let bytes =
        super::geometry::tile_bytes(root, "ambient", i, *b"VAM1", (AMBIENT_FILE - 8) as usize)?;
    let samples = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| [f32::from(i16::from_le_bytes(*b)) / 32768.; 2])
        .collect();
    Ok(AudioClip::pcm(samples, 12000)?)
}

struct Playing {
    clip: ClipId,
    voice: VoiceId,
    lease: Lease,
}

/// One audible region, one bounded I/O queue and up to four tails in flight.
/// Slow or missing sound assets never hold the simulation.
struct Ambient {
    io: RegionLoader<Loaded<Option<AudioClip>>, Lease>,
    region: Regions<Option<Playing>>,
    tails: Vec<(ClipId, Lease)>,
    #[cfg(feature = "capture")]
    played: usize,
}
impl Ambient {
    fn new(root: &std::path::Path) -> Result<Self> {
        let root = root.to_owned();
        Self::with_loader(move |r| {
            load_ambient(&root, r)
                .inspect_err(|e| eprintln!("ambient {r:?}: {e}"))
                .ok()
        })
    }
    fn with_loader(load: impl Fn(RegionId) -> Option<AudioClip> + Send + 'static) -> Result<Self> {
        Ok(Self {
            io: RegionLoader::with_payload(AUDIO_IO.try_into()?, move |r, lease: Lease| {
                lease.load(|| load(r))
            })?,
            region: Regions::new(1),
            tails: Vec::with_capacity(TAILS),
            #[cfg(feature = "capture")]
            played: 0,
        })
    }

    fn collect(&mut self, m: &mut AudioController) -> Result<()> {
        while m.poll().is_some() {}
        for i in (0..self.tails.len()).rev() {
            match m.unload(self.tails[i].0) {
                Ok(()) => {
                    self.tails.swap_remove(i);
                }
                Err(AudioError::InUse) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    fn update(&mut self, m: &mut AudioController, here: RegionId, streams: &Streams) -> Result<()> {
        self.collect(m)?;
        let request = self.region.requests().next();
        if let Some(old) = request.filter(|r| r.region() != here) {
            if let Some((Some(active), _)) = self.region.active(old.region()) {
                if self.tails.len() == TAILS {
                    return Ok(());
                }
                match m.stop(active.voice, FADE) {
                    Ok(()) | Err(AudioError::StaleVoice) => {}
                    Err(AudioError::QueueFull) => return Ok(()),
                    Err(e) => return Err(e.into()),
                }
            }
            if !self.region.cancel(old)
                && let Some(active) = self.region.retire(old).unwrap()
            {
                active.lease.stage(Stage::Retiring);
                self.tails.push((active.clip, active.lease));
                #[cfg(feature = "capture")]
                streams.diagnostics.tails(self.tails.len());
            }
        }
        if self.region.requests().next().is_none()
            && echoes_of_the_valley::valley::in_bounds(here)
            && self.io.available() != 0
            && let Some(lease) = streams.request(Kind::Ambient, AMBIENT, AMBIENT_FILE, FLOOR)?
        {
            let r = self.region.request(here).unwrap();
            if !self.io.try_start_with(r, lease)? {
                self.region.cancel(r);
            }
        }
        if let Some((r, loaded)) = self.io.try_finish()?
            && let Some((data, mut lease)) = loaded.accept(&mut self.region, r)
        {
            let voice = if let Some(data) = data {
                let bytes = data.bytes() as u64;
                if bytes > AMBIENT_PCM {
                    return Err("ambient clip exceeds PCM budget".into());
                }
                lease.retain(StreamMemory::new(bytes, 0));
                let id = m.register(data)?;
                match m.play(
                    id,
                    Play {
                        looping: true,
                        fade_in: FADE,
                        bus: BusId::AMBIENCE,
                        ..Default::default()
                    },
                ) {
                    Ok(v) => {
                        #[cfg(feature = "capture")]
                        {
                            self.played += 1;
                        }
                        lease.stage(Stage::Resident);
                        Some(Playing {
                            clip: id,
                            voice: v,
                            lease,
                        })
                    }
                    Err(e) => {
                        m.unload(id)?;
                        self.region.cancel(r);
                        if matches!(e, AudioError::QueueFull | AudioError::VoiceLimit) {
                            return Ok(());
                        }
                        return Err(e.into());
                    }
                }
            } else {
                None
            };
            self.region.publish(r, 0, || Ok::<_, ()>(voice)).unwrap();
        }
        Ok(())
    }
}

fn synth(index: usize) -> Result<AudioClip> {
    let mut seed = 5021u32;
    let mut wind = 0.;
    let rate = 24000;
    let len = if index == 0 {
        24.
    } else if index == 11 {
        5.
    } else {
        1.6
    };
    let samples: Vec<_> = (0..(len * rate as f32) as usize)
        .map(|i| {
            let t = i as f32 / rate as f32;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = (seed >> 8) as f32 / 8388608. - 1.;
            wind = wind * 0.97 + noise * 0.03;
            let bell = |f: f32, u: f32| {
                let p = TAU * f * u;
                (p.sin() + 0.35 * (p * 2.008).sin() + 0.12 * (p * 3.97).sin())
                    * (u * 120.).min(1.)
                    * (-u * 2.7).exp()
            };
            let s = match index {
                0 => {
                    let notes = [
                        293.66, 440., 587.33, 493.88, 369.99, 293.66, 220., 246.94, 329.63, 493.88,
                        440., 369.99,
                    ];
                    let n = notes[(t * 0.5) as usize];
                    0.15 * wind
                        + 0.045 * bell(n, t % 2.)
                        + 0.02 * (TAU * 110. * t).sin() * (t * TAU / 12.).sin().abs()
                        + 0.028 * bell(n * 0.5, (t + 0.8) % 2.)
                }
                1 => (wind * 1.3 + noise * 0.08) * (-t * 25.).exp(),
                2 => 0.13 * (bell(293.66, t) + bell(440., t) + bell(588., t)),
                3..=5 => 0.25 * bell([392., 493.88, 587.33][index - 3], t),
                6 | 11 => [293.66, 440., 493.88, 587.33, 880.]
                    .iter()
                    .enumerate()
                    .map(|(i, f)| {
                        let u = t - i as f32 * if index == 11 { 0.6 } else { 0.137 };
                        if u > 0. { 0.19 * bell(*f, u) } else { 0. }
                    })
                    .sum(),
                7 => 0.23 * bell(93. + 34. * t, t) + wind * 0.22 * (-t).exp(),
                8 => (wind * 1.4 + 0.18 * (380. * t).sin()) * (-t * 9.).exp(),
                9 => wind * 0.62 * (-t * 5.).exp(),
                _ => 0.12 * (bell(140., t) + bell(151., t)),
            };
            s * (t * 180.).min(1.) * ((len - t) * 33.).min(1.)
        })
        .collect();
    Ok(AudioClip::mono(&samples, rate)?)
}
impl Music {
    pub fn open(volume: u8, root: &std::path::Path) -> Result<Self> {
        let (mut music, renderer) = Self::prepare(volume, root)?;
        let mut output = AudioOutput::new(renderer);
        output.connect(None)?;
        music._out = Some(output);
        Ok(music)
    }
    pub(super) fn prepare(volume: u8, root: &std::path::Path) -> Result<(Self, AudioRenderer)> {
        let (mut mixer, r) = AudioController::new(Default::default())?;
        let mut sounds = vec![];
        for n in 0..12 {
            sounds.push(mixer.register(synth(n)?)?);
        }
        mixer.play(
            sounds[0],
            Play {
                looping: true,
                bus: BusId::AMBIENCE,
                ..Default::default()
            },
        )?;
        let mut s = Self {
            mixer,
            sounds,
            _out: None,
            ambient: Ambient::new(root)?,
        };
        s.volume(volume);
        Ok((s, r))
    }
    // In offline mode a pending tile is settled before its first sample.
    // A full tail queue still needs the renderer to advance, so only wait on I/O.
    #[cfg(all(feature = "qa", feature = "capture"))]
    pub(super) fn offline_stream(&mut self, p: Vec3, streams: &Streams) -> Result<()> {
        let here = echoes_of_the_valley::valley::id(p);
        let start = std::time::Instant::now();
        loop {
            self.stream(p, streams)?;
            match self.ambient.region.active(here) {
                Some((Some(_), _)) => return Ok(()),
                Some((None, _)) => return Err("missing ambient audio".into()),
                None if !self.ambient.region.requests().any(|r| r.region() == here) => {
                    return Ok(());
                }
                None => {}
            }
            if start.elapsed() > std::time::Duration::from_secs(5) {
                return Err("ambient read timed out".into());
            }
            std::thread::yield_now();
        }
    }
    pub fn stream(&mut self, p: Vec3, streams: &Streams) -> Result<()> {
        self.ambient.update(
            &mut self.mixer,
            echoes_of_the_valley::valley::id(p),
            streams,
        )
    }
    #[cfg(feature = "capture")]
    pub fn report(&self) {
        println!(
            "ambient played={} retiring={}",
            self.ambient.played,
            self.ambient.tails.len()
        );
    }
    pub fn volume(&mut self, level: u8) {
        let _ = self.mixer.set_bus(BusId::MASTER, level as f32 * 0.1, 480);
    }
    pub fn play(&mut self, g: &Game) {
        while self.mixer.poll().is_some() {}
        let n = match g.sound {
            Sound::Quiet => return,
            Sound::Step => 1,
            Sound::Echo => 2,
            Sound::Note(n) => 3 + n,
            Sound::Success => 6,
            Sound::Warning => 7,
            Sound::Hurt => 8,
            Sound::Dodge => 9,
            Sound::Miss => 10,
            Sound::Finale => 11,
        };
        let mut p = Play::default();
        let source = match g.sound {
            Sound::Note(i) if g.near(BELLS[1], 25.) => Some(at(BELLS[i])),
            Sound::Warning => Some(g.sentinel.pos),
            _ => None,
        };
        if let Some(pos) = source {
            let pose = Pose3::new(
                g.player,
                Rotation3::from_axis_angle(Vec3::Y, -g.yaw).unwrap(),
            );
            let _ = self.mixer.listener(AudioListener {
                pose,
                ..Default::default()
            });
            p.emitter = AudioEmitter {
                space: Space::World,
                pose: Pose3::from_translation(pos),
                rolloff: 0.05,
                ..Default::default()
            };
        }
        let _ = self.mixer.play(self.sounds[n], p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_full_tail_queue_holds_the_current_clip_until_playback_catches_up() -> Result<()> {
        let (mut control, mut render) = AudioController::new(Default::default())?;
        let streams = Streams::new();
        let mut ambient =
            Ambient::with_loader(|_| Some(AudioClip::mono(&[0.1; 1024], 12000).unwrap()))?;
        let mut block = [[0.; 2]; 512];
        let deadline = Instant::now() + Duration::from_secs(5);
        for i in 0..=TAILS {
            let here = echoes_of_the_valley::valley::cell(i);
            while ambient.region.active(here).is_none() {
                ambient.update(&mut control, here, &streams)?;
                assert!(Instant::now() < deadline);
                std::thread::yield_now();
            }
            render.render(&mut block);
        }
        assert_eq!(ambient.tails.len(), TAILS);
        let next = echoes_of_the_valley::valley::cell(TAILS + 1);
        let held = streams.usage().reserved;
        ambient.update(&mut control, next, &streams)?;
        assert!(ambient.region.active(next).is_none());
        assert_eq!(streams.usage().reserved, held);
        assert_eq!(held.cpu_bytes, control.stats().bytes as u64);
        while ambient.region.active(next).is_none() {
            render.render(&mut block);
            ambient.update(&mut control, next, &streams)?;
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert!(ambient.tails.len() < TAILS);
        assert_eq!(
            streams.usage().reserved.cpu_bytes,
            control.stats().bytes as u64
        );
        Ok(())
    }

    #[test]
    fn crossing_keeps_fading_samples_until_the_mixer_returns_them() -> Result<()> {
        let (mut control, mut render) = AudioController::new(Default::default())?;
        let streams = Streams::new();
        let mut ambient = Ambient::with_loader(|r| {
            Some(AudioClip::mono(&[0.05 * (r.x + 1) as f32; 1024], 12000).unwrap())
        })?;
        let mut block = [[0.; 2]; 512];
        let mut bytes = 0;
        for x in [0, 1, 0] {
            let here = RegionId { x, z: 0 };
            let deadline = Instant::now() + Duration::from_secs(5);
            while ambient.region.active(here).is_none() {
                ambient.update(&mut control, here, &streams)?;
                assert!(Instant::now() < deadline);
                std::thread::yield_now();
            }
            assert_eq!(
                streams.usage().reserved.cpu_bytes,
                control.stats().bytes as u64
            );
            if bytes == 0 {
                bytes = control.stats().bytes;
                assert!(bytes > 0);
            } else {
                assert_eq!(ambient.tails.len(), 1);
                assert_eq!(control.stats().bytes, bytes * 2);
            }
            for _ in 0..30 {
                render.render(&mut block);
            }
            ambient.update(&mut control, here, &streams)?;
            assert!(ambient.tails.is_empty());
            assert_eq!(streams.usage().reserved, StreamMemory::new(bytes as u64, 0));
            assert_eq!(control.stats().bytes, bytes);
            assert_eq!(control.voices().count(), 1);
            assert!(block.iter().any(|sample| sample[0] > 0.));
        }
        let outside = RegionId { x: -1, z: 0 };
        ambient.update(&mut control, outside, &streams)?;
        assert_eq!(streams.usage().reserved.cpu_bytes, bytes as u64);
        for _ in 0..30 {
            render.render(&mut block);
        }
        ambient.update(&mut control, outside, &streams)?;
        assert_eq!(streams.usage().reserved, StreamMemory::ZERO);
        assert_eq!(control.stats().bytes, 0);
        Ok(())
    }
}
