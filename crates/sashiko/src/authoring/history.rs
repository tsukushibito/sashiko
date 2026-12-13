use std::collections::VecDeque;

/// Bounded undo/redo for small authored snapshots. A new edit abandons the redo branch.
/// Keep runtime handles and transient selection outside the snapshot.
pub struct EditHistory<T> {
    states: VecDeque<T>,
    index: usize,
    limit: usize,
}
impl<T> EditHistory<T> {
    pub fn new(initial: T, snapshots: std::num::NonZeroUsize) -> Self {
        let limit = snapshots.get();
        let mut states = VecDeque::with_capacity(limit);
        states.push_back(initial);
        Self {
            states,
            index: 0,
            limit,
        }
    }
    pub fn current(&self) -> &T {
        &self.states[self.index]
    }
    pub fn push(&mut self, snapshot: T) {
        self.states.truncate(self.index + 1);
        if self.states.len() == self.limit {
            self.states.pop_front();
        }
        self.index = self.states.len();
        self.states.push_back(snapshot);
    }
    pub fn undo(&mut self) -> bool {
        if self.index == 0 {
            return false;
        }
        self.index -= 1;
        true
    }
    pub fn redo(&mut self) -> bool {
        if self.index + 1 >= self.states.len() {
            return false;
        }
        self.index += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eviction_and_branch_preserve_the_selected_snapshot() {
        let mut h = EditHistory::new(0, 3.try_into().unwrap());
        for i in 1..4 {
            h.push(i)
        }
        assert!(h.undo() && h.undo() && !h.undo());
        assert_eq!(h.current(), &1);
        assert!(h.redo());
        h.push(9);
        assert!(!h.redo() && h.undo());
        assert_eq!(h.current(), &2);
    }
}
