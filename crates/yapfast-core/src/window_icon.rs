//! The icon of the program a window belongs to, as the taskbar shows it, for
//! the list of windows to share. Windows alone: elsewhere there's none.

/// A program's icon: straight RGBA, four bytes a pixel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowIcon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The icon of `window`, by the id [`crate::stream_worker::shareable`] lists
/// it with. It asks the window's program, which gets a moment to answer, so
/// not from the interface's thread.
pub fn of_window(window: u64) -> Option<WindowIcon> {
    #[cfg(windows)]
    {
        native::of_window(window)
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

/// Windows' pixels, blue first, as RGBA. An icon from before Windows XP has
/// no opacity of its own: there `mask` says what's clear, white where it is.
#[cfg(any(windows, test))]
fn from_bgra(mut pixels: Vec<u8>, mask: Option<&[u8]>) -> Vec<u8> {
    let opaque = pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0);
    for (at, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        pixel.swap(0, 2);
        if !opaque {
            let clear = mask
                .and_then(|mask| mask.get(at * 4))
                .is_some_and(|&white| white != 0);
            pixel[3] = if clear { 0 } else { 255 };
        }
    }
    pixels
}

#[cfg(windows)]
mod native {
    use std::ffi::c_void;

    use windows::{
        Win32::{
            Foundation::{CloseHandle, HWND, LPARAM, WPARAM},
            Graphics::Gdi::{
                BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC,
                GetDIBits, GetObjectW, HBITMAP, ReleaseDC,
            },
            System::Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
            UI::WindowsAndMessaging::{
                DestroyIcon, GCLP_HICON, GCLP_HICONSM, GET_CLASS_LONG_INDEX, GetClassLongPtrW,
                GetIconInfo, GetWindowThreadProcessId, HICON, ICON_BIG, ICON_SMALL2, ICONINFO,
                PrivateExtractIconsW, SMTO_ABORTIFHUNG, SMTO_BLOCK, SendMessageTimeoutW,
                WM_GETICON,
            },
        },
        core::PWSTR,
    };

    use super::{WindowIcon, from_bgra};

    /// How long a program has to answer, in milliseconds.
    const PATIENCE: u32 = 60;
    /// The size to take an icon from a program's file at.
    const SIDE: i32 = 48;

    pub(super) fn of_window(window: u64) -> Option<WindowIcon> {
        let window = HWND(window as usize as *mut c_void);
        asked(window)
            .or_else(|| classes(window))
            // SAFETY: the icon is the program's own and stays its to destroy.
            .and_then(|icon| unsafe { read(icon) })
            .or_else(|| of_file(window))
    }

    /// The icon the window says it has.
    fn asked(window: HWND) -> Option<HICON> {
        [ICON_BIG, ICON_SMALL2].into_iter().find_map(|kind| {
            let mut icon = 0usize;
            // SAFETY: a message without pointers, and a place for its answer
            // that outlives the call; a window that hangs or has gone ends it.
            let answered = unsafe {
                SendMessageTimeoutW(
                    window,
                    WM_GETICON,
                    WPARAM(kind as usize),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG | SMTO_BLOCK,
                    PATIENCE,
                    Some(&raw mut icon),
                )
            };
            (answered.0 != 0 && icon != 0).then_some(HICON(icon as *mut c_void))
        })
    }

    /// The icon its kind of window has.
    fn classes(window: HWND) -> Option<HICON> {
        [GCLP_HICON, GCLP_HICONSM]
            .into_iter()
            .find_map(|index: GET_CLASS_LONG_INDEX| {
                // SAFETY: reads a value of the window's class; 0 for none.
                let icon = unsafe { GetClassLongPtrW(window, index) };
                (icon != 0).then_some(HICON(icon as *mut c_void))
            })
    }

    /// The first icon in its program's file.
    fn of_file(window: HWND) -> Option<WindowIcon> {
        // PrivateExtractIconsW takes a path of this length and no other.
        let mut path = [0u16; 260];
        let mut length = path.len() as u32;
        let mut process = 0;
        let mut icons = [HICON::default()];
        // SAFETY: each buffer outlives its call and is as long as it says; the
        // process's handle is closed, and the icon taken here destroyed.
        unsafe {
            GetWindowThreadProcessId(window, Some(&raw mut process));
            if process == 0 {
                return None;
            }
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
            let named = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &raw mut length,
            );
            let _ = CloseHandle(handle);
            named.ok()?;
            let found = PrivateExtractIconsW(&path, 0, SIDE, SIDE, Some(&mut icons), None, 0);
            if found == 0 || found == u32::MAX || icons[0].is_invalid() {
                return None;
            }
            let read = read(icons[0]);
            let _ = DestroyIcon(icons[0]);
            read
        }
    }

    /// An icon's pixels.
    ///
    /// # Safety
    ///
    /// `icon` is an icon's handle, or was: one that has gone reads as none.
    unsafe fn read(icon: HICON) -> Option<WindowIcon> {
        let mut info = ICONINFO::default();
        // SAFETY: `info` outlives the call, and its bitmaps, which are copies
        // for this caller, are deleted below.
        unsafe {
            GetIconInfo(icon, &raw mut info).ok()?;
            let read = pixels(info.hbmColor).map(|(width, height, colours)| {
                let mask = pixels(info.hbmMask)
                    .filter(|(across, down, _)| (*across, *down) == (width, height));
                WindowIcon {
                    width,
                    height,
                    rgba: from_bgra(colours, mask.as_ref().map(|(_, _, mask)| mask.as_slice())),
                }
            });
            for bitmap in [info.hbmColor, info.hbmMask] {
                if !bitmap.is_invalid() {
                    let _ = DeleteObject(bitmap.into());
                }
            }
            read
        }
    }

    /// A bitmap's size and its pixels, from the top, four bytes each.
    ///
    /// # Safety
    ///
    /// `bitmap` is a bitmap's handle, or none.
    unsafe fn pixels(bitmap: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
        if bitmap.is_invalid() {
            return None;
        }
        let mut described = BITMAP::default();
        // SAFETY: the description and the pixels are as long as each call is
        // told, and the screen's context is let go of.
        unsafe {
            let size = size_of::<BITMAP>() as i32;
            if GetObjectW(bitmap.into(), size, Some((&raw mut described).cast())) != size {
                return None;
            }
            let (width, height) = (described.bmWidth, described.bmHeight);
            if !(1..=512).contains(&width) || !(1..=512).contains(&height) {
                return None;
            }
            let mut wanted = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    // Below zero: from the top.
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; width as usize * height as usize * 4];
            let screen = GetDC(None);
            let lines = GetDIBits(
                screen,
                bitmap,
                0,
                height as u32,
                Some(pixels.as_mut_ptr().cast()),
                &raw mut wanted,
                DIB_RGB_COLORS,
            );
            ReleaseDC(None, screen);
            (lines == height).then_some((width as u32, height as u32, pixels))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icons_opacity_is_its_own_or_its_masks() {
        // Blue, green, red, opacity.
        let icon = vec![1, 2, 3, 128, 4, 5, 6, 0];
        assert_eq!(from_bgra(icon, None), [3, 2, 1, 128, 6, 5, 4, 0]);
        let old = vec![1, 2, 3, 0, 4, 5, 6, 0];
        let mask = [255, 255, 255, 0, 0, 0, 0, 0];
        assert_eq!(from_bgra(old, Some(&mask)), [3, 2, 1, 0, 6, 5, 4, 255]);
    }

    #[test]
    fn a_window_that_has_gone_has_no_icon() {
        assert_eq!(of_window(0), None);
    }
}
