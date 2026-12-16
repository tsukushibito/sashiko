//! Fixed-tick character control independent of mesh data, physics and rendering.
mod action;
pub mod balance;
mod directional;
mod ik;
mod locomotion;
mod plant;

pub use action::{
    Action, ActionClip, ActionSet, Character, Handle, Interrupt, Notification, Rejection, Slot,
    TickResult,
};
pub use directional::{AirClips, DirectionalPose, DirectionalSet, TravelState};
pub use ik::{LegIk, LegPose};
pub use locomotion::{Gaits, Locomotion, Movement};
pub use plant::{
    FootContact, FootPlacement, FootSupport, FootTarget, LegChain, PlantSettings, PlantedFoot,
    SoleBounds,
};
