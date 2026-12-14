//! Accepted CPU decisions and the next recording use different banks.
use super::{Visibility, layout::CAPACITY};
pub(super) struct History {
    cpu: [Box<[i8]>; 2],
    last: Option<Visibility>,
}
impl Default for History {
    fn default() -> Self {
        Self {
            cpu: std::array::from_fn(|_| vec![0; CAPACITY].into_boxed_slice()),
            last: None,
        }
    }
}
impl History {
    pub(super) fn banks(&mut self) -> (&[i8], &mut [i8], bool) {
        let [prior, next] = &mut self.cpu;
        (prior, next, self.last == Some(Visibility::Cpu))
    }
    pub(super) fn reset_gpu(&self) -> bool {
        matches!(self.last, None | Some(Visibility::Cpu))
    }
    pub(super) fn cut(&mut self) {
        self.last = None;
    }
    pub(super) fn accept(&mut self, mode: Visibility) {
        if mode == Visibility::Cpu {
            self.cpu.swap(0, 1);
        }
        self.last = Some(mode);
    }
}
