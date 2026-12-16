//! Named clip generations belong to the controller that registered them.
use super::AudioController;
use crate::{AudioClip, AudioError, ClipId, Result};
use std::collections::BTreeMap;

struct Published {
    generation: u64,
    digest: String,
    clip: ClipId,
}

#[derive(Default)]
pub(super) struct Publications {
    current: BTreeMap<String, Published>,
    retired: Vec<ClipId>,
}

impl Publications {
    pub(super) fn forget(&mut self, id: ClipId) {
        self.current.retain(|_, p| p.clip != id);
        self.retired.retain(|&clip| clip != id);
    }
}

impl AudioController {
    /// Look up the current generation registered on this controller.
    pub fn published_clip(&self, name: &str) -> Option<ClipId> {
        self.publications.current.get(name).map(|p| p.clip)
    }

    /// Publish an already prepared clip. A matching generation and digest
    /// reuse the registration. A failed replacement leaves the current clip intact.
    pub fn publish(
        &mut self,
        name: String,
        generation: u64,
        digest: String,
        clip: AudioClip,
    ) -> Result<ClipId> {
        if let Some(current) = self.publications.current.get(&name) {
            if current.generation == generation && current.digest == digest {
                return Ok(current.clip);
            }
            if current.generation >= generation {
                return Err(AudioError::StaleClip);
            }
        }
        let id = self.register(clip)?;
        let next = Published {
            generation,
            digest,
            clip: id,
        };
        if let Some(previous) = self.publications.current.insert(name, next) {
            self.publications.retired.push(previous.clip);
        }
        Ok(id)
    }

    /// Remove the name immediately. Existing voices keep their clip until collection.
    pub fn unpublish(&mut self, name: &str) {
        if let Some(previous) = self.publications.current.remove(name) {
            self.publications.retired.push(previous.clip);
        }
    }

    /// Release retired clips on the control thread after draining [Self::poll].
    /// Busy clips stay queued. Other failures preserve the entry and reach the caller.
    pub fn collect_retired(&mut self) -> Result<()> {
        for i in (0..self.publications.retired.len()).rev() {
            match self.release(self.publications.retired[i]) {
                Ok(()) => {
                    self.publications.retired.swap_remove(i);
                }
                Err(AudioError::InUse) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}
