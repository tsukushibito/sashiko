//! Resident, pending and recently requested entries only. Bucket links are
//! indices into a dense arena. Rebuilding after retirement cannot allocate
//! or accumulate tombstones across long camera paths.
use super::Entry;
use std::ops::{Index, IndexMut};

const END: u32 = u32::MAX;

struct Live {
    address: u64,
    entry: Entry,
    next: u32,
}

pub(super) struct Sparse {
    buckets: Box<[u32]>,
    live: Vec<Live>,
    empty: Entry,
    limit: usize,
    sweep: bool,
}

impl Sparse {
    pub(super) fn new(limit: usize) -> Self {
        let buckets = limit.next_power_of_two();
        Self {
            buckets: vec![END; buckets].into_boxed_slice(),
            live: Vec::with_capacity(limit),
            empty: Entry::default(),
            limit,
            sweep: false,
        }
    }

    fn bucket(count: usize, address: u64) -> usize {
        let hash = address.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        (hash >> (64 - count.trailing_zeros()).min(63)) as usize & (count - 1)
    }

    fn find(&self, address: u64) -> Option<usize> {
        let mut i = self.buckets[Self::bucket(self.buckets.len(), address)];
        while i != END {
            let live = &self.live[i as usize];
            if live.address == address {
                return Some(i as usize);
            }
            i = live.next;
        }
        None
    }

    pub(super) fn admit(&mut self, address: u64) -> Option<&mut Entry> {
        if let Some(i) = self.find(address) {
            return Some(&mut self.live[i].entry);
        }
        if self.live.len() == self.limit {
            return None;
        }
        let bucket = Self::bucket(self.buckets.len(), address);
        let next = std::mem::replace(&mut self.buckets[bucket], self.live.len() as u32);
        self.live.push(Live {
            address,
            entry: Entry::default(),
            next,
        });
        self.sweep = true;
        Some(&mut self.live.last_mut().unwrap().entry)
    }

    pub(super) fn retire(&mut self) {
        self.sweep = true;
    }

    pub(super) fn begin(&mut self, epoch: u64) {
        if !self.sweep {
            return;
        }
        let n = self.live.len();
        let mut waiting = false;
        self.live.retain(|e| {
            if e.entry.pending.is_some() || e.entry.slot.is_some() {
                return true;
            }
            let retry = e.entry.retry > epoch;
            waiting |= retry;
            retry
        });
        self.sweep = waiting;
        if self.live.len() != n {
            self.buckets.fill(END);
            for (i, entry) in self.live.iter_mut().enumerate() {
                let bucket = Self::bucket(self.buckets.len(), entry.address);
                entry.next = std::mem::replace(&mut self.buckets[bucket], i as u32);
            }
        }
    }
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.live.len()
    }
}
impl Index<u64> for Sparse {
    type Output = Entry;
    fn index(&self, address: u64) -> &Entry {
        self.find(address)
            .map_or(&self.empty, |i| &self.live[i].entry)
    }
}
impl IndexMut<u64> for Sparse {
    fn index_mut(&mut self, address: u64) -> &mut Entry {
        let i = self
            .find(address)
            .expect("a live slot or request must have a VT entry");
        &mut self.live[i].entry
    }
}
