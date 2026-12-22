//! Backend-independent Windows presentation requests and outcomes.
//!
//! Enable `presentation` together with `vulkan` or `d3d12`. The application owns
//! its event loop; each native presenter retains the window it uses. Readiness
//! never implies a wait, and accepted presentation does not prove display time.

#[cfg(all(windows, any(feature = "vulkan", feature = "d3d12")))]
mod window;
#[cfg(all(windows, any(feature = "vulkan", feature = "d3d12")))]
pub(crate) use window::HostWindow;

/// Display scheduling policy. Unsupported requests fail at configuration time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresentMode {
    /// Queue each image for a refresh interval.
    #[default]
    Fifo,
    /// Allow the image to be shown without waiting for a refresh. May tear.
    Immediate,
    /// Keep only the latest pending image for the next refresh (Vulkan only).
    Mailbox,
}

impl std::str::FromStr for PresentMode {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "fifo" => Ok(Self::Fifo),
            "immediate" => Ok(Self::Immediate),
            "mailbox" => Ok(Self::Mailbox),
            _ => Err("expected fifo, immediate or mailbox"),
        }
    }
}

/// Explicit presentation capacity, independent of Graph execution capacity.
#[derive(Clone, Copy, Debug)]
pub struct PresentationConfig {
    /// Maximum simultaneously retained presentation submissions.
    pub max_frames: usize,
    /// Bound on retired swapchain generations where the backend retains them.
    /// A backend which resizes its current chain waits for readiness by returning
    /// `NotReady`, without creating an additional chain for the same window.
    pub max_retired_swapchains: usize,
    /// Desired image count, between 2 and 16. Surface limits can raise or cap the
    /// actual count; presentation slots and image indices remain independent.
    pub desired_images: u32,
    /// Desired presentation mode, independent of application frame pacing.
    pub present_mode: PresentMode,
}

impl Default for PresentationConfig {
    fn default() -> Self {
        Self {
            max_frames: 2,
            max_retired_swapchains: 2,
            desired_images: 3,
            present_mode: PresentMode::Fifo,
        }
    }
}

#[cfg(any(feature = "vulkan", all(feature = "d3d12", windows), test))]
impl PresentationConfig {
    pub(crate) fn has_valid_capacities(self) -> bool {
        self.max_frames != 0
            && self.max_frames <= u32::MAX as usize
            && self.max_retired_swapchains != 0
            && self.max_retired_swapchains <= u32::MAX as usize
            && (2..=16).contains(&self.desired_images)
    }
}

/// Outcome shared by both native presenters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentOutcome {
    /// The presentation request was accepted, without proving that its image
    /// reached the display or that GPU/presentation resources have retired.
    Presented { suboptimal: bool },
    /// An image, execution slot or presentation queue is temporarily unavailable.
    /// No implicit CPU/GPU wait was added. A previously accepted rendering submit
    /// may remain pending even when its presentation request was not accepted.
    NotReady,
    /// The swapchain was recreated/resized. Rebuild for `Presenter::extent()`.
    Recreated,
    /// Presentation needs a new swapchain extent. Call `prepare` before rebuilding;
    /// previously accepted GPU and presentation work may still remain pending.
    RecreateRequired,
    /// The requested window extent is zero; no acquisition is attempted.
    Suspended,
}

#[cfg(test)]
mod tests {
    use super::{PresentMode, PresentationConfig};

    #[test]
    fn present_modes_are_explicit() {
        assert_eq!(
            PresentationConfig::default().present_mode,
            PresentMode::Fifo
        );
        for (name, expected) in [
            ("fifo", PresentMode::Fifo),
            ("immediate", PresentMode::Immediate),
            ("mailbox", PresentMode::Mailbox),
        ] {
            assert_eq!(name.parse(), Ok(expected));
        }
        assert!("auto".parse::<PresentMode>().is_err());
    }

    #[test]
    fn presentation_capacity_contract_is_backend_independent() {
        let config = PresentationConfig::default();
        assert!(config.has_valid_capacities());
        for desired_images in [0, 1, 17, u32::MAX] {
            assert!(
                !PresentationConfig {
                    desired_images,
                    ..config
                }
                .has_valid_capacities()
            );
        }
        for desired_images in [2, 16] {
            assert!(
                PresentationConfig {
                    desired_images,
                    ..config
                }
                .has_valid_capacities()
            );
        }
        assert!(
            !PresentationConfig {
                max_frames: 0,
                ..config
            }
            .has_valid_capacities()
        );
        assert!(
            !PresentationConfig {
                max_retired_swapchains: 0,
                ..config
            }
            .has_valid_capacities()
        );
    }
}
