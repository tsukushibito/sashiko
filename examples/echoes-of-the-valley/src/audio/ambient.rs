//! Bounded, asynchronous region air. The score and one-shots have their own budget.
use super::Result;
use crate::streaming::{
    AMBIENT, AMBIENT_FILE, AMBIENT_PCM, AUDIO_IO, FLOOR, Kind, Lease, Loaded, Stage, Streams, TAILS,
};
use sashiko::{
    audio::{AudioClip, AudioController, AudioError, BusId, ClipId, Play, VoiceId},
    streaming::{RegionId, RegionLoader, Regions, StreamMemory},
};

const FADE: u32 = 12000;

fn load_ambient(root: &std::path::Path, r: RegionId) -> Result<AudioClip> {
    let i = (r.z * 5 + r.x) as usize;
    let bytes =
        crate::streaming::tile_bytes(root, "ambient", i, *b"VAM1", (AMBIENT_FILE - 8) as usize)?;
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
pub(super) struct Ambient {
    io: RegionLoader<Loaded<Option<AudioClip>>, Lease>,
    region: Regions<Option<Playing>>,
    tails: Vec<(ClipId, Lease)>,
    #[cfg(feature = "capture")]
    played: usize,
}
impl Ambient {
    // In offline mode a pending tile is settled before its first sample.
    // A full tail queue still needs the renderer to advance, so only wait on I/O.
    #[cfg(any(feature = "audio-review", all(feature = "qa", feature = "capture")))]
    pub(super) fn settle(
        &mut self,
        m: &mut AudioController,
        p: sashiko::math::Vec3,
        streams: &Streams,
    ) -> Result<()> {
        let here = crate::valley::id(p);
        let start = std::time::Instant::now();
        loop {
            self.update(m, here, streams)?;
            match self.region.active(here) {
                Some((Some(_), _)) => return Ok(()),
                Some((None, _)) => return Err("missing ambient audio".into()),
                None if !self.region.requests().any(|r| r.region() == here) => {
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
    #[cfg(feature = "capture")]
    pub(super) fn report(&self) {
        println!(
            "ambient played={} retiring={}",
            self.played,
            self.tails.len()
        );
    }

    pub(super) fn new(root: &std::path::Path) -> Result<Self> {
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

    pub(super) fn update(
        &mut self,
        m: &mut AudioController,
        here: RegionId,
        streams: &Streams,
    ) -> Result<()> {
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
            && crate::valley::in_bounds(here)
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
            let here = crate::valley::cell(i);
            while ambient.region.active(here).is_none() {
                ambient.update(&mut control, here, &streams)?;
                assert!(Instant::now() < deadline);
                std::thread::yield_now();
            }
            render.render(&mut block);
        }
        assert_eq!(ambient.tails.len(), TAILS);
        let next = crate::valley::cell(TAILS + 1);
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
        // An early load can fill the newly freed slot again. Stop advancing
        // the region and explicitly finish every fade before testing reclamation.
        assert!(ambient.tails.len() <= TAILS);
        for _ in 0..=FADE as usize / block.len() {
            render.render(&mut block);
        }
        ambient.update(&mut control, next, &streams)?;
        assert!(ambient.tails.is_empty());
        assert_eq!(control.voices().count(), 1);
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
