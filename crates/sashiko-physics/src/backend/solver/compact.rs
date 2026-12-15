//! Rebuild a changing contact list in disjoint runs. Each job matches
//! sorted history and packs its hits at the start of its candidate range.
//! Once all counts are known we can copy into disjoint output slices in
//! pair order. Only the host writes bodies, also in pair order.
use super::{Hit, Limit, Manifold, Pair, PhysicsError, State, match_history};
use sashiko_jobs::JobScope;

// Bound the stack and the number of submissions, even on large teams.
const MAX_RUNS: usize = 64;

#[derive(Default, Clone, Copy)]
struct Count {
    hits: usize,
    updates: usize,
}

pub(super) struct Runs<'a> {
    hits: &'a [Option<Hit>],
    updates: &'a [usize],
    counts: [Count; MAX_RUNS],
    width: usize,
}

impl<'a> Runs<'a> {
    pub(super) fn collect(
        batch: &JobScope<'_, '_>,
        hits: &'a mut Vec<Option<Hit>>,
        updates: &'a mut Vec<usize>,
        pairs: &[Pair],
        previous: &[Manifold],
        find: impl Fn(Pair, Option<&Manifold>) -> Option<Hit> + Sync,
    ) -> Self {
        let ranges = (2 * batch.parallelism().get()).min(MAX_RUNS);
        let width = pairs.len().div_ceil(ranges).max(32);
        let mut counts = [Count::default(); MAX_RUNS];
        // Both buffers were prepared for the candidate limit. At most
        // one hit and one body update can result from each candidate.
        hits.resize(pairs.len(), None);
        updates.resize(pairs.len(), 0);
        let fill =
            |start: usize, dst: &mut [Option<Hit>], indices: &mut [usize], count: &mut Count| {
                let range = &pairs[start..start + dst.len()];
                let mut n = Count::default();
                for (pair, index) in match_history(range, previous) {
                    let Some(hit) = find(pair, previous.get(index)) else {
                        continue;
                    };
                    if hit.began || hit.body.is_some() {
                        indices[n.updates] = n.hits;
                        n.updates += 1;
                    }
                    dst[n.hits] = Some(hit);
                    n.hits += 1;
                }
                *count = n;
            };
        batch.scope(|s| {
            let mut parts = hits
                .chunks_mut(width)
                .zip(updates.chunks_mut(width))
                .zip(&mut counts);
            let ((first, head), count) = parts.next().unwrap();
            for (i, ((out, indices), n)) in parts.enumerate() {
                let fill = &fill;
                s.spawn(move || fill((i + 1) * width, out, indices, n));
            }
            fill(0, first, head, count);
        });
        Self {
            hits,
            updates,
            counts,
            width,
        }
    }

    pub(super) fn publish(
        self,
        batch: &JobScope<'_, '_>,
        state: &mut State,
        limit: usize,
    ) -> Result<(), PhysicsError> {
        let total = self.counts.iter().map(|c| c.hits).sum::<usize>();
        if total > limit {
            return Err(PhysicsError::Capacity(Limit::Contacts));
        }
        let contacts = &mut state.manifolds;
        let Some(first) = self.counts.iter().position(|c| c.hits != 0) else {
            contacts.clear();
            return Ok(());
        };
        // Only grow within the prepared capacity. Every slot, including
        // any initialized here, is overwritten before it can be read.
        let seed = self.hits[first * self.width].as_ref().unwrap().contact;
        contacts.resize(total, seed);
        let runs = self
            .hits
            .chunks(self.width)
            .zip(self.updates.chunks(self.width))
            .zip(self.counts);
        batch.scope(|s| {
            let mut rest = contacts.as_mut_slice();
            for ((run, indices), count) in runs {
                if count.hits == 0 {
                    continue;
                }
                let (out, tail) = rest.split_at_mut(count.hits);
                rest = tail;
                s.spawn(move || {
                    for (dst, hit) in out.iter_mut().zip(run) {
                        *dst = hit.as_ref().unwrap().contact;
                    }
                });
                for &i in &indices[..count.updates] {
                    run[i].as_ref().unwrap().apply_to(&mut state.slots);
                }
            }
        });
        Ok(())
    }
}
