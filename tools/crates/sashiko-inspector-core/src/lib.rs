//! Development-only control and recording for games that implement the inspection ports.
pub mod jobs;
pub mod media;
mod protocol;
pub mod report;
mod session;
mod stdio;

pub use session::{Notification, Session};
pub use stdio::{StdioPort, serve_stdio};

#[cfg(test)]
mod input_tests;
