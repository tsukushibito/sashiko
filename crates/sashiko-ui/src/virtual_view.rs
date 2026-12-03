//! Geometry for a vertical virtual list or a row-major uniform grid.
//! The application owns the items and their stable keys. Only materialized
//! items need an Element, text layout, or entry in the retained tree.
use crate::Rect;

/// What a selection follows when a collection changes its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionTarget<K> {
    Item(K),
    Slot(usize),
}

impl<K> CollectionTarget<K> {
    pub fn resolve(&self, len: usize, locate: impl FnOnce(&K) -> Option<usize>) -> Option<usize> {
        match self {
            Self::Item(key) => locate(key),
            Self::Slot(slot) => Some(*slot),
        }
        .filter(|&i| i < len)
    }
}
use std::{num::NonZeroUsize, ops::Range};

#[derive(Clone, Copy, Debug)]
pub struct ScrollAnchor {
    key: u64,
    index: usize,
    within_row: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct VirtualGrid {
    count: usize,
    columns: NonZeroUsize,
    row_height: f64,
    viewport: [f32; 2],
    offset: f64,
}

impl VirtualGrid {
    pub fn list(count: usize, row_height: f32, viewport: [f32; 2]) -> Option<Self> {
        Self::new(count, NonZeroUsize::MIN, row_height, viewport)
    }

    /// One column gives a fixed-height virtual list.
    pub fn new(
        count: usize,
        columns: NonZeroUsize,
        row_height: f32,
        viewport: [f32; 2],
    ) -> Option<Self> {
        (row_height.is_finite()
            && row_height > 0.
            && viewport.iter().all(|v| v.is_finite() && *v > 0.))
        .then_some(Self {
            count,
            columns,
            row_height: row_height.into(),
            viewport,
            offset: 0.,
        })
    }

    pub fn max_offset(&self) -> f64 {
        (self.count.div_ceil(self.columns.get()) as f64 * self.row_height
            - f64::from(self.viewport[1]))
        .max(0.)
    }

    pub fn offset(&self) -> f64 {
        self.offset
    }

    /// Thumb origin and extent on a vertical track matching the viewport.
    pub fn thumb(&self, minimum: f32) -> [f32; 2] {
        let height = f64::from(self.viewport[1]);
        let max = self.max_offset();
        let size = (height * height / (height + max))
            .max(f64::from(minimum))
            .min(height);
        let top = if max > 0. {
            (height - size) * self.offset / max
        } else {
            0.
        };
        [top as f32, size as f32]
    }

    pub fn drag_thumb(&mut self, top: f32, minimum: f32) {
        let travel = self.viewport[1] - self.thumb(minimum)[1];
        if travel > 0. {
            self.scroll_to(f64::from(top / travel) * self.max_offset());
        }
    }

    pub fn scroll_to(&mut self, offset: f64) {
        if !offset.is_nan() {
            self.offset = offset.clamp(0., self.max_offset());
        }
    }

    pub fn visible(&self, overscan_rows: usize) -> Range<usize> {
        let first = (self.offset / self.row_height).floor() as usize;
        let end = ((self.offset + f64::from(self.viewport[1])) / self.row_height).ceil() as usize;
        let index = |row: usize| row.saturating_mul(self.columns.get()).min(self.count);
        index(first.saturating_sub(overscan_rows))..index(end.saturating_add(overscan_rows))
    }

    /// Coordinates relative to the clipping parent, including partial rows.
    pub fn bounds(&self, index: usize) -> Option<Rect> {
        if index >= self.count {
            return None;
        }
        let col = index % self.columns.get();
        let edge = |column: usize| {
            (column as f64 * f64::from(self.viewport[0]) / self.columns.get() as f64) as f32
        };
        let y = (index / self.columns.get()) as f64 * self.row_height - self.offset;
        Some(Rect {
            min: [edge(col), y as f32],
            max: [edge(col + 1), (y + self.row_height) as f32],
        })
    }

    pub fn anchor(&self, key_at: impl FnOnce(usize) -> u64) -> Option<ScrollAnchor> {
        let index = self.visible(0).next()?;
        Some(ScrollAnchor {
            key: key_at(index),
            index,
            within_row: self.offset % self.row_height,
        })
    }

    /// After reflow or a data change, restore the first visible item's key.
    /// A removed key falls back to the old ordinal, bounded by the new end.
    pub fn restore(&mut self, anchor: ScrollAnchor, locate: impl FnOnce(u64) -> Option<usize>) {
        let index = locate(anchor.key)
            .filter(|&i| i < self.count)
            .unwrap_or(anchor.index.min(self.count.saturating_sub(1)));
        self.scroll_to(
            (index / self.columns.get()) as f64 * self.row_height
                + anchor.within_row.min(self.row_height),
        );
    }

    pub fn reveal(&mut self, index: usize) {
        if index >= self.count {
            return;
        }
        let top = (index / self.columns.get()) as f64 * self.row_height;
        let bottom = top + self.row_height;
        self.scroll_to(
            self.offset
                .max(bottom - f64::from(self.viewport[1]))
                .min(top),
        );
    }
}
