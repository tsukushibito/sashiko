//! Preparation and collection run outside the render callback.
use super::*;
use std::collections::BTreeMap;
#[derive(Default)]
pub struct AudioLibrary {
    live: BTreeMap<String, (u64, String, ClipId)>,
    old: Vec<ClipId>,
}
impl AudioLibrary {
    pub fn get(&self, id: &str) -> Option<ClipId> {
        self.live.get(id).map(|v| v.2)
    }
    /// Publish only after a successful load. Existing voices retain the old generation.
    pub fn publish(
        &mut self,
        c: &mut AudioController,
        id: String,
        generation: u64,
        digest: String,
        clip: AudioClip,
    ) -> Result<ClipId> {
        if let Some((g, hash, handle)) = self.live.get(&id) {
            if *g == generation && *hash == digest {
                return Ok(*handle);
            }
            if *g >= generation {
                return Err(AudioError::StaleClip);
            }
        }
        let next = c.register(clip)?;
        if let Some((_, _, prev)) = self.live.insert(id, (generation, digest, next)) {
            self.old.push(prev)
        }
        Ok(next)
    }
    pub fn remove(&mut self, id: &str) {
        if let Some((_, _, clip)) = self.live.remove(id) {
            self.old.push(clip)
        }
    }
    pub fn collect(&mut self, c: &mut AudioController) {
        self.old
            .retain(|&id| matches!(c.unload(id), Err(AudioError::InUse)))
    }
}
#[cfg(not(target_arch = "wasm32"))]
impl Asset {
    pub fn load_async(
        self,
        source: impl std::io::Read + std::io::Seek + Send + 'static,
    ) -> std::io::Result<std::thread::JoinHandle<std::io::Result<AudioClip>>> {
        std::thread::Builder::new()
            .name("audio-load".into())
            .spawn(move || self.load(source))
    }
}
