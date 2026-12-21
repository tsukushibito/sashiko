//! CPU mirror for the bounded dynamic portion of one physical directory.
//! Journal only touched words and free-list edits. The caller accepts a
//! batch with its GPU submission, or rolls it back before recording a retry.
use super::{AtlasLayout, BITS, NODE, PageKey, invalid, io};

#[derive(Default, Copy, Clone, Debug, PartialEq, Eq)]
pub struct AtlasPatch {
    pub origin: [u32; 2],
    pub value: u16,
}
enum Edit {
    Word(usize, u16),
    Allocate(u16),
    Retire,
}
pub struct AtlasMapping {
    pool: AtlasLayout,
    values: Box<[u16]>,
    children: Box<[u16]>,
    free: Vec<u16>,
    journal: Vec<Edit>,
}
impl AtlasMapping {
    pub fn new(pool: AtlasLayout, batch: usize) -> Self {
        let words = if pool.nodes == 0 { 0 } else { pool.words };
        let limit = if pool.nodes == 0 {
            0
        } else {
            (2 * pool.max_depth + 1) * batch.saturating_mul(2).min(usize::from(pool.slots))
        };
        let free = (pool.first_node..pool.first_node + pool.nodes)
            .rev()
            .map(|n| n as u16)
            .collect();
        Self {
            pool,
            values: vec![0; words].into_boxed_slice(),
            children: vec![0; pool.nodes].into_boxed_slice(),
            free,
            journal: Vec::with_capacity(limit),
        }
    }
    pub fn accept(&mut self) {
        self.journal.clear();
    }
    pub fn rollback(&mut self) {
        while let Some(edit) = self.journal.pop() {
            match edit {
                Edit::Word(i, v) => self.set(i, v),
                Edit::Allocate(id) => self.free.push(id),
                Edit::Retire => {
                    self.free.pop().unwrap();
                }
            }
        }
    }
    fn set(&mut self, i: usize, value: u16) {
        let old = std::mem::replace(&mut self.values[i], value);
        if let Some(n) = (i / NODE).checked_sub(self.pool.first_node) {
            self.children[n] = self.children[n] + u16::from(value != 0) - u16::from(old != 0);
        }
    }
    fn write(&mut self, i: usize, value: u16) -> AtlasPatch {
        self.journal.push(Edit::Word(i, self.values[i]));
        self.set(i, value);
        AtlasPatch {
            origin: self.pool.absolute_origin(i),
            value,
        }
    }
    /// A zero value withdraws an existing slot. New links and the leaf are
    /// submitted together. A missing path therefore always means fallback.
    pub fn patches(
        &mut self,
        atlas: AtlasLayout,
        key: PageKey,
        value: u16,
    ) -> io::Result<impl ExactSizeIterator<Item = AtlasPatch>> {
        if atlas.extent != self.pool.extent
            || atlas.first_node != self.pool.first_node
            || atlas.nodes != self.pool.nodes
            || atlas.words != self.pool.words
            || atlas.slots != self.pool.slots
            || value > atlas.slots
            || atlas.pages.format() != self.pool.pages.format()
        {
            return Err(invalid("VT mapping belongs to a different physical layout"));
        }
        let (head, depth) = atlas.head(key)?;
        let mut changes = [AtlasPatch::default(); 4];
        if depth == 0 {
            changes[0] = AtlasPatch {
                origin: atlas.absolute_origin(head),
                value,
            };
            return Ok(changes.into_iter().take(1));
        }
        let depth = depth as usize;
        if self.journal.capacity() - self.journal.len() < depth * 2 + 1 || self.pool.nodes == 0 {
            return Err(invalid("VT mapping batch exhausted"));
        }
        let mut path = [head; 4];
        let mut count = 0;
        for level in 0..depth {
            let i = path[level];
            let mut node = self.values[i];
            if node == 0 {
                if value == 0 {
                    return Err(invalid("missing VT mapping"));
                }
                node = self
                    .free
                    .pop()
                    .ok_or_else(|| invalid("VT node pool exhausted"))?;
                self.journal.push(Edit::Allocate(node));
                changes[count] = self.write(i, node);
                count += 1;
            }
            let shift = (depth - level - 1) as u32 * BITS;
            let [x, y] = key.xy.map(|v| ((v >> shift) & 15) as usize);
            path[level + 1] = usize::from(node) * NODE + y * 16 + x;
        }
        let leaf = path[depth];
        if value == 0 && self.values[leaf] == 0 {
            return Err(invalid("missing VT leaf"));
        }
        changes[count] = self.write(leaf, value);
        count += 1;
        if value == 0 {
            for level in (1..=depth).rev() {
                let node = path[level] / NODE;
                if self.children[node - self.pool.first_node] != 0 {
                    break;
                }
                self.free.push(node as u16);
                self.journal.push(Edit::Retire);
                changes[count] = self.write(path[level - 1], 0);
                count += 1;
            }
        }
        Ok(changes.into_iter().take(count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vt::PageLayout;
    #[test]
    fn retries_reuse_nodes_without_reviving_a_retired_neighbor() -> io::Result<()> {
        let layout = PageLayout::new([32768, 31000], 128, 4, 1)?;
        let a = AtlasLayout::new(layout, 3)?;
        let mut m = AtlasMapping::new(a, 2);
        let first = PageKey::leaf([0, 0]);
        let far = PageKey::leaf([32767, 30999]);
        let next = PageKey::leaf([1, 0]);
        let patches = m.patches(a, first, 2)?.collect::<Vec<_>>();
        assert_eq!(patches.len(), 4);
        m.rollback();
        assert!(m.values.iter().all(|&v| v == 0));
        assert_eq!(m.patches(a, first, 2)?.collect::<Vec<_>>(), patches);
        assert_eq!(m.patches(a, next, 3)?.len(), 1);
        m.accept();
        assert_eq!(m.patches(a, first, 0)?.len(), 1);
        assert_eq!(m.patches(a, next, 0)?.len(), 4);
        assert_eq!(m.patches(a, far, 3)?.len(), 4);
        m.rollback();
        assert_eq!(m.patches(a, first, 0)?.len(), 1);
        assert_eq!(m.patches(a, next, 0)?.len(), 4);
        m.accept();
        assert!(m.values.iter().all(|&v| v == 0));
        assert_eq!(m.free.len(), a.nodes);
        for n in 0..500 {
            let key = PageKey::leaf([n * 41, n * 31]);
            assert_eq!(m.patches(a, key, 2)?.len(), 4);
            m.accept();
            assert_eq!(m.patches(a, key, 0)?.len(), 4);
            m.accept();
        }
        assert!(m.values.iter().all(|&v| v == 0));
        Ok(())
    }
}
