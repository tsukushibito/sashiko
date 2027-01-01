//! Read-only indicators. The host owns the values and the animation clock.
use super::{Axis, ViewError};
use crate::{
    Rect,
    style::{Color, opacity},
};
use std::time::Duration;

/// Premultiplied linear RGBA colors shared by gauges and progress bars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarStyle {
    pub track: Color,
    pub fill: Color,
    /// Rows fill left to right, columns bottom to top.
    pub axis: Axis,
}

impl Default for BarStyle {
    fn default() -> Self {
        Self {
            track: [0.015, 0.025, 0.04, 1.],
            fill: [0.15, 0.55, 0.95, 1.],
            axis: Axis::Row,
        }
    }
}

impl BarStyle {
    fn paint(self, bounds: Rect, fraction: f64, mut fill: impl FnMut(Rect, Color)) {
        fill(bounds, self.track);
        if fraction <= 0. {
            return;
        }
        let mut bar = bounds;
        if fraction < 1. {
            let edge = |start: f32, end: f32| {
                let start = f64::from(start);
                (start + (f64::from(end) - start) * fraction) as f32
            };
            match self.axis {
                Axis::Row => bar.max[0] = edge(bounds.min[0], bounds.max[0]),
                Axis::Column => bar.min[1] = edge(bounds.max[1], bounds.min[1]),
            }
        }
        fill(bar, self.fill);
    }
}

/// A current reading such as HP, clamped to the displayed range.
/// The value and bounds must be finite, with `min < max`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gauge {
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub style: BarStyle,
}

impl Gauge {
    /// Start with a zero-based, horizontal gauge.
    pub fn new(value: f32, max: f32) -> Self {
        Self {
            value,
            min: 0.,
            max,
            style: BarStyle {
                fill: [0.2, 0.95, 0.52, 1.],
                ..BarStyle::default()
            },
        }
    }

    pub(crate) fn validate(self) -> Result<(), ViewError> {
        if !self.value.is_finite()
            || !self.min.is_finite()
            || !self.max.is_finite()
            || self.min >= self.max
        {
            return Err(ViewError::InvalidIndicator);
        }
        Ok(())
    }

    pub(crate) fn paint(self, bounds: Rect, fill: impl FnMut(Rect, Color)) {
        // Subtract in f64 so even a range spanning both f32 extremes is finite.
        let min = f64::from(self.min);
        let fraction = (f64::from(self.value) - min) / (f64::from(self.max) - min);
        self.style.paint(bounds, fraction, fill);
    }
}

/// Completion of a task. Finite fractions are clamped to 0..=1 when painted.
/// Use [`Spinner`] when the amount of work is unknown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProgressBar {
    pub fraction: f32,
    pub style: BarStyle,
}

impl ProgressBar {
    pub fn new(fraction: f32) -> Self {
        Self {
            fraction,
            style: BarStyle::default(),
        }
    }

    pub(crate) fn validate(self) -> Result<(), ViewError> {
        self.fraction
            .is_finite()
            .then_some(())
            .ok_or(ViewError::InvalidIndicator)
    }

    pub(crate) fn paint(self, bounds: Rect, fill: impl FnMut(Rect, Color)) {
        self.style.paint(bounds, f64::from(self.fraction), fill);
    }
}

/// Indeterminate activity in a centered square fitted to the shorter dimension.
/// Pass the elapsed animation time on each update. A fixed time freezes the spinner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spinner {
    head: usize,
    pub color: Color,
}

impl Spinner {
    /// One fill per dot. Reserve this many commands even when partially clipped.
    pub const DRAWS: usize = 12;

    /// One clockwise revolution per second, starting at twelve o'clock.
    pub fn new(elapsed: Duration) -> Self {
        Self {
            head: (u64::from(elapsed.subsec_nanos()) * Self::DRAWS as u64 / 1_000_000_000) as usize,
            color: [1.; 4],
        }
    }

    pub(crate) fn paint(self, bounds: Rect, mut fill: impl FnMut(Rect, Color)) {
        // Sample a circle at 30 degree intervals. The canvas needs only solid fills.
        const C: f32 = 0.866_025_4;
        const SIN: [f32; Spinner::DRAWS] = [0., 0.5, C, 1., C, 0.5, 0., -0.5, -C, -1., -C, -0.5];
        let [w, h] = bounds.size();
        let side = w.min(h);
        let left = bounds.min[0] + (w - side) * 0.5;
        let top = bounds.min[1] + (h - side) * 0.5;
        let dot = side * 0.12;
        let radius = (side - dot) * 0.5;
        for (i, sin) in SIN.iter().enumerate() {
            let cos = SIN[(i + Self::DRAWS / 4) % Self::DRAWS];
            let rect = Rect::xywh(
                left + radius * (1. + sin),
                top + radius * (1. - cos),
                dot,
                dot,
            );
            let age = (self.head + Self::DRAWS - i) % Self::DRAWS;
            fill(
                rect,
                opacity(self.color, 1. - age as f32 / Self::DRAWS as f32),
            );
        }
    }
}
