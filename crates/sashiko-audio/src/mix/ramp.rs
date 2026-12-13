//! Sample-by-sample gain interpolation shared by voices and buses.
#[derive(Clone, Copy)]
pub(crate) struct Ramp {
    pub(crate) now: f32,
    pub(crate) end: f32,
    pub(crate) remaining: u32,
}
impl Ramp {
    pub(crate) fn new(x: f32) -> Self {
        Self {
            now: x,
            end: x,
            remaining: 0,
        }
    }
    pub(crate) fn to(&mut self, x: f32, n: u32) {
        self.end = x;
        self.remaining = n;
        if n == 0 {
            self.now = x;
        }
    }
    pub(crate) fn tick(&mut self) -> f32 {
        let v = self.now;
        if self.remaining != 0 {
            self.now += (self.end - self.now) / self.remaining as f32;
            self.remaining -= 1;
        }
        v
    }
}
