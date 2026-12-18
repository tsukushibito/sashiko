//! Fixed-capacity page residency. The owner retains each ticket until the
//! read is cancelled or its transfer completes. A read never evicts a page.
use super::{PageKey, PageLayout};
use crate::invalid;
use std::{
    io,
    sync::atomic::{AtomicU64, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageTicket {
    table: u64,
    serial: u64,
    address: Address,
    slot: u16,
}

impl PageTicket {
    pub fn key(self) -> PageKey {
        self.address.key
    }
    pub fn member(self) -> usize {
        usize::from(self.address.member)
    }
    pub fn slot(self) -> u16 {
        self.slot
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageUse {
    Missing,
    Reading,
    Transferring,
    Resident(u16),
    /// A prior version is still usable while a replacement is prepared.
    Dirty(u16),
}

#[derive(Default)]
struct Entry {
    slot: Option<u16>,
    pending: Option<u16>,
    dirty: bool,
    queued: bool,
    touched: u64,
    votes: u32,
    retry: u64,
}
#[derive(Default)]
struct Slot {
    published: Option<Address>,
    reservation: Option<PageTicket>,
    submitted: bool,
    obsolete: bool,
}

/// Dense addresses retain both the owner and its local key. Different charts
/// can request the same XY and mip without aliasing a slot or an invalidation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Address {
    index: usize,
    member: u16,
    key: PageKey,
}

struct Directory {
    layout: PageLayout,
    // The largest legal axis is u16::MAX. Store the start of each mip once
    // instead of summing all preceding areas for every feedback sample.
    start: [usize; 17],
    root: Address,
}

impl Directory {
    fn new(layout: PageLayout, member: u16, cursor: &mut usize) -> Self {
        let key = layout.root();
        let mut start = [0; 17];
        for mip in 0..=key.mip {
            start[usize::from(mip)] = *cursor;
            let [w, h] = layout.dims(mip);
            *cursor += w * h;
        }
        Self {
            layout,
            start,
            root: Address {
                key,
                member,
                index: *cursor - 1,
            },
        }
    }
    fn address(&self, key: PageKey) -> io::Result<Address> {
        if key.mip > self.root.key.mip {
            return Err(invalid("invalid VT mip"));
        }
        let [x, y] = key.xy.map(usize::from);
        let [w, h] = self.layout.dims(key.mip);
        if x >= w || y >= h {
            return Err(invalid("invalid VT page"));
        }
        Ok(Address {
            key,
            index: self.start[usize::from(key.mip)] + y * w + x,
            member: self.root.member,
        })
    }
}

/// Read-only view of one texture in a physical pool. Slot numbers and the
/// capacity are pool-wide, while keys and the resident iterator are local.
#[derive(Clone, Copy)]
pub struct PageView<'a> {
    table: &'a PageTable,
    dir: &'a Directory,
}

impl<'a> PageView<'a> {
    pub fn layout(self) -> PageLayout {
        self.dir.layout
    }
    pub fn capacity(self) -> usize {
        self.table.slots.len()
    }
    pub fn resident(self) -> impl Iterator<Item = (PageKey, u16)> + 'a {
        self.table
            .slots
            .iter()
            .enumerate()
            .filter_map(move |(i, s)| {
                let address = s.published?;
                (address.member == self.dir.root.member).then_some((address.key, i as u16))
            })
    }
    pub fn lookup(self, mut key: PageKey) -> Option<(PageKey, u16)> {
        loop {
            let i = self.dir.address(key).ok()?.index;
            if let Some(slot) = self.table.entries[i].slot {
                return Some((key, slot));
            }
            if key.mip == self.dir.root.key.mip {
                return None;
            }
            key = key.parent()?;
        }
    }
    pub fn status(self, key: PageKey) -> io::Result<PageUse> {
        let entry = &self.table.entries[self.dir.address(key)?.index];
        Ok(if let Some(s) = entry.pending {
            if self.table.slots[s as usize].submitted {
                PageUse::Transferring
            } else {
                PageUse::Reading
            }
        } else if let Some(s) = entry.slot {
            if entry.dirty {
                PageUse::Dirty(s)
            } else {
                PageUse::Resident(s)
            }
        } else {
            PageUse::Missing
        })
    }
}

pub struct PageTable {
    id: u64,
    serial: u64,
    directories: Box<[Directory]>,
    epoch: u64,
    entries: Box<[Entry]>,
    slots: Box<[Slot]>,
    requests: Vec<Address>,
    candidates: Vec<u16>,
    cursor: usize,
    sorted: bool,
}

impl PageTable {
    /// Slot zero contains the uploaded root before the first draw.
    pub fn new(layout: PageLayout, capacity: u16) -> io::Result<Self> {
        Self::shared(&[layout], capacity)
    }
    pub fn shared(layouts: &[PageLayout], capacity: u16) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if layouts.is_empty() || layouts.len() > usize::from(capacity) || layouts.len() > 4095 {
            return Err(invalid("invalid VT pool or pinned root count"));
        }
        let mut count = 0;
        let directories = layouts
            .iter()
            .enumerate()
            .map(|(i, &layout)| Directory::new(layout, i as u16, &mut count))
            .collect::<Box<[_]>>();
        if usize::from(capacity) > count {
            return Err(invalid("invalid VT page capacity"));
        }
        let id = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .map_err(|_| invalid("VT table id exhausted"))?;
        let mut entries = std::iter::repeat_with(Entry::default)
            .take(count)
            .collect::<Box<[_]>>();
        let mut slots = (0..capacity).map(|_| Slot::default()).collect::<Box<[_]>>();
        for dir in &directories {
            slots[usize::from(dir.root.member)].published = Some(dir.root);
            entries[dir.root.index].slot = Some(dir.root.member);
        }
        Ok(Self {
            id,
            serial: 0,
            directories,
            epoch: 1,
            entries,
            slots,
            requests: Vec::with_capacity(count),
            candidates: Vec::with_capacity(capacity as usize),
            cursor: 0,
            sorted: false,
        })
    }
    /// Select one directory in a shared physical pool.
    pub fn view(&self, member: u16) -> io::Result<PageView<'_>> {
        let dir = self
            .directories
            .get(usize::from(member))
            .ok_or_else(|| invalid("unknown VT directory"))?;
        Ok(PageView { table: self, dir })
    }
    fn primary(&self) -> PageView<'_> {
        PageView {
            table: self,
            dir: &self.directories[0],
        }
    }
    pub fn layout(&self) -> PageLayout {
        self.primary().layout()
    }
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }
    #[cfg(feature = "metrics")]
    pub fn occupancy(&self) -> usize {
        self.slots.iter().filter(|s| s.published.is_some()).count()
    }
    pub fn resident(&self) -> impl Iterator<Item = (PageKey, u16)> + '_ {
        self.primary().resident()
    }
    pub fn lookup(&self, key: PageKey) -> Option<(PageKey, u16)> {
        self.primary().lookup(key)
    }
    pub fn status(&self, key: PageKey) -> io::Result<PageUse> {
        self.primary().status(key)
    }

    /// Start a new demand set. Previous visibility is retained for LRU.
    pub fn begin_requests(&mut self) {
        self.epoch = self.epoch.checked_add(1).expect("VT epoch exhausted");
        self.requests.clear();
        self.cursor = 0;
        self.sorted = false;
        for i in 0..self.directories.len() {
            let root = self.directories[i].root;
            if self.entries[root.index].dirty {
                self.vote(root, u32::MAX);
            }
        }
    }
    pub fn request(&mut self, key: PageKey, weight: u32) -> io::Result<()> {
        self.request_in(0, key, weight)
    }
    pub fn request_in(&mut self, member: u16, key: PageKey, weight: u32) -> io::Result<()> {
        let page = self.view(member)?.dir.address(key)?;
        self.vote(page, weight);
        Ok(())
    }
    fn vote(&mut self, page: Address, weight: u32) {
        let entry = &mut self.entries[page.index];
        if entry.touched != self.epoch {
            entry.touched = self.epoch;
            entry.votes = 0;
            entry.queued = false;
        }
        entry.votes = entry.votes.saturating_add(weight);
        // Hits still protect a page from eviction, but a fully resident frame
        // need not sort the visible pages or enumerate the physical pool.
        if !entry.queued
            && entry.pending.is_none()
            && (entry.slot.is_none() || entry.dirty)
            && entry.retry <= self.epoch
        {
            self.requests.push(page);
            entry.queued = true;
        }
        self.sorted = false;
    }
    fn prioritize(&mut self) {
        use std::cmp::Reverse;
        let entries = &self.entries;
        self.requests.sort_unstable_by_key(|page| {
            let i = page.index;
            (
                Reverse(*page == self.directories[usize::from(page.member)].root),
                Reverse(entries[i].dirty),
                Reverse(entries[i].votes),
                i,
            )
        });
        self.candidates.clear();
        self.candidates.extend(
            (self.directories.len()..self.slots.len())
                .filter(|&i| self.slots[i].reservation.is_none())
                .map(|i| i as u16),
        );
        // Least recently requested first, then the least screen coverage.
        self.candidates.sort_unstable_by_key(|&i| {
            let priority = self.slots[i as usize].published.map(|k| {
                let e = &entries[k.index];
                (e.touched, e.votes)
            });
            (Reverse(priority), Reverse(i))
        });
        self.cursor = 0;
        self.sorted = true;
    }
    /// Each visible page gets at most one ticket. If the working set is too
    /// large, avoid ping-pong between equally popular pages.
    pub fn reserve(&mut self) -> Option<PageTicket> {
        if self.requests.is_empty() {
            return None;
        }
        if !self.sorted {
            self.prioritize();
        }
        while let Some(&address) = self.requests.get(self.cursor) {
            let index = address.index;
            self.cursor += 1;
            let e = &self.entries[index];
            if e.pending.is_some() || e.retry > self.epoch || (e.slot.is_some() && !e.dirty) {
                continue;
            }
            let slot = if let Some(slot) = e.slot {
                if self.slots[slot as usize].reservation.is_some() {
                    continue;
                }
                slot
            } else {
                while self
                    .candidates
                    .last()
                    .is_some_and(|&i| self.slots[i as usize].reservation.is_some())
                {
                    self.candidates.pop();
                }
                let Some(&candidate) = self.candidates.last() else {
                    continue;
                };
                if let Some(old) = self.slots[candidate as usize].published {
                    let prev = &self.entries[old.index];
                    if prev.touched == self.epoch && prev.votes >= e.votes {
                        continue;
                    }
                }
                self.candidates.pop().unwrap()
            };
            self.serial = self
                .serial
                .checked_add(1)
                .expect("VT transfer id exhausted");
            let ticket = PageTicket {
                table: self.id,
                serial: self.serial,
                address,
                slot,
            };
            self.entries[index].pending = Some(slot);
            let s = &mut self.slots[slot as usize];
            s.reservation = Some(ticket);
            s.obsolete = false;
            s.submitted = false;
            return Some(ticket);
        }
        None
    }
    fn slot(&self, t: PageTicket) -> Option<&Slot> {
        self.slots
            .get(t.slot as usize)
            .filter(|s| s.reservation == Some(t))
    }
    /// The mapping to remove in the same graph as the replacement copy.
    pub fn victim(&self, t: PageTicket) -> Option<PageKey> {
        self.replaced(t).map(|a| a.key)
    }
    fn replaced(&self, t: PageTicket) -> Option<Address> {
        self.slot(t)?.published.filter(|&page| page != t.address)
    }
    pub fn replacement(&self, t: PageTicket) -> Option<(usize, PageKey)> {
        self.replaced(t).map(|a| (usize::from(a.member), a.key))
    }
    pub fn ready_to_upload(&self, t: PageTicket) -> bool {
        self.slot(t).is_some_and(|s| !s.submitted && !s.obsolete)
    }
    /// Undo a read or a rejected submission. A submitted transfer must retire.
    pub fn cancel(&mut self, t: PageTicket, backoff: u32) -> bool {
        if self.slot(t).is_none_or(|s| s.submitted) {
            return false;
        }
        self.slots[t.slot as usize].reservation = None;
        let entry = &mut self.entries[t.address.index];
        entry.pending = None;
        entry.retry = self.epoch.saturating_add(u64::from(backoff));
        true
    }
    /// Call only after acceptance of a graph which unmaps the victim and writes
    /// the physical page. Graph dependencies order this after prior consumers.
    pub fn submitted(&mut self, t: PageTicket) -> bool {
        if !self.ready_to_upload(t) {
            return false;
        }
        if let Some(old) = self.replaced(t) {
            self.entries[old.index].slot = None;
            self.slots[t.slot as usize].published = None;
        }
        self.slots[t.slot as usize].submitted = true;
        true
    }
    pub fn can_publish(&self, t: PageTicket) -> bool {
        self.slot(t).is_some_and(|s| s.submitted && !s.obsolete)
    }
    /// The owner has observed actual transfer completion. For a GPU directory,
    /// enqueue the corresponding table patch before permitting a new consumer.
    pub fn completed(&mut self, t: PageTicket) -> bool {
        if self.slot(t).is_none_or(|s| !s.submitted) {
            return false;
        }
        let s = &mut self.slots[t.slot as usize];
        let entry = &mut self.entries[t.address.index];
        s.reservation = None;
        entry.pending = None;
        if s.obsolete {
            return false;
        }
        s.published = Some(t.address);
        entry.slot = Some(t.slot);
        entry.dirty = false;
        true
    }
    /// Mark the content as out of date. A late worker cannot clear this mark.
    pub fn invalidate(&mut self, key: PageKey) -> io::Result<()> {
        let index = self.directories[0].address(key)?.index;
        let entry = &mut self.entries[index];
        entry.dirty = true;
        entry.retry = 0;
        if let Some(s) = entry.pending {
            self.slots[s as usize].obsolete = true
        }
        if entry.slot.is_some() {
            self.request(key, 1)?;
        }
        Ok(())
    }
}

/// Page residency for a host that streams entire regions atomically. The
/// host owns I/O, transfer scheduling, and final GPU retirement. Entries
/// stay pinned until that host withdraws the corresponding region. There is
/// no second upload or independent eviction behind a live material.
pub struct PinnedPages<T> {
    table: PageTable,
    images: Box<[Option<T>]>,
}

impl<T> PinnedPages<T> {
    pub fn new(layout: PageLayout, capacity: u16, root: T) -> io::Result<Self> {
        let table = PageTable::new(layout, capacity)?;
        let mut images = std::iter::repeat_with(|| None)
            .take(table.capacity())
            .collect::<Box<[_]>>();
        images[0] = Some(root);
        Ok(Self { table, images })
    }

    pub fn layout(&self) -> PageLayout {
        self.table.layout()
    }
    pub fn root(&self) -> &T {
        self.images[0].as_ref().expect("pinned root")
    }

    /// Accept only an already completed transfer, before publishing its draw.
    /// On exhaustion keep every current binding valid.
    pub fn attach(&mut self, key: PageKey, image: T) -> io::Result<()> {
        if self.table.status(key)? != PageUse::Missing {
            return Err(invalid("page already pinned"));
        }
        self.table.begin_requests();
        self.table.request(key, 1)?;
        let t = self
            .table
            .reserve()
            .ok_or_else(|| invalid("all pages pinned"))?;
        if self.table.victim(t).is_some() {
            self.table.cancel(t, 0);
            return Err(invalid("all pages pinned"));
        }
        self.images[usize::from(t.slot())] = Some(image);
        assert!(self.table.submitted(t));
        assert!(self.table.completed(t));
        Ok(())
    }

    pub fn resolve(&self, key: PageKey) -> Option<(PageKey, &T)> {
        let (selected, slot) = self.table.lookup(key)?;
        Some((selected, self.images[usize::from(slot)].as_ref()?))
    }

    /// The host has withdrawn this material. Its owner can now follow the
    /// host's usual frame retirement path, independent of the slot number.
    pub fn detach(&mut self, key: PageKey) -> Option<T> {
        let index = self.table.layout().index(key).ok()?;
        let slot = self.table.entries[index].slot?;
        if slot == 0 {
            return None;
        }
        self.table.entries[index] = Entry::default();
        self.table.slots[usize::from(slot)] = Slot::default();
        self.images[usize::from(slot)].take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regional_pages_cannot_evict_a_published_draw_or_lose_their_root() -> io::Result<()> {
        let layout = PageLayout::new([5, 5], 128, 2, 2)?;
        let key = PageKey::leaf([1, 0]);
        let parent = key.parent().unwrap();
        let mut set = PinnedPages::new(layout, 3, "root")?;
        set.attach(parent, "middle")?;
        set.attach(key, "detail")?;
        assert!(set.attach(PageKey::leaf([3, 2]), "overflow").is_err());
        assert!(set.attach(key, "duplicate").is_err());
        assert_eq!(set.resolve(key), Some((key, &"detail")));
        assert_eq!(set.detach(key), Some("detail"));
        assert_eq!(set.resolve(key), Some((parent, &"middle")));
        set.attach(key, "reloaded")?;
        assert_eq!(set.detach(parent), Some("middle"));
        assert_eq!(set.detach(key), Some("reloaded"));
        assert_eq!(set.detach(layout.root()), None);
        assert_eq!(set.resolve(key), Some((layout.root(), &"root")));
        Ok(())
    }

    fn reserve(table: &mut PageTable, key: PageKey) -> PageTicket {
        table.begin_requests();
        table.request(key, 1).unwrap();
        table.reserve().unwrap()
    }
    #[test]
    fn failed_reads_and_late_completions_do_not_publish_or_steal_slots() {
        let layout = PageLayout::new([3, 1], 128, 4, 1).unwrap();
        let a = PageKey::leaf([0, 0]);
        let b = PageKey::leaf([1, 0]);
        let mut t = PageTable::new(layout, 2).unwrap();
        let first = reserve(&mut t, a);
        assert!(!t.completed(first));
        assert!(t.submitted(first));
        assert_eq!(t.lookup(a), Some((layout.root(), 0)));
        assert!(t.completed(first));
        let read = reserve(&mut t, b);
        assert_eq!(t.victim(read), Some(a));
        assert!(t.cancel(read, 0));
        assert_eq!(t.lookup(a), Some((a, 1)));
        let next = reserve(&mut t, b);
        assert!(!t.submitted(read));
        assert!(t.submitted(next));
        assert!(!t.cancel(next, 0));
        assert_eq!(t.lookup(a), Some((layout.root(), 0)));
        t.invalidate(b).unwrap();
        assert!(!t.can_publish(next));
        assert!(!t.completed(next));
        let retry = reserve(&mut t, b);
        assert!(t.submitted(retry));
        assert!(t.completed(retry));
        assert!(!t.completed(next));
        assert_eq!(t.lookup(b), Some((b, 1)));
    }
    #[test]
    fn shared_pool_keeps_each_root_and_evicts_across_matching_keys() -> io::Result<()> {
        let a = PageLayout::new([4, 2], 128, 4, 1)?;
        let b = PageLayout::new([3, 1], 128, 4, 1)?;
        let key = PageKey::leaf([0, 0]);
        assert!(PageTable::shared(&[a, b], 1).is_err());
        let mut t = PageTable::shared(&[a, b], 3)?;
        t.request_in(0, key, 6)?;
        t.request_in(1, key, 2)?;
        let first = t.reserve().unwrap();
        assert!(t.submitted(first) && t.completed(first));
        assert_eq!(t.view(0)?.lookup(key), Some((key, 2)));
        assert_eq!(t.view(1)?.lookup(key), Some((b.root(), 1)));
        t.begin_requests();
        assert!(t.view(2).is_err());
        assert!(t.request_in(2, key, 7).is_err());
        t.request_in(1, key, 7)?;
        let next = t.reserve().unwrap();
        assert_eq!(t.replaced(next).unwrap().member, 0);
        assert!(t.submitted(next));
        assert_eq!(t.view(0)?.lookup(key), Some((a.root(), 0)));
        assert_eq!(t.view(1)?.lookup(key), Some((b.root(), 1)));
        assert!(t.completed(next));
        assert_eq!(t.view(1)?.lookup(key), Some((key, 2)));
        assert_eq!(t.view(0)?.resident().count(), 1);
        assert_eq!(t.view(1)?.resident().count(), 2);
        Ok(())
    }

    #[test]
    fn collapsed_votes_and_preserved_root_choose_the_more_visible_page() {
        let l = PageLayout::new([4, 3], 128, 2, 1).unwrap();
        let mut t = PageTable::new(l, 2).unwrap();
        let a = PageKey::leaf([0, 0]);
        let b = PageKey::leaf([3, 2]);
        for (p, n) in [(a, 3), (b, 2), (b, 2)] {
            t.request(p, n).unwrap();
        }
        let best = t.reserve().unwrap();
        assert_eq!(best.key(), b);
        assert!(t.reserve().is_none());
        assert!(t.submitted(best));
        assert!(t.completed(best));
        t.begin_requests();
        t.request(b, 3).unwrap();
        t.request(a, 3).unwrap();
        assert!(t.reserve().is_none());
        t.invalidate(l.root()).unwrap();
        let root = reserve(&mut t, l.root());
        assert_eq!(root.slot(), 0);
        assert!(t.submitted(root));
        assert_eq!(t.lookup(a), Some((l.root(), 0)));
        assert!(t.completed(root));
        assert_eq!(t.status(l.root()).unwrap(), PageUse::Resident(0));
    }
}
