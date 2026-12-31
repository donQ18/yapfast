//! Yapfast's windows under a taskbar identity of their own.
//!
//! Windows matches a window to the Start menu shortcut with its program's
//! identity, and shows that shortcut's icon on the taskbar in place of the
//! window's: the icon chosen in Settings didn't show. No shortcut has this
//! identity, so the window's own icon stays. The unread count is laid over it
//! here too, as Discord's client has Windows do.
use std::mem::ManuallyDrop;

use ::windows::{
    Win32::{
        Foundation::HWND,
        Storage::EnhancedStorage::PKEY_AppUserModel_ID,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, CoCreateInstance,
                StructuredStorage::{
                    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
                },
            },
            Variant::VT_LPWSTR,
        },
        UI::{
            Shell::{
                ITaskbarList3,
                PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
                SHStrDupW, TaskbarList,
            },
            WindowsAndMessaging::{
                ChangeWindowMessageFilterEx, HICON, MSGFLT_ALLOW, RegisterWindowMessageW,
            },
        },
    },
    core::{HSTRING, PCWSTR, Result, w},
};

/// Differs from [`crate::APP_ID`], which the shortcut and notifications
/// have.
const ID: PCWSTR = w!("io.github.yapfast.Yapfast.Window");

pub fn set(window: windows_sys::Win32::Foundation::HWND) {
    if let Err(error) = text(ID).and_then(|id| put(window, &id)) {
        tracing::warn!(?error, "could not give the window its taskbar identity");
    }
    // Run as administrator, a window hears of its button only when it says
    // it wants to.
    // SAFETY: the window is this thread's own, and no pointer is passed.
    unsafe {
        ChangeWindowMessageFilterEx(HWND(window), button_created(), MSGFLT_ALLOW, None).ok();
    }
}

/// The message a window gets once the taskbar has a button for it, before
/// which nothing can be laid over its icon.
pub fn button_created() -> u32 {
    static MESSAGE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    // SAFETY: the text is a constant that ends in a zero.
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) })
}

/// Lays `icon` over the corner of the window's taskbar button, or takes away
/// what was there. The taskbar keeps a copy.
pub fn overlay(
    window: windows_sys::Win32::Foundation::HWND,
    icon: Option<windows_sys::Win32::UI::WindowsAndMessaging::HICON>,
    count: u8,
) {
    // What a screen reader says of the button.
    let said = HSTRING::from(if count == 0 {
        String::new()
    } else {
        count.to_string()
    });
    // SAFETY: winit started COM on the window's thread, which this runs on,
    // and the icon lives across the call.
    let laid = unsafe {
        CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER).and_then(
            |taskbar| {
                taskbar.HrInit()?;
                taskbar.SetOverlayIcon(HWND(window), icon.map(HICON).unwrap_or_default(), &said)
            },
        )
    };
    if let Err(error) = laid {
        tracing::warn!(?error, "could not show the unread count on the taskbar");
    }
}

/// Takes the identity off a window about to close, as Windows asks, so it
/// lets go of what it kept for it.
pub fn clear(window: windows_sys::Win32::Foundation::HWND) {
    put(window, &PROPVARIANT::default()).ok();
}

fn put(window: windows_sys::Win32::Foundation::HWND, id: &PROPVARIANT) -> Result<()> {
    // SAFETY: the window is this thread's own and alive, and the store
    // copies the key and the value during the call.
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(HWND(window))?;
        store.SetValue(&PKEY_AppUserModel_ID, id)
    }
}

/// `text` as the kind of string the property holds; the crate's own
/// conversion makes another kind.
fn text(text: PCWSTR) -> Result<PROPVARIANT> {
    // SAFETY: the text ends in a zero, and the copy is from the allocator
    // that dropping a PROPVARIANT frees with.
    let copy = unsafe { SHStrDupW(text) }?;
    Ok(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_LPWSTR,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 { pwszVal: copy },
            }),
        },
    })
}
