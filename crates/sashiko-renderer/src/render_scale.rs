use sashiko_renderer_core::graph::GraphError;

/// Per-axis percentage of the display size used to render the 3D scene.
/// A scene extent override takes precedence. HUD and display readback
/// always retain the requested output resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderScale(u8);

impl Default for RenderScale {
    fn default() -> Self {
        Self(100)
    }
}

impl RenderScale {
    pub fn percent(percent: u8) -> Result<Self, GraphError> {
        if !(50..=100).contains(&percent) {
            return Err(GraphError::invalid_input(
                "render scale must be 50..=100 percent",
            ));
        }
        Ok(Self(percent))
    }

    pub fn as_percent(self) -> u8 {
        self.0
    }

    pub fn extent(self, display: [u32; 2]) -> [u32; 2] {
        display.map(|x| ((u64::from(x) * u64::from(self.0) + 50) / 100) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_rounds_each_axis_without_empty_pixels_or_overflow() {
        for invalid in [0, 49, 101, 255] {
            assert!(RenderScale::percent(invalid).is_err());
        }
        let half = RenderScale::percent(50).unwrap();
        assert_eq!(half.extent([1, 23]), [1, 12]);
        assert_eq!(half.extent([u32::MAX, 2]), [1 << 31, 1]);
        assert_eq!(RenderScale::percent(67).unwrap().extent([41, 23]), [27, 15]);
        assert_eq!(RenderScale::default().extent([u32::MAX, 1]), [u32::MAX, 1]);
    }
}
