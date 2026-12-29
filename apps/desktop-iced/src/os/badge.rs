//! The unread badge: a red dot over the taskbar button on Windows (`ITaskbarList3::SetOverlayIcon`, the Tauri app's
//! [`dissent_app::badge::dot_rgba`]), the count on the dock icon on macOS (`NSDockTile.badgeLabel`). Linux has no
//! standard badge (the Unity `LauncherEntry` D-Bus API reaches only some docks), so nothing is shown there.
//!
//! The count comes from `dissent_app::badge::badge_count`. Set it whenever it changes, and when the window gains
//! focus or the open conversation changes.

use iced::{window, Task};

/// Shows `count` (`None` for no badge) on the button or icon of `main`. Runs on the main thread with the window.
pub fn set<T: Send + 'static>(main: window::Id, count: Option<i64>) -> Task<T> {
    window::run(main, move |w| show(w, count)).discard()
}

/// The dock's label for a count: the number, as Tauri's `set_badge_count` showed it.
#[cfg(any(target_os = "macos", test))]
fn label(count: Option<i64>) -> Option<String> {
    count.filter(|n| *n > 0).map(|n| n.to_string())
}

#[cfg(windows)]
fn show(w: &dyn window::Window, count: Option<i64>) {
    use raw_window_handle::RawWindowHandle;
    let hwnd = match w.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => return,
    };
    if let Err(e) = overlay::set(hwnd, count.is_some()) {
        tracing::debug!(error = %e, "the unread badge could not be set");
    }
}

#[cfg(target_os = "macos")]
fn show(_w: &dyn window::Window, count: Option<i64>) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::NSString;
    let Some(mtm) = MainThreadMarker::new() else { return };
    let label = label(count).map(|text| NSString::from_str(&text));
    NSApplication::sharedApplication(mtm).dockTile().setBadgeLabel(label.as_deref());
}

#[cfg(not(any(windows, target_os = "macos")))]
fn show(_w: &dyn window::Window, _count: Option<i64>) {}

#[cfg(windows)]
mod overlay {
    use dissent_app::badge::{dot_rgba, DOT_PX};
    use windows::core::HSTRING;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList};
    use windows::Win32::UI::WindowsAndMessaging::{CreateIcon, DestroyIcon, HICON};

    /// Puts the red dot on `hwnd`'s taskbar button, or takes it off. The taskbar copies the icon, so it is freed here.
    pub(super) fn set(hwnd: isize, on: bool) -> windows::core::Result<()> {
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        // The event loop's thread already has COM; this only balances a second initialisation.
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let result = (|| unsafe {
            let taskbar: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
            taskbar.HrInit()?;
            if on {
                let icon = dot_icon()?;
                let shown = taskbar.SetOverlayIcon(hwnd, icon, &HSTRING::from("Unread messages"));
                let _ = DestroyIcon(icon);
                shown
            } else {
                taskbar.SetOverlayIcon(hwnd, HICON::default(), &HSTRING::new())
            }
        })();
        if com.is_ok() {
            unsafe { CoUninitialize() };
        }
        result
    }

    /// The dot as an icon: BGRA colour with an inverted-alpha mask, as winit builds window icons.
    fn dot_icon() -> windows::core::Result<HICON> {
        let mut px = dot_rgba();
        let mut mask = Vec::with_capacity(px.len() / 4);
        for p in px.as_chunks_mut::<4>().0 {
            mask.push(p[3].wrapping_sub(u8::MAX));
            p.swap(0, 2);
        }
        unsafe { CreateIcon(None, DOT_PX as i32, DOT_PX as i32, 1, 32, mask.as_ptr(), px.as_ptr()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dock_label_is_the_count_and_nothing_for_none() {
        assert_eq!(label(None), None);
        assert_eq!(label(Some(0)), None);
        assert_eq!(label(Some(7)).as_deref(), Some("7"));
        assert_eq!(label(Some(150)).as_deref(), Some("150"));
    }
}
