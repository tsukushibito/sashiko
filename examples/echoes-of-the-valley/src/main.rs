#![cfg_attr(
    all(windows, feature = "desktop", not(feature = "capture")),
    windows_subsystem = "windows"
)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let result = echoes_of_the_valley::run();
    // Double-click launches have no console for missing preparation steps.
    #[cfg(all(windows, feature = "desktop", not(feature = "capture")))]
    if let Err(error) = &result
        && std::env::args_os().len() == 1
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        let title = wide("Echoes of the Valley");
        let message = wide(&error.to_string());
        // SAFETY: Both UTF-16 buffers are terminated and live through this
        // synchronous call. A null owner is valid before a window exists.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                message.as_ptr(),
                title.as_ptr(),
                MB_ICONERROR,
            );
        }
    }
    result
}
