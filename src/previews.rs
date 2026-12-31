//! Windows' own pictures of minimized windows, over the share panel's cards
//! (`yapfast_iced`'s share panel says where). A minimized window draws
//! nothing to capture, but the desktop keeps its last picture, as the taskbar
//! shows one, and paints it into another program's window when asked. It goes
//! over whatever that window draws there, so what the pointer brings up under
//! it shows by its fading.

use yapfast_iced::WindowPreview;

/// A place in the window's own pixels: left, top, right, bottom.
#[cfg(any(windows, test))]
type Edges = [i32; 4];

/// Where a picture of `size` goes to fit a card at `bounds`, and which part
/// of it shows as `clip` cuts it off, both in logical pixels, `scale` of the
/// window's own to one; none where nothing shows.
#[cfg(any(windows, test))]
fn place(size: (i32, i32), bounds: [f32; 4], clip: [f32; 4], scale: f32) -> Option<(Edges, Edges)> {
    // A minimized window without a picture kept is its title bar's stub.
    const LEAST: i32 = 64;
    if size.0 < LEAST || size.1 < LEAST {
        return None;
    }
    let (width, height) = (size.0 as f32, size.1 as f32);
    let [x, y, across, down] = bounds.map(|side| side * scale);
    let fit = (across / width).min(down / height);
    let (across_fit, down_fit) = (width * fit, height * fit);
    let (left, top) = (x + (across - across_fit) / 2.0, y + (down - down_fit) / 2.0);
    let [clip_x, clip_y, clip_across, clip_down] = clip.map(|side| side * scale);
    let (from_x, from_y) = (left.max(clip_x), top.max(clip_y));
    let (to_x, to_y) = (
        (left + across_fit).min(clip_x + clip_across),
        (top + down_fit).min(clip_y + clip_down),
    );
    if to_x - from_x < 1.0 || to_y - from_y < 1.0 {
        return None;
    }
    let edges = |sides: [f32; 4]| sides.map(|side| side.round() as i32);
    Some((
        edges([from_x, from_y, to_x, to_y]),
        edges([
            (from_x - left) / fit,
            (from_y - top) / fit,
            (to_x - left) / fit,
            (to_y - top) / fit,
        ]),
    ))
}

/// The window the pictures go in, before any do.
#[cfg(windows)]
pub fn over(window: windows_sys::Win32::Foundation::HWND) {
    native::over(window);
}

/// Shows these pictures in a window `width` logical pixels across, and takes
/// away those not among them. On the window's own thread.
pub fn show(width: f32, shown: &[WindowPreview]) {
    #[cfg(windows)]
    native::show(width, shown);
    #[cfg(not(windows))]
    let _ = (width, shown);
}

#[cfg(windows)]
mod native {
    use std::{cell::RefCell, collections::HashMap};

    use windows_sys::Win32::{
        Foundation::{HWND, RECT, SIZE},
        Graphics::Dwm::{
            DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE,
            DWM_TNP_VISIBLE, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail,
            DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
        },
        UI::WindowsAndMessaging::GetClientRect,
    };

    use super::{Edges, WindowPreview, place};

    /// One window's picture: Windows' handle on it, none where it wouldn't
    /// give one, and how it was last shown.
    struct Kept {
        thumbnail: Option<isize>,
        last: Option<(Edges, Edges, u8)>,
        hidden: bool,
    }

    #[derive(Default)]
    struct Pictures {
        over: HWND,
        kept: HashMap<u64, Kept>,
    }

    impl Default for Kept {
        fn default() -> Self {
            Self {
                thumbnail: None,
                last: None,
                hidden: true,
            }
        }
    }

    impl Kept {
        fn of(window: u64, over: HWND) -> Self {
            let mut thumbnail = 0;
            // SAFETY: the handles are only looked up, and the answer goes to
            // a place of its own.
            let asked =
                unsafe { DwmRegisterThumbnail(over, window as usize as HWND, &raw mut thumbnail) };
            if asked < 0 {
                tracing::info!(asked, "Windows gives no picture of a minimized window");
            }
            Self {
                thumbnail: (asked >= 0).then_some(thumbnail),
                ..Self::default()
            }
        }

        fn show(&mut self, preview: &WindowPreview, scale: f32) {
            let Some(thumbnail) = self.thumbnail else {
                return;
            };
            let mut size = SIZE { cx: 0, cy: 0 };
            // SAFETY: the thumbnail is this one's, registered and not let go.
            let asked = unsafe { DwmQueryThumbnailSourceSize(thumbnail, &raw mut size) };
            let placed = (asked >= 0)
                .then(|| place((size.cx, size.cy), preview.bounds, preview.clip, scale))
                .flatten()
                .map(|(into, from)| (into, from, preview.opacity));
            if placed == self.last && !self.hidden {
                return;
            }
            let rect = |[left, top, right, bottom]: Edges| RECT {
                left,
                top,
                right,
                bottom,
            };
            let (into, from, opacity) = placed.unwrap_or_default();
            let properties = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: if placed.is_some() {
                    DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | DWM_TNP_VISIBLE
                } else {
                    DWM_TNP_VISIBLE
                },
                rcDestination: rect(into),
                rcSource: rect(from),
                opacity,
                fVisible: placed.is_some().into(),
                fSourceClientAreaOnly: 0,
            };
            // SAFETY: as above, and the properties outlive the call.
            unsafe { DwmUpdateThumbnailProperties(thumbnail, &raw const properties) };
            self.hidden = placed.is_none();
            self.last = placed;
        }
    }

    impl Drop for Kept {
        fn drop(&mut self) {
            if let Some(thumbnail) = self.thumbnail {
                // SAFETY: registered by this and let go of once.
                unsafe { DwmUnregisterThumbnail(thumbnail) };
            }
        }
    }

    thread_local! {
        static PICTURES: RefCell<Pictures> = RefCell::default();
    }

    pub(super) fn over(window: HWND) {
        PICTURES.with_borrow_mut(|pictures| {
            if pictures.over != window {
                pictures.kept.clear();
                pictures.over = window;
            }
        });
    }

    pub(super) fn show(width: f32, shown: &[WindowPreview]) {
        PICTURES.with_borrow_mut(|pictures| {
            let over = pictures.over;
            pictures
                .kept
                .retain(|window, _| shown.iter().any(|preview| preview.window == *window));
            if shown.is_empty() || over.is_null() || width < 1.0 {
                return;
            }
            let mut client = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            // SAFETY: only asks about the window, into a place of its own.
            if unsafe { GetClientRect(over, &raw mut client) } == 0 {
                return;
            }
            let scale = client.right as f32 / width;
            for preview in shown {
                pictures
                    .kept
                    .entry(preview.window)
                    .or_insert_with(|| Kept::of(preview.window, over))
                    .show(preview, scale);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::place;

    #[test]
    fn a_picture_fits_its_card_and_is_cut_where_the_list_ends() {
        let card = [100.0, 50.0, 400.0, 225.0];
        let all = [0.0, 0.0, 2000.0, 1000.0];
        // As wide as its card, on a display at 150 %.
        assert_eq!(
            place((1600, 900), card, all, 1.5),
            Some(([150, 75, 750, 413], [0, 0, 1600, 900]))
        );
        // A tall one stands in the middle.
        assert_eq!(
            place((450, 900), card, all, 1.0),
            Some(([244, 50, 356, 275], [0, 0, 450, 900]))
        );
        // Half scrolled out over the top, its lower half shows.
        let list = [100.0, 162.5, 400.0, 500.0];
        assert_eq!(
            place((1600, 900), card, list, 1.0),
            Some(([100, 163, 500, 275], [0, 450, 1600, 900]))
        );
        let elsewhere = [100.0, 400.0, 400.0, 500.0];
        assert_eq!(place((1600, 900), card, elsewhere, 1.0), None);
        assert_eq!(place((160, 28), card, all, 1.0), None, "a title bar's stub");
    }
}
