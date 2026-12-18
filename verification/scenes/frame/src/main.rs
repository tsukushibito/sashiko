//! Render only the requested fixture. The profiler never reads back QA images.
#[cfg(all(windows, feature = "native"))]
mod desktop;
#[cfg(any(test, all(windows, feature = "native")))]
mod scene;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(all(windows, feature = "native"))]
    return desktop::run();

    #[cfg(not(all(windows, feature = "native")))]
    Err("frame-scene requires Windows and the native feature".into())
}
