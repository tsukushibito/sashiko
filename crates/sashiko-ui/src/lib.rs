//! Device-independent widgets, layout and paint commands in logical coordinates.
//! Use [`widgets::Screen`] for retained controls and [`studio::Studio`] for authoring tools.
//! [`canvas::CanvasScaler`] maps a physical viewport to their shared logical coordinates.
//! The application passes the resulting [`DisplayList`] to `sashiko-ui-renderer`.

pub mod canvas;
pub mod editor;
pub mod studio;
pub mod style;
pub mod text;
pub mod tween;
pub mod virtual_view;
pub mod widgets;
pub mod workspace;

/// Half-open rectangle measured from the top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

impl Rect {
    pub const UNIT: Self = Self {
        min: [0.; 2],
        max: [1.; 2],
    };
    pub fn xywh(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            min: [x, y],
            max: [x + w, y + h],
        }
    }
    pub fn size(self) -> [f32; 2] {
        [self.max[0] - self.min[0], self.max[1] - self.min[1]]
    }
    pub fn center(self) -> [f32; 2] {
        [
            self.min[0].midpoint(self.max[0]),
            self.min[1].midpoint(self.max[1]),
        ]
    }
    pub fn inset(self, amount: f32) -> Self {
        Self {
            min: self.min.map(|v| v + amount),
            max: self.max.map(|v| v - amount),
        }
    }
    pub fn contains(self, point: [f32; 2]) -> bool {
        (0..2).all(|i| point[i] >= self.min[i] && point[i] < self.max[i])
    }
    pub fn intersection(self, other: Self) -> Option<Self> {
        let rect = Self {
            min: [self.min[0].max(other.min[0]), self.min[1].max(other.min[1])],
            max: [self.max[0].min(other.max[0]), self.max[1].min(other.max[1])],
        };
        (rect.min[0] < rect.max[0] && rect.min[1] < rect.max[1]).then_some(rect)
    }
}

/// Application-owned image identity, resolved for each graph recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageId {
    Asset(u64),
    Glyph(text::GlyphId),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint {
    /// Premultiplied linear RGBA.
    Fill([f32; 4]),
    Image(ImageId),
    /// Radius and optional inset border width in logical pixels.
    Rounded {
        color: [f32; 4],
        radius: f32,
        stroke: f32,
    },
    Line {
        from: [f32; 2],
        to: [f32; 2],
        width: f32,
        color: [f32; 4],
    },
    /// A linear premultiplied texture or a straight-alpha sRGB photo.
    Texture {
        image: ImageId,
        uv: Rect,
        srgb: bool,
        radius: f32,
        tint: [f32; 4],
    },
    /// The full signed interval represented by the texture, in logical pixels.
    Distance {
        glyph: text::GlyphId,
        color: [f32; 4],
        range: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Draw {
    pub bounds: Rect,
    pub clip: Option<Rect>,
    pub paint: Paint,
}

/// Owns a prepared frame's commands in painter's order.
pub struct DisplayList {
    draws: Vec<Draw>,
    limit: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawCapacity {
    pub required: usize,
}

impl DisplayList {
    pub fn with_capacity(limit: usize) -> Self {
        Self {
            draws: Vec::with_capacity(limit),
            limit,
        }
    }

    /// Replace the entire frame, retaining the previous one on capacity failure.
    pub fn replace(&mut self, draws: &[Draw]) -> Result<(), DrawCapacity> {
        if draws.len() > self.limit {
            return Err(DrawCapacity {
                required: draws.len(),
            });
        }
        self.draws.clear();
        self.draws.extend_from_slice(draws);
        Ok(())
    }

    pub fn draws(&self) -> &[Draw] {
        &self.draws
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_update_preserves_the_previous_frame() {
        let draw = Draw {
            bounds: Rect {
                min: [0.0; 2],
                max: [1.0; 2],
            },
            clip: None,
            paint: Paint::Image(ImageId::Asset(12)),
        };
        let mut list = DisplayList::with_capacity(1);
        list.replace(&[draw]).unwrap();
        assert_eq!(list.replace(&[draw; 2]), Err(DrawCapacity { required: 2 }));
        assert_eq!(list.draws(), &[draw]);
    }
}
