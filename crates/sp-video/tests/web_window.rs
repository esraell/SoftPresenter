//! A web page's window is kept far off every display: one the system has moved onto a display
//! (as a change of the displays may) is found there and put back off every display.
//!
//! AppKit's windows are made on the main thread, where the usual test harness never runs a
//! test, so this is a program of its own (`harness = false`) that answers the harness's
//! `--list` as it does. It counts as ignored, as a test that needs the Mac's window system is:
//! it checks only when asked, on macOS, and puts a small, empty, see-through window in the
//! middle of the main display for a moment:
//!
//!     cargo test -p sp-video --test web_window -- --ignored

const NAME: &str = "a_web_pages_window_goes_back_off_every_display";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ignored = args.iter().any(|arg| arg == "--ignored" || arg == "--include-ignored");
    // Listed as the harness lists an ignored test, with or without `--ignored`.
    if args.iter().any(|arg| arg == "--list") {
        println!("{NAME}: test");
        return;
    }
    if !ignored {
        println!("{NAME}: ignored (it needs the Mac's window system; run it with -- --ignored)");
        return;
    }
    #[cfg(target_os = "macos")]
    check();
    #[cfg(not(target_os = "macos"))]
    println!("{NAME}: skipped (web pages are opened on macOS only)");
}

#[cfg(target_os = "macos")]
fn check() {
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSScreen};
    let mtm = objc2::MainThreadMarker::new().expect("the main thread");
    let app = NSApplication::sharedApplication(mtm);
    // No icon in the Dock, and never in front.
    app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    if NSScreen::screens(mtm).is_empty() {
        println!("{NAME}: skipped (this computer has no display)");
        return;
    }
    // Nothing listens there: the page stays empty, and see-through.
    let page = sp_video::WebPage::open("http://127.0.0.1:9/", 64, 64).expect("the page opens");
    let windows: Vec<_> = app.windows().iter().collect();
    assert_eq!(windows.len(), 1, "one window, the page's");
    let window = &windows[0];
    assert!(window.screen().is_none(), "it opens on no display");
    assert!(!page.keep_off_screen(), "one on no display hasn't strayed");
    // The system moves it onto a display.
    window.center();
    assert!(window.screen().is_some(), "now on a display");
    assert!(page.keep_off_screen(), "found on a display");
    assert!(window.screen().is_none(), "put back off every display");
    assert!(window.frame().origin.x < -10_000.0, "far off, where it is kept");
    assert!(!page.keep_off_screen(), "and left there");
    println!("{NAME}: ok");
}
