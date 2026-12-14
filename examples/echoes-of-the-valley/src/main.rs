#![cfg_attr(
    all(windows, feature = "desktop", not(feature = "capture")),
    windows_subsystem = "windows"
)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    echoes_of_the_valley::run()
}
