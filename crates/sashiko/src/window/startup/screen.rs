//! A disabled child covers the client area during load. Only this child
//! receives GDI drawing. The parent belongs exclusively to DXGI or Vulkan.
use super::*;
use crate::intro::Intro;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};

pub(super) struct Screen {
    hwnd: HWND,
    dc: HDC,
    bitmap: HBITMAP,
    fonts: [HFONT; 2],
    width: i32,
    height: i32,
    art: Option<Intro>,
    loading: LoadingScreen,
    background: Vec<u32>,
}

impl Screen {
    pub(super) fn new(
        window: &Window,
        extent: [u32; 2],
        options: StartupOptions,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let RawWindowHandle::Win32(parent) = window.window_handle()?.as_raw() else {
            return Err("Win32 window required".into());
        };
        let [w, h] = extent;
        if w < 320 || h < 180 || w < h / 2 || w > 8192 || h > 8192 {
            return Err("invalid startup extent".into());
        }
        let (width, height) = (w as i32, h as i32);
        let mut screen = Self {
            hwnd: null_mut(),
            dc: null_mut(),
            bitmap: null_mut(),
            fonts: [null_mut(); 2],
            width,
            height,
            loading: options.loading,
            art: options.intro.then(|| Intro::new(extent)),
            background: vec![options.loading.background; w as usize * h as usize],
        };
        // SAFETY: Called on the parent window's owning thread. STATIC is a
        // system class, and all native resources are owned until Screen::drop.
        unsafe {
            screen.hwnd = CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                null_mut(),
                WS_CHILD | WS_VISIBLE | WS_DISABLED,
                0,
                0,
                width,
                height,
                parent.hwnd.get() as HWND,
                null_mut(),
                null_mut(),
                null_mut(),
            );
            if screen.hwnd.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            let dest = GetDC(screen.hwnd);
            if dest.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            screen.dc = CreateCompatibleDC(dest);
            screen.bitmap = CreateCompatibleBitmap(dest, width, height);
            ReleaseDC(screen.hwnd, dest);
            if screen.dc.is_null() || screen.bitmap.is_null() {
                return Err("startup back buffer failed".into());
            }
            SelectObject(screen.dc, screen.bitmap);
            SetBkMode(screen.dc, TRANSPARENT as i32);
            for (font, divisor) in screen.fonts.iter_mut().zip([20, 39]) {
                *font = CreateFontW(
                    -(height / divisor).max(14),
                    0,
                    0,
                    0,
                    500,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    ANTIALIASED_QUALITY as u32,
                    0,
                    windows_sys::w!("Yu Gothic UI"),
                );
            }
        }
        Ok(screen)
    }

    pub(super) fn draw(&mut self, time: Duration, done: bool, stage: &str, error: Option<&str>) {
        let (w, h) = (self.width, self.height);
        if done {
            self.art = None;
        }
        let pixels = if let Some(art) = &mut self.art {
            art.draw(time)
        } else {
            let unit = (h / 100).max(3);
            for i in 0..7 {
                let color = if (time.as_millis() / 125) % 7 == i as u128 {
                    self.loading.accent
                } else {
                    0x486078
                };
                let x = w / 2 + (i - 3) * unit * 3 - unit;
                for y in h * 61 / 100..h * 61 / 100 + unit / 2 {
                    let start = (y * w + x) as usize;
                    self.background[start..start + (unit * 2) as usize].fill(color);
                }
            }
            &self.background
        };
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: The top-down buffer holds w*h 32-bit pixels and remains
        // live through the copy. Text uses counted, stack-backed UTF-16.
        unsafe {
            SetDIBitsToDevice(
                self.dc,
                0,
                0,
                w as u32,
                h as u32,
                0,
                0,
                0,
                h as u32,
                pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
            );
            if done {
                for (i, text) in [
                    if error.is_some() {
                        "起動できませんでした"
                    } else {
                        self.loading.title
                    },
                    error.unwrap_or(stage),
                ]
                .into_iter()
                .enumerate()
                {
                    let mut buf = [0u16; 512];
                    let mut n = 0;
                    for (dst, src) in buf.iter_mut().zip(text.encode_utf16()) {
                        *dst = src;
                        n += 1;
                    }
                    let y = if i == 0 { h * 42 / 100 } else { h * 51 / 100 };
                    let mut rect = RECT {
                        left: w / 12,
                        top: y,
                        right: w - w / 12,
                        bottom: y + h / 12,
                    };
                    SelectObject(self.dc, self.fonts[i]);
                    SetTextColor(self.dc, if i == 0 { 0x00eaf5ff } else { 0x00dcc6b4 });
                    DrawTextW(
                        self.dc,
                        buf.as_ptr(),
                        n,
                        &mut rect,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                    );
                }
            }
            let dest = GetDC(self.hwnd);
            if !dest.is_null() {
                BitBlt(dest, 0, 0, w, h, self.dc, 0, 0, SRCCOPY);
                ReleaseDC(self.hwnd, dest);
            }
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        // SAFETY: Release the memory DC before deleting selected objects.
        // The UI thread still owns the parent during all cleanup paths.
        unsafe {
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
            for object in [self.bitmap, self.fonts[0], self.fonts[1]] {
                if !object.is_null() {
                    DeleteObject(object);
                }
            }
            if !self.hwnd.is_null() {
                DestroyWindow(self.hwnd);
            }
        }
    }
}
