//! Clock-independent animation. The owner chooses the property and supplies frame time.
use std::time::Duration;

/// Interpolate a property using eased progress. Custom curves may overshoot.
pub trait Interpolate: Copy {
    fn interpolate(start: Self, end: Self, progress: f32) -> Self;
}

impl Interpolate for f32 {
    fn interpolate(start: Self, end: Self, progress: f32) -> Self {
        (f64::from(start) + (f64::from(end) - f64::from(start)) * f64::from(progress)) as f32
    }
}

impl<const N: usize> Interpolate for [f32; N] {
    fn interpolate(start: Self, end: Self, progress: f32) -> Self {
        std::array::from_fn(|i| f32::interpolate(start[i], end[i], progress))
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Easing {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    /// Receives normalized time. Return a finite interpolation factor.
    Custom(fn(f32) -> f32),
}

impl Easing {
    pub fn sample(self, progress: f32) -> f32 {
        let t = progress.clamp(0., 1.);
        match self {
            Self::Linear => t,
            Self::EaseIn => t * t,
            Self::EaseOut => t * (2. - t),
            Self::EaseInOut => t * t * (3. - 2. * t),
            Self::Custom(curve) => curve(t),
        }
    }
}

/// Inline state for one property. Retargeting starts from the displayed value.
#[derive(Clone, Copy, Debug)]
pub struct Tween<T> {
    start: T,
    end: T,
    elapsed: Duration,
    duration: Duration,
    easing: Easing,
}

impl<T: Interpolate> Tween<T> {
    pub fn new(value: T) -> Self {
        Self {
            start: value,
            end: value,
            elapsed: Duration::ZERO,
            duration: Duration::ZERO,
            easing: Easing::Linear,
        }
    }

    pub fn retarget(&mut self, end: T, duration: Duration, easing: Easing) {
        self.start = self.value();
        self.end = end;
        self.elapsed = Duration::ZERO;
        self.duration = duration;
        self.easing = easing;
    }

    pub fn value(&self) -> T {
        if self.elapsed == self.duration {
            return self.end;
        }
        if self.elapsed.is_zero() {
            return self.start;
        }
        let progress = (self.elapsed.as_secs_f64() / self.duration.as_secs_f64()) as f32;
        T::interpolate(self.start, self.end, self.easing.sample(progress))
    }

    /// True if time advanced, including the frame that reaches the final value.
    pub fn advance(&mut self, delta: Duration) -> bool {
        let next = self.elapsed.saturating_add(delta).min(self.duration);
        let changed = next != self.elapsed;
        self.elapsed = next;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retargets_from_eased_value_and_lands_exactly_once() {
        let second = Duration::from_secs(1);
        let mut tween = Tween::new([0., 4.]);
        tween.retarget([8., 0.], second, Easing::EaseOut);
        assert!(tween.advance(second / 2));
        assert_eq!(tween.value(), [6., 1.]);
        tween.retarget([2., 3.], second, Easing::Linear);
        assert_eq!(tween.value(), [6., 1.]);
        assert!(tween.advance(second / 2));
        assert_eq!(tween.value(), [4., 2.]);
        assert!(tween.advance(Duration::MAX));
        assert_eq!(tween.value(), [2., 3.]);
        assert!(!tween.advance(second));
        tween.retarget([9., 9.], Duration::ZERO, Easing::EaseInOut);
        assert_eq!(tween.value(), [9., 9.]);
    }
}
