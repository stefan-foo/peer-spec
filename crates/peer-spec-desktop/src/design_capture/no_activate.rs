//! Windows: keeps the capture window from ever being activated (SPEC-024 design §10).
//!
//! Chromium focuses a new browser view, which activates its window even when the window was shown
//! inactive, and `WS_EX_NOACTIVATE` alone does not stop that programmatic focus change (measured:
//! the window still became the foreground window ~0.4 s after its page was created). A disabled
//! window can neither be activated nor take the keyboard focus, and it still paints and answers
//! DevTools; it needs no input, as the people never see it. `WS_EX_NOACTIVATE` and
//! `WS_EX_TOOLWINDOW` (no taskbar entry or Alt+Tab slot) are set as well. All of it must hold
//! before the window is first shown, so the window is created hidden and shown here without
//! activation.

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

/// Makes the hidden `window` unactivatable (styles, and disabled) and then shows it without activating it. The window
/// keeps its size and its position beyond every monitor (`app_windows`). Errors: the window
/// handle is unavailable, or the system refused the style change.
pub(crate) fn show_without_activating(window: &tauri::WebviewWindow) -> std::io::Result<()> {
    let hwnd = window
        .hwnd()
        .map_err(std::io::Error::other)?
        .0 as HWND;
    // SAFETY: `hwnd` is the live top-level window of `window`, which the caller holds. These
    // calls only read and write that window's extended style and visibility and are valid from
    // any thread of the process (the system sends the resulting messages to the window's thread).
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            style | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize,
        );
        // SWP_FRAMECHANGED applies the new style; position, size and stacking order stay.
        if SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
        ) == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        EnableWindow(hwnd, 0);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    Ok(())
}
