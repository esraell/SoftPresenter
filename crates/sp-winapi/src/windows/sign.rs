//! A small window with a picture and a line of words in it, for a program whose own window isn't up
//! yet and whose main thread is busy: it is made, painted, kept answering and taken down on a
//! thread of its own, by plain Windows drawing (nothing of the graphics driver's is asked for).

use std::ptr::{null, null_mut};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::Duration;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_CLOAK, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmFlush,
    DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontIndirectW,
    CreateSolidBrush, DIB_RGB_COLORS, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject,
    DrawTextW, EndPaint, FW_NORMAL, FillRect, FrameRect, GetDC, GetMonitorInfoW, HBITMAP, HDC,
    MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT, UpdateWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetClientRect, GetWindowLongPtrW,
    HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, LoadCursorW, LoadIconW, MA_NOACTIVATE, MSG, NONCLIENTMETRICSW, PM_REMOVE,
    PeekMessageW, RegisterClassExW, SPI_GETNONCLIENTMETRICS, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW, TranslateMessage, WM_ERASEBKGND,
    WM_MOUSEACTIVATE, WM_PAINT, WNDCLASSEXW, WS_EX_APPWINDOW, WS_POPUP,
};

use crate::SignFace;

/// How often the thread looks for messages, and for the end.
const LOOK_EVERY: Duration = Duration::from_millis(30);
/// The longest its end is waited for: it is only a sign, and never holds the program up.
const END_WITHIN: Duration = Duration::from_secs(1);
/// The number of the program's icon among its resources (sp-app's build.rs).
const ICON: usize = 1;

/// The window, up from when it is asked for until this is let go.
pub struct Sign {
    /// Let go to end it.
    going: Option<Sender<()>>,
    /// Says, once it is down, whether it was shown.
    down: Receiver<bool>,
}

impl Sign {
    /// Shows a small window in the middle of the main display's work area, with the face `face`
    /// makes for that display's dots per inch (96 is 100 %); it is made on the window's own thread,
    /// so nothing waits for it. The window has no frame and is as large as the face's picture. It
    /// doesn't take the keyboard, and other windows clicked go over it. `None` when there is no
    /// thread for it.
    pub fn new(face: impl FnOnce(u32) -> SignFace + Send + 'static) -> Option<Sign> {
        let (going, gone) = channel();
        let (tell, down) = channel();
        let shown = move || {
            let _ = tell.send(show(face, &gone));
        };
        std::thread::Builder::new().name("starting sign".to_owned()).spawn(shown).ok()?;
        Some(Sign { going: Some(going), down })
    }

    /// Takes it down, and says whether it was shown. Back once it is down, or after a second if
    /// Windows keeps its thread that long; it then goes by itself.
    pub fn end(mut self) -> bool {
        self.take_down()
    }

    fn take_down(&mut self) -> bool {
        self.going.take().is_some_and(|going| {
            drop(going);
            self.down.recv_timeout(END_WITHIN).unwrap_or(false)
        })
    }
}

impl Drop for Sign {
    fn drop(&mut self) {
        self.take_down();
    }
}

/// The main display's dots per inch and its work area, as this program sees them: in the display's
/// real pixels when the program is aware of its scale (sp-app's manifest says so).
fn main_display() -> (u32, RECT) {
    let (mut dpi, mut same) = (96, 96);
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..MONITORINFO::default() };
    info.rcWork = RECT { left: 0, top: 0, right: 1280, bottom: 720 };
    // SAFETY: the first call takes plain values and always gives the main display; the others fill
    // the numbers and the structure (of the size it says) they are given, and leave them as they
    // were when they fail.
    unsafe {
        let display = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        GetDpiForMonitor(display, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        GetMonitorInfoW(display, &mut info);
    }
    (dpi, info.rcWork)
}

/// The face as it is painted: a bitmap, held in a drawing context of its own.
struct Painting {
    context: HDC,
    bitmap: HBITMAP,
    width: i32,
    height: i32,
}

impl Painting {
    /// Draws `face`, with its edge when `edge` says so; `None` when Windows has no room for it, or
    /// the picture isn't of the size it says.
    fn new(face: &SignFace, edge: bool) -> Option<Painting> {
        let (width, height) = (i32::try_from(face.width).ok()?, i32::try_from(face.height).ok()?);
        let bytes = (face.width as usize).checked_mul(face.height as usize)?.checked_mul(4)?;
        if bytes == 0 || face.pixels.len() != bytes {
            return None;
        }
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Below zero: the top row first.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..BITMAPINFOHEADER::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..BITMAPINFO::default() };
        // SAFETY: no context is given, which asks for one like the display's.
        let context = unsafe { CreateCompatibleDC(null_mut()) };
        if context.is_null() {
            return None;
        }
        let mut place = null_mut();
        // SAFETY: `info` describes a bitmap without a colour table and outlives the call, which
        // writes where the pixels are to `place`; no file is shared with it.
        let bitmap = unsafe { CreateDIBSection(context, &info, DIB_RGB_COLORS, &mut place, null_mut(), 0) };
        // From here on both are let go with it.
        let painting = Painting { context, bitmap, width, height };
        if bitmap.is_null() || place.is_null() {
            return None;
        }
        // SAFETY: Windows made `place` for `height` rows of `width` pixels of 32 bits, which is
        // `bytes`, the length of `pixels` (looked at above); the two don't overlap, and nothing
        // has drawn into the bitmap yet.
        unsafe { std::ptr::copy_nonoverlapping(face.pixels.as_ptr(), place.cast::<u8>(), bytes) };
        // SAFETY: both are this function's own; the bitmap is in no other context.
        unsafe { SelectObject(context, bitmap) };
        painting.words(face);
        if edge {
            painting.edge(face.edge);
        }
        Some(painting)
    }

    /// The words, on one line in the middle of their box, in Windows' own message font.
    fn words(&self, face: &SignFace) {
        let mut metrics =
            NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..NONCLIENTMETRICSW::default() };
        // SAFETY: the call fills the structure it is given, of the kind it asks for and the size it
        // says; one that fails leaves it empty, which stands for Windows' usual font.
        unsafe { SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, metrics.cbSize, (&raw mut metrics).cast(), 0) };
        let mut font = metrics.lfMessageFont;
        // Below zero: the height of the letters, not of the line.
        font.lfHeight = -face.letters;
        font.lfWidth = 0;
        font.lfWeight = FW_NORMAL as i32;
        let words = super::wide(&face.words);
        let [left, top, right, bottom] = face.words_at;
        let mut at = RECT { left, top, right, bottom };
        // SAFETY: `font` is a whole font description and `words` ends with a zero; both and `at`
        // outlive the calls. The context is this painting's own; the font made here is taken out of
        // it again before it is deleted.
        unsafe {
            let font = CreateFontIndirectW(&font);
            let before = SelectObject(self.context, font);
            SetBkMode(self.context, TRANSPARENT as _);
            SetTextColor(self.context, colour(face.words_colour));
            DrawTextW(self.context, words.as_ptr(), -1, &mut at, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(self.context, before);
            DeleteObject(font);
        }
    }

    /// A line of one pixel around it.
    fn edge(&self, of: [u8; 3]) {
        let all = RECT { left: 0, top: 0, right: self.width, bottom: self.height };
        // SAFETY: the context is this painting's own, `all` outlives the call, and the brush made
        // here is deleted once nothing uses it.
        unsafe {
            let brush = CreateSolidBrush(colour(of));
            FrameRect(self.context, &all, brush);
            DeleteObject(brush);
        }
    }
}

impl Drop for Painting {
    fn drop(&mut self) {
        // SAFETY: both are this value's own and used by nothing after it; the context goes first,
        // as a bitmap still in one can't be deleted (a null bitmap is refused harmlessly).
        unsafe {
            DeleteDC(self.context);
            DeleteObject(self.bitmap);
        }
    }
}

/// Red, green and blue as Windows' drawing takes a colour.
fn colour([red, green, blue]: [u8; 3]) -> u32 {
    u32::from_le_bytes([red, green, blue, 0])
}

/// What the window answers: it paints itself from its [`Painting`] whenever Windows asks (when it
/// is shown, and when a window over it goes away), and a click doesn't give it the keyboard.
///
/// # Safety
/// Only for Windows to call, for a window of [`show`]'s, whose data is null or a `Painting` that
/// outlives it.
unsafe extern "system" fn answer(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    match message {
        WM_PAINT => {
            // SAFETY: the window's data is null, or was set by `show`, on this same thread, to a
            // painting that is only let go after the window.
            let painting = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Painting).as_ref() };
            let mut paint = PAINTSTRUCT::default();
            // SAFETY: this window is being asked to paint; `paint` is filled by the first call and
            // given back to the last, and both contexts are whole for the copy between them.
            unsafe {
                let context = BeginPaint(window, &mut paint);
                if let Some(from) = painting {
                    BitBlt(context, 0, 0, from.width, from.height, from.context, 0, 0, SRCCOPY);
                }
                EndPaint(window, &paint);
            }
            0
        }
        // The painting covers all of it: nothing is wiped first, which would flicker.
        WM_ERASEBKGND => 1,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        // SAFETY: the message is handed on as Windows gave it.
        _ => unsafe { DefWindowProcW(window, message, wide, long) },
    }
}

/// Makes the window and keeps it answering until `gone` is let go; whether there was one.
fn show(face: impl FnOnce(u32) -> SignFace, gone: &Receiver<()>) -> bool {
    let (dpi, area) = main_display();
    let face = face(dpi);
    // The program's own window may have been quicker.
    if gone.try_recv() == Err(TryRecvError::Disconnected) {
        return false;
    }
    let class = super::wide("SoftPresenterStarting");
    let words = super::wide(&face.words);
    // SAFETY: with no name it gives the program's own handle, which is good for as long as it runs.
    let program = unsafe { GetModuleHandleW(null()) };
    // SAFETY: `class` ends with a zero and outlives the calls; the icon and the pointer are asked
    // for by number, as Windows allows for both (null when there is none, as in a test's program),
    // and are shared ones that nobody lets go. `answer` is good for as long as the program runs. A
    // class there already, from a sign before this one, is this same one.
    unsafe {
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(answer),
            hInstance: program,
            hIcon: LoadIconW(program, ICON as *const u16),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..WNDCLASSEXW::default()
        });
    }
    let (width, height) = (face.width as i32, face.height as i32);
    let left = area.left + (area.right - area.left - width) / 2;
    let top = area.top + (area.bottom - area.top - height) / 2;
    // SAFETY: the two texts end with a zero and outlive the call. The window is this thread's, and
    // hidden for now. Its name is the words, for the taskbar and for a screen reader.
    let window = unsafe {
        CreateWindowExW(
            WS_EX_APPWINDOW,
            class.as_ptr(),
            words.as_ptr(),
            WS_POPUP,
            left,
            top,
            width,
            height,
            null_mut(),
            null_mut(),
            program,
            null(),
        )
    };
    if window.is_null() {
        return false;
    }
    // Windows 11 rounds the corners and draws an edge and a shadow of its own. Windows 10 refuses,
    // and the corners stay square, with the edge in the painting. Neither fades it in or out.
    let rounded = attribute(window, DWMWA_WINDOW_CORNER_PREFERENCE as u32, DWMWCP_ROUND);
    attribute(window, DWMWA_TRANSITIONS_FORCEDISABLED as u32, 1);
    let painting = Painting::new(&face, !rounded);
    if let Some(painting) = &painting {
        // SAFETY: the window is this thread's own, and `painting` is let go only after it.
        unsafe {
            SetWindowLongPtrW(window, GWLP_USERDATA, std::ptr::from_ref(painting) as isize);
            ShowWindow(window, SW_SHOWNOACTIVATE);
            // Over the window the person is at, which one shown so would open behind; not kept there.
            for place in [HWND_TOPMOST, HWND_NOTOPMOST] {
                SetWindowPos(window, place, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            UpdateWindow(window);
        }
        let mut message = MSG::default();
        while matches!(gone.recv_timeout(LOOK_EVERY), Err(RecvTimeoutError::Timeout)) {
            // SAFETY: `message` is a place for one message of this thread's windows, handed on as
            // it was filled.
            unsafe {
                while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
    }
    // SAFETY: only this thread's own window is destroyed by this (it fails for one already closed).
    unsafe { DestroyWindow(window) };
    painting.is_some()
}

/// This thread's own window kept out of sight while it is shown, to come up all at once and with its
/// picture when this is let go. Windows would fade it in, and white for a moment, as it takes up
/// what was drawn into a hidden window only once it has been shown: between a dark sign and a dark
/// window, a flicker. Windows still composes it meanwhile.
pub struct ComesUpAtOnce {
    window: HWND,
    /// Whether Windows keeps it out of sight.
    hidden: bool,
    /// How many of the display's pictures go by before it is let into sight.
    after: u8,
}

impl ComesUpAtOnce {
    /// Before it is shown.
    pub fn new(window: isize) -> ComesUpAtOnce {
        ComesUpAtOnce::after(window, 3)
    }

    fn after(window: isize, after: u8) -> ComesUpAtOnce {
        let window = window as HWND;
        attribute(window, DWMWA_TRANSITIONS_FORCEDISABLED as u32, 1);
        ComesUpAtOnce { window, hidden: attribute(window, DWMWA_CLOAK as u32, 1), after }
    }

    /// Before it is shown with nothing but its [`ground`](Self::ground), its picture being still to
    /// be made: Windows fills that in itself, so it is in sight as soon as this is let go.
    pub fn with_no_picture_yet(window: isize) -> ComesUpAtOnce {
        ComesUpAtOnce::after(window, 0)
    }

    /// Once it is shown, and before its picture is drawn: what is under the picture, for the odd
    /// time Windows takes longer to take that up, is `ground` (red, green, blue), not white. Never
    /// after the picture, which this could cover where OpenGL draws it.
    pub fn ground(&self, ground: [u8; 3]) {
        fill(self.window, ground);
    }
}

impl Drop for ComesUpAtOnce {
    /// In sight again, however this ends (a panic included), once three of the display's pictures
    /// have gone by, or at once where it has no picture yet.
    fn drop(&mut self) {
        if self.hidden {
            for _ in 0..self.after {
                // SAFETY: it takes nothing; it waits for the display's next picture, or fails at once.
                unsafe { DwmFlush() };
            }
        }
        attribute(self.window, DWMWA_CLOAK as u32, 0);
        // Minimising it and bringing it back move as every window's do.
        attribute(self.window, DWMWA_TRANSITIONS_FORCEDISABLED as u32, 0);
    }
}

/// Fills the window's inside with one colour, under anything the graphics driver shows in it.
fn fill(window: HWND, with: [u8; 3]) {
    let mut inside = RECT::default();
    // SAFETY: the window is this thread's own and `inside` is filled by the first call; the
    // window's drawing context is given back and the brush made here deleted, used by nothing else.
    unsafe {
        GetClientRect(window, &mut inside);
        let context = GetDC(window);
        let brush = CreateSolidBrush(colour(with));
        FillRect(context, &inside, brush);
        DeleteObject(brush);
        ReleaseDC(window, context);
    }
}

/// Sets one of the window's looks that is a number; whether Windows knows it.
fn attribute(window: HWND, which: u32, value: i32) -> bool {
    // SAFETY: the window is the caller's own, and `value` is a number of the size said, which
    // outlives the call. An attribute this Windows doesn't know is refused.
    unsafe { DwmSetWindowAttribute(window, which as _, (&raw const value).cast(), size_of::<i32>() as u32) >= 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// A program quicker than the sign, or a sign Windows holds up: nothing flashes up afterwards,
    /// and the program doesn't wait for it.
    #[test]
    fn a_sign_let_go_before_its_face_is_made_is_never_shown_and_holds_nothing_up() {
        let began = Instant::now();
        let (go_on, wait) = channel::<()>();
        let sign = Sign::new(move |_| {
            let _ = wait.recv();
            SignFace::default()
        })
        .expect("a thread");
        assert!(!sign.end(), "it was never shown");
        assert!(began.elapsed() < END_WITHIN * 5, "its end waited: {:?}", began.elapsed());
        drop(go_on);
    }

    /// Whatever the display's scale, there is a painting of the face; one whose picture isn't of
    /// the size it says is refused.
    #[test]
    fn a_face_is_painted_with_its_words_and_edge() {
        let face = |pixels| SignFace {
            words: "SoftPresenter is starting…".to_owned(),
            width: 300,
            height: 60,
            pixels,
            words_at: [0, 10, 300, 50],
            letters: 15,
            words_colour: [255, 255, 255],
            edge: [42, 42, 42],
        };
        assert!(Painting::new(&face(vec![0; 300 * 60 * 4]), true).is_some());
        assert!(Painting::new(&face(vec![0; 300 * 60 * 3]), true).is_none());
        assert_eq!(colour([0xff, 0x4a, 0x1a]), 0x001a_4aff);
    }
}
