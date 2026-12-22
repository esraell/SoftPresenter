//! A small window with a few words in it, for a program whose own window isn't up yet and whose
//! main thread is busy: it is made, kept answering and taken down on a thread of its own.

use std::ptr::{null, null_mut};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{CreateFontIndirectW, DeleteObject};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DestroyWindow, DispatchMessageW, HWND_NOTOPMOST, HWND_TOPMOST, MSG,
    NONCLIENTMETRICSW, PM_REMOVE, PeekMessageW, SPI_GETNONCLIENTMETRICS, SPI_GETWORKAREA, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageW, SetWindowPos, ShowWindow, SystemParametersInfoW,
    TranslateMessage, WM_SETFONT, WS_DLGFRAME, WS_EX_APPWINDOW, WS_POPUP,
};

/// `SS_CENTER`, `SS_CENTERIMAGE` and `SS_NOPREFIX` (Win32_System_SystemServices, a big part of the
/// bindings for three numbers): the words in the middle, on one line, an `&` as it is.
const IN_THE_MIDDLE: u32 = 0x1 | 0x200 | 0x80;
/// How often the thread looks for messages, and for the end.
const LOOK_EVERY: Duration = Duration::from_millis(30);

/// The window, up from a while after it was asked for until this is let go.
pub struct Sign {
    /// Let go to end it.
    going: Option<Sender<()>>,
    /// Gives whether the window was shown.
    thread: Option<JoinHandle<bool>>,
}

impl Sign {
    /// Shows `words` in a small window in the middle of the main display once `after` is over;
    /// never when it is let go before. It doesn't take the keyboard, and other windows clicked go
    /// over it. `None` when there is no thread for it.
    pub fn new(words: &str, after: Duration) -> Option<Sign> {
        let words = super::wide(words);
        let (going, gone) = channel();
        let shown = move || matches!(gone.recv_timeout(after), Err(RecvTimeoutError::Timeout)) && show(&words, &gone);
        let thread = std::thread::Builder::new().name("starting sign".to_owned()).spawn(shown).ok()?;
        Some(Sign { going: Some(going), thread: Some(thread) })
    }

    /// Takes it down, and says whether it was shown.
    pub fn end(mut self) -> bool {
        self.take_down()
    }

    fn take_down(&mut self) -> bool {
        self.going.take();
        self.thread.take().is_some_and(|thread| thread.join().unwrap_or(false))
    }
}

impl Drop for Sign {
    fn drop(&mut self) {
        self.take_down();
    }
}

/// Makes the window and keeps it answering until `gone` is let go; whether there was one.
/// `words` end with a zero.
fn show(words: &[u16], gone: &Receiver<()>) -> bool {
    let mut metrics =
        NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..NONCLIENTMETRICSW::default() };
    let mut area = RECT { left: 0, top: 0, right: 1280, bottom: 720 };
    // SAFETY: each call fills the structure it is given, of the kind it asks for and (for the
    // first) of the size it says; one that fails leaves it as it was.
    unsafe {
        SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, metrics.cbSize, (&raw mut metrics).cast(), 0);
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut area).cast(), 0);
    }
    // Sized by the letters Windows uses for messages, which follow the display's scale.
    let letter = match metrics.lfMessageFont.lfHeight.saturating_abs() {
        0 => 16,
        height => height.min(200),
    };
    let style = WS_POPUP | WS_DLGFRAME;
    let mut frame = RECT { left: 0, top: 0, right: letter * 26, bottom: letter * 6 };
    // SAFETY: `frame` is a rectangle this call changes; nothing else is touched.
    unsafe { AdjustWindowRectEx(&mut frame, style, 0, WS_EX_APPWINDOW) };
    let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
    let left = area.left + (area.right - area.left - width) / 2;
    let top = area.top + (area.bottom - area.top - height) / 2;
    let class = super::wide("STATIC");
    // SAFETY: the two texts end with a zero and outlive the call; STATIC is Windows' own kind of
    // window, which needs no program handle and no data of ours. The window is this thread's.
    let window = unsafe {
        CreateWindowExW(
            WS_EX_APPWINDOW,
            class.as_ptr(),
            words.as_ptr(),
            style | IN_THE_MIDDLE,
            left,
            top,
            width,
            height,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        )
    };
    if window.is_null() {
        return false;
    }
    // SAFETY: `lfMessageFont` is a whole font description, Windows' own or empty (its usual font).
    let font = unsafe { CreateFontIndirectW(&metrics.lfMessageFont) };
    // SAFETY: the window is this thread's own and `font` is kept until after the window is gone.
    unsafe {
        SendMessageW(window, WM_SETFONT, font as usize, 0);
        ShowWindow(window, SW_SHOWNOACTIVATE);
        // Over the window the person is at, which one shown so would open behind; not kept there.
        for place in [HWND_TOPMOST, HWND_NOTOPMOST] {
            SetWindowPos(window, place, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
    let mut message = MSG::default();
    while matches!(gone.recv_timeout(LOOK_EVERY), Err(RecvTimeoutError::Timeout)) {
        // SAFETY: `message` is a place for one message of this thread's windows, handed on as it
        // was filled.
        unsafe {
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    // SAFETY: only this thread's own window is destroyed by this (it fails for one already closed),
    // and the font is this function's own, used by nothing once the window is gone.
    unsafe {
        DestroyWindow(window);
        DeleteObject(font);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// An ordinary start is over before the sign's time: nothing flashes up, and nothing waits.
    #[test]
    fn a_sign_let_go_before_its_time_is_never_shown() {
        let began = Instant::now();
        let sign = Sign::new("SoftPresenter is starting…", Duration::from_secs(60)).expect("a thread");
        assert!(!sign.end(), "it was never shown");
        assert!(began.elapsed() < Duration::from_secs(5), "its end waited: {:?}", began.elapsed());
    }
}
