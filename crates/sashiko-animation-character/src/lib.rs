//! Fixed-tick character control independent of mesh data and rendering.
mod directional;
mod locomotion;
pub use directional::{AirClips, DirectionalPose, DirectionalSet, TravelState};
pub use locomotion::{Gaits, Locomotion, Movement};
mod action;
pub use action::{
    Action, ActionClip, ActionSet, Character, Handle, Interrupt, Notification, Rejection, Slot,
    TickResult,
};
