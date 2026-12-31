//! The windows that are minimized, which libwebrtc leaves out of what can be
//! shared as they give no picture: the share panel lists them too, and
//! brings one back as it's picked. Windows alone; elsewhere there are none.

/// The minimized windows a taskbar would show, by the id a window is shared
/// with and its title: not this process's.
pub fn list() -> Vec<(u64, String)> {
    #[cfg(windows)]
    {
        native::list()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Whether the window is minimized.
pub fn is(window: u64) -> bool {
    #[cfg(windows)]
    {
        native::is(window)
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        false
    }
}

/// Brings a minimized window back as it was, and waits a moment for it.
pub fn restore(window: u64) {
    #[cfg(windows)]
    native::restore(window);
    #[cfg(not(windows))]
    let _ = window;
}

#[cfg(windows)]
mod native {
    use std::{
        ffi::c_void,
        time::{Duration, Instant},
    };

    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM, TRUE},
            Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
            UI::WindowsAndMessaging::{
                EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, GetWindowTextW,
                GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, ShowWindowAsync,
                WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
            },
        },
        core::BOOL,
    };

    /// How long a program has to bring its window back.
    const PATIENCE: Duration = Duration::from_millis(500);

    fn handle(window: u64) -> HWND {
        HWND(window as usize as *mut c_void)
    }

    pub(super) fn is(window: u64) -> bool {
        // SAFETY: only asks about the window; false for one that's gone.
        unsafe { IsIconic(handle(window)) }.as_bool()
    }

    pub(super) fn restore(window: u64) {
        if !is(window) {
            return;
        }
        // SAFETY: only asks its program to show it, without waiting for one
        // that hangs.
        let asked = unsafe { ShowWindowAsync(handle(window), SW_RESTORE) };
        if !asked.as_bool() {
            tracing::warn!("could not bring a minimized window back");
            return;
        }
        let until = Instant::now() + PATIENCE;
        while is(window) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub(super) fn list() -> Vec<(u64, String)> {
        let mut found: Vec<(u64, String)> = Vec::new();
        // SAFETY: the callback runs only within this call, with the pointer
        // to `found`, which outlives it and nothing else touches meanwhile.
        let listed = unsafe { EnumWindows(Some(each), LPARAM(&raw mut found as isize)) };
        if let Err(error) = listed {
            tracing::warn!(%error, "could not list the minimized windows");
        }
        found
    }

    /// # Safety
    ///
    /// `found` is the pointer [`list`] passes.
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: as this function's own; the rest only asks about the window.
        unsafe {
            if let Some(title) = minimized(window) {
                let found = &mut *(found.0 as *mut Vec<(u64, String)>);
                found.push((window.0 as u64, title));
            }
        }
        TRUE
    }

    /// The title of a minimized window that a taskbar shows.
    ///
    /// # Safety
    ///
    /// `window` is a window's handle, or was.
    unsafe fn minimized(window: HWND) -> Option<String> {
        // SAFETY: each call only asks about the window, into a place of the
        // size it's told.
        unsafe {
            if !IsWindowVisible(window).as_bool() || !IsIconic(window).as_bool() {
                return None;
            }
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&raw mut process));
            if process == 0 || process == std::process::id() {
                return None;
            }
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
            let owned = GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
            if style & WS_EX_TOOLWINDOW.0 != 0 || owned && style & WS_EX_APPWINDOW.0 == 0 {
                return None;
            }
            // Kept out of sight, as an app of Windows' own that sleeps.
            let mut cloaked = 0u32;
            let asked = DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as u32,
            );
            if asked.is_ok() && cloaked != 0 {
                return None;
            }
            let mut title = [0u16; 512];
            let length = GetWindowTextW(window, &mut title);
            let title = String::from_utf16_lossy(title.get(..length as usize)?);
            (!title.trim().is_empty()).then_some(title)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_window_that_has_gone_is_not_minimized() {
        assert!(!super::is(0));
        super::restore(0);
    }
}
