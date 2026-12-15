//! WebView2 renders into a detached Windows Composition visual. Windows Graphics Capture
//! supplies its BGRA textures. All COM calls and D3D11 readbacks run on the app's STA.
//!
//! What a page may reach is kept by a proxy (`web_proxy`) every connection of its browser goes
//! through, this computer's own names and addresses included. Outside pages share one browser
//! whose proxy keeps them all outside. A page opened on this computer or the local network gets
//! a browser of its own (its own process and user data folder, since the proxy is a switch of
//! the browser's command line), whose proxy follows that page's privilege. When the proxy can't
//! start, a page may never be outside. The navigation and request filters check as well.

use std::cell::{Cell, RefCell};
use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat};
use windows::Graphics::SizeInt32;
use windows::System::{DispatcherQueue, DispatcherQueueController};
use windows::UI::Composition::{Compositor, ContainerVisual};
use windows::Win32::Foundation::{
    CloseHandle, E_FAIL, E_POINTER, FreeLibrary, HANDLE, HMODULE, HWND, LPARAM, LRESULT, RECT, WAIT_TIMEOUT, WPARAM,
};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_WAS_STILL_DRAWING, IDXGIDevice};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Threading::{GetCurrentThreadId, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
    RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CBT_CREATEWNDW, CallNextHookEx, CreateWindowExW, DestroyWindow, DispatchMessageW, HCBT_CREATEWND, HHOOK, MSG,
    PM_REMOVE, PeekMessageW, PostQuitMessage, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_CBT,
    WINDOW_EX_STYLE, WM_QUIT, WS_CHILD, WS_POPUP,
};
use windows::core::{BOOL, Error, HRESULT, HSTRING, IUnknown, Interface, PCWSTR, PWSTR, Result, s, w};
use windows_numerics::Vector2;

use crate::web::{
    Loading, Opening, UNGUARDED, WebFrames, browser_arguments, host, navigation_allowed, resource_allowed,
};
use crate::web_proxy::{Privilege, Proxy};

const UNAVAILABLE: &str = "Web pages on slides need the Microsoft Edge WebView2 Runtime on this computer.";
const UPDATE: &str = "Web pages on slides need Microsoft Edge WebView2 Runtime version 131 or newer.";
const START_FAILED: &str = "Web pages on slides are unavailable because WebView2 couldn't start.";
/// Under the data folder: the user data folders of the browsers of pages opened locally, one
/// each, emptied when the app starts its first page and when it quits.
const LOCAL_FOLDER: &str = "WebView2 local";
// Includes the filters for every request source (including service workers), the
// external URI scheme event, and the memory target for a resting view.
const MIN_RUNTIME_MAJOR: u32 = 131;

type CreateEnvironment = unsafe extern "system" fn(PCWSTR, PCWSTR, *mut c_void, *mut c_void) -> HRESULT;
type RuntimeVersion = unsafe extern "system" fn(PCWSTR, *mut PWSTR) -> HRESULT;

static LOGGER: OnceLock<fn(&str)> = OnceLock::new();

fn log(message: &str) {
    if let Some(log) = LOGGER.get() {
        log(message);
    } else {
        eprintln!("[web] {message}");
    }
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(std::iter::once(0)).collect()
}

/// The SDK uses COM task memory for all of its returned strings.
#[derive(Default)]
struct WebString(PWSTR);

impl WebString {
    fn text(&self) -> String {
        if self.0.is_null() {
            return String::new();
        }
        // SAFETY: a successful WebView2 getter returned a live, NUL-terminated string.
        unsafe { self.0.to_string().unwrap_or_default() }
    }
}

impl Drop for WebString {
    fn drop(&mut self) {
        // SAFETY: the SDK's out-strings are allocated by the COM task allocator. Null is allowed.
        unsafe { CoTaskMemFree(Some(self.0.0.cast())) };
    }
}

struct Module(HMODULE);

impl Drop for Module {
    fn drop(&mut self) {
        // SAFETY: releases the reference acquired by LoadLibraryExW.
        let _ = unsafe { FreeLibrary(self.0) };
    }
}

struct Loader {
    create: CreateEnvironment,
    _module: Module,
}

impl Loader {
    fn check() -> std::result::Result<Self, &'static str> {
        let path = std::env::current_exe().map_err(|_| UNAVAILABLE)?.with_file_name("WebView2Loader.dll");
        let path = wide(path.as_os_str());
        // SAFETY: this is the absolute, NUL-terminated path beside our executable.
        let module = unsafe { LoadLibraryExW(PCWSTR(path.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
            .map(Module)
            .map_err(|error| {
            log(&format!("WebView2 Runtime version unavailable: WebView2Loader.dll couldn't load ({error})."));
            UNAVAILABLE
        })?;
        // SAFETY: these names and signatures are the two C entry points exported by the
        // Microsoft loader. The module is kept alive for the lifetime of the entry points.
        let (version, create) = unsafe {
            let version = GetProcAddress(module.0, s!("GetAvailableCoreWebView2BrowserVersionString"));
            let create = GetProcAddress(module.0, s!("CreateCoreWebView2EnvironmentWithOptions"));
            let (Some(version), Some(create)) = (version, create) else {
                log("WebView2 Runtime version unavailable: the loader's entry points are missing.");
                return Err(UNAVAILABLE);
            };
            (
                std::mem::transmute::<unsafe extern "system" fn() -> isize, RuntimeVersion>(version),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, CreateEnvironment>(create),
            )
        };
        let mut found = WebString::default();
        // SAFETY: null asks for the installed runtime; found is valid COM string out storage.
        unsafe { version(PCWSTR::null(), &mut found.0).ok() }.map_err(|error| {
            log(&format!("WebView2 Runtime version unavailable ({error})."));
            UNAVAILABLE
        })?;
        let found = found.text();
        log(&format!("WebView2 Runtime version found: {found}."));
        if found
            .split('.')
            .next()
            .and_then(|major| major.parse::<u32>().ok())
            .is_none_or(|major| major < MIN_RUNTIME_MAJOR)
        {
            return Err(UPDATE);
        }
        Ok(Self { create, _module: module })
    }
}

struct Apartment;

impl Apartment {
    fn enter() -> Result<Self> {
        // SAFETY: requests an STA on the current thread; successful initialization is paired
        // with RoUninitialize on this same thread.
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balances this thread's successful RoInitialize.
        unsafe { RoUninitialize() };
    }
}

/// The hidden window the pages hang from. WebView2 opens a page's file chooser in this
/// process, on this thread, as a dialog owned by this window: its modal loop held the app's main
/// thread until someone closed a window no one could see (the web block probe on Windows). A hook
/// on this thread refuses every window owned by this one before it is made, so the page's chooser
/// fails as cancelled and nothing opens.
struct Parent(HWND, HHOOK);

thread_local! {
    /// The window whose owned windows the hook refuses (one engine per thread).
    static REFUSED_OWNER: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
}

/// Refuses a top-level window owned by the pages' parent; everything else is passed on.
unsafe extern "system" fn refuse_owned_windows(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if u32::try_from(code) == Ok(HCBT_CREATEWND) {
        // SAFETY: for HCBT_CREATEWND, lparam points at a CBT_CREATEWNDW whose lpcs is the new
        // window's CREATESTRUCTW, both valid for this call.
        let window = unsafe { &*(*(lparam.0 as *const CBT_CREATEWNDW)).lpcs };
        let owner = REFUSED_OWNER.get();
        let child = window.style as u32 & WS_CHILD.0 != 0;
        if !owner.is_invalid() && window.hwndParent == owner && !child {
            log("refused a window a web page opened (a file chooser or another dialog)");
            return LRESULT(1);
        }
    }
    // SAFETY: the event goes on unchanged to any other hook.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

impl Parent {
    fn new() -> Result<Self> {
        // SAFETY: STATIC is a built-in window class; the parent and all its children live
        // on this STA. The popup has no WS_VISIBLE and is never shown. The hook is this
        // thread's own, its procedure in this module, so it takes no module handle.
        unsafe {
            let window = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )?;
            match SetWindowsHookExW(WH_CBT, Some(refuse_owned_windows), None, GetCurrentThreadId()) {
                Ok(hook) => {
                    REFUSED_OWNER.set(window);
                    Ok(Self(window, hook))
                }
                Err(error) => {
                    // Without the hook a page could hold the app: no pages, then.
                    let _ = DestroyWindow(window);
                    Err(error)
                }
            }
        }
    }
}

impl Drop for Parent {
    fn drop(&mut self) {
        REFUSED_OWNER.set(HWND(std::ptr::null_mut()));
        // SAFETY: WebView2 controllers have been closed, and this is the hook's and the
        // window's own thread.
        unsafe {
            let _ = UnhookWindowsHookEx(self.1);
            let _ = DestroyWindow(self.0);
        }
    }
}

struct BrowserProcess(HANDLE);

impl BrowserProcess {
    fn running(&self) -> bool {
        // SAFETY: this handle was opened with PROCESS_SYNCHRONIZE and is still live.
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_TIMEOUT }
    }
}

impl Drop for BrowserProcess {
    fn drop(&mut self) {
        // SAFETY: this owns the process handle returned by OpenProcess.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct Checked {
    loader: Loader,
    data: PathBuf,
    quiet: bool,
}

enum Runtime {
    Unprepared,
    Unavailable(&'static str),
    Checked(Checked),
    Running(Rc<Engine>),
    /// The app is quitting: its pages are gone, and WebView2 is closing since then.
    Closing(Rc<Engine>, Instant),
    Closed,
}

/// How long a quit waits for WebView2's browsers to close. They end with the app anyway, and a
/// busy computer can take many seconds over it (9 s on a PC under full load), so the quit
/// doesn't wait for a slow one.
const CLOSE_WAIT: Duration = Duration::from_secs(1);

thread_local! {
    static RUNTIME: RefCell<Runtime> = const { RefCell::new(Runtime::Unprepared) };
}

pub(super) fn prepare(data: Option<PathBuf>, quiet: bool, logger: fn(&str)) {
    let _ = LOGGER.set(logger);
    RUNTIME.with(|runtime| {
        if matches!(*runtime.borrow(), Runtime::Unprepared) {
            let state = match (Loader::check(), data) {
                (Ok(loader), Some(data)) => Runtime::Checked(Checked { loader, data, quiet }),
                (Err(problem), _) => Runtime::Unavailable(problem),
                (Ok(_), None) => {
                    log("WebView2 couldn't start without SoftPresenter's data folder.");
                    Runtime::Unavailable(START_FAILED)
                }
            };
            runtime.replace(state);
        }
    });
}

fn engine() -> std::result::Result<Rc<Engine>, &'static str> {
    RUNTIME.with(|runtime| {
        let state = runtime.replace(Runtime::Closed);
        let (state, answer) = match state {
            Runtime::Checked(checked) => match Engine::new(checked) {
                Ok(engine) => (Runtime::Running(engine.clone()), Ok(engine)),
                Err(error) => {
                    log(&format!("WebView2 couldn't start: {error}"));
                    (Runtime::Unavailable(START_FAILED), Err(START_FAILED))
                }
            },
            Runtime::Running(engine) => (Runtime::Running(engine.clone()), Ok(engine)),
            Runtime::Unavailable(problem) => (Runtime::Unavailable(problem), Err(problem)),
            other => (other, Err(START_FAILED)),
        };
        runtime.replace(state);
        answer
    })
}

/// A WebView2 environment: its own browser process and user data folder, and the proxy every
/// connection of its pages goes through.
struct Browser {
    environment: RefCell<Option<Result<ICoreWebView2Environment>>>,
    /// What the proxy lets the pages reach.
    privilege: Privilege,
    proxy: Option<Proxy>,
}

struct Engine {
    /// The browser all outside pages share, once one has opened.
    outside: RefCell<Option<Rc<Browser>>>,
    data: PathBuf,
    next_local: Cell<u64>,
    pending: Cell<usize>,
    closing: Cell<bool>,
    processes: RefCell<Vec<(u32, BrowserProcess)>>,
    next_profile: Cell<u64>,
    compositor: Compositor,
    graphics: Graphics,
    parent: Parent,
    queue: Option<DispatcherQueueController>,
    _apartment: Apartment,
    loader: Loader,
    quiet: bool,
}

impl Engine {
    fn new(checked: Checked) -> Result<Rc<Self>> {
        let apartment = Apartment::enter()?;
        let queue = if DispatcherQueue::GetForCurrentThread().is_ok() {
            None
        } else {
            // SAFETY: creates the WinRT dispatcher on the STA that owns the compositor.
            Some(unsafe {
                CreateDispatcherQueueController(DispatcherQueueOptions {
                    dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
                    threadType: DQTYPE_THREAD_CURRENT,
                    apartmentType: DQTAT_COM_NONE,
                })?
            })
        };
        if !GraphicsCaptureSession::IsSupported()? {
            return Err(Error::new(E_FAIL, "Windows Graphics Capture isn't available"));
        }
        // Browsers of local pages from an earlier run aren't needed again.
        let _ = std::fs::remove_dir_all(checked.data.join(LOCAL_FOLDER));
        Ok(Rc::new(Self {
            outside: RefCell::new(None),
            data: checked.data,
            next_local: Cell::new(0),
            pending: Cell::new(0),
            closing: Cell::new(false),
            processes: RefCell::new(Vec::new()),
            next_profile: Cell::new(0),
            compositor: Compositor::new()?,
            graphics: Graphics::new()?,
            parent: Parent::new()?,
            queue,
            _apartment: apartment,
            loader: checked.loader,
            quiet: checked.quiet,
        }))
    }

    /// The browser for a page: outside pages share one, a page opened locally gets its own.
    fn browser(self: &Rc<Self>, opening: Opening) -> std::result::Result<Rc<Browser>, &'static str> {
        if opening == Opening::Outside
            && let Some(browser) = self.outside.borrow().clone()
        {
            return Ok(browser);
        }
        let folder = if opening == Opening::Outside {
            self.data.join("WebView2")
        } else {
            let index = self.next_local.get();
            self.next_local.set(index + 1);
            self.data.join(LOCAL_FOLDER).join(index.to_string())
        };
        let privilege = Privilege::new(opening);
        let proxy = Proxy::start(privilege.clone(), log)
            .map_err(|error| log(&format!("A web page's proxy couldn't start: {error}")))
            .ok();
        if opening == Opening::Outside && proxy.is_none() {
            return Err(UNGUARDED);
        }
        let browser = Rc::new(Browser { environment: RefCell::new(None), privilege, proxy });
        if let Err(error) = self.start_browser(&browser, &folder) {
            log(&format!("WebView2 couldn't start a browser: {error}"));
            return Err(START_FAILED);
        }
        if opening == Opening::Outside {
            self.outside.replace(Some(browser.clone()));
        }
        Ok(browser)
    }

    fn start_browser(self: &Rc<Self>, browser: &Rc<Browser>, folder: &std::path::Path) -> Result<()> {
        std::fs::create_dir_all(folder).map_err(|error| Error::new(E_FAIL, error.to_string()))?;
        let folder = std::path::absolute(folder).map_err(|error| Error::new(E_FAIL, error.to_string()))?;
        let folder = wide(folder.as_os_str());
        let options = CoreWebView2EnvironmentOptions::default();
        let proxy = browser.proxy.as_ref().map(Proxy::address);
        // SAFETY: this options object has not yet been passed to WebView2.
        unsafe { options.set_additional_browser_arguments(browser_arguments(proxy.as_deref())) };
        let options: ICoreWebView2EnvironmentOptions = options.into();
        let (keep, engine) = (browser.clone(), self.clone());
        let done = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |status, environment| {
            engine.pending.set(engine.pending.get() - 1);
            let result = status.and_then(|()| environment.ok_or_else(|| Error::from_hresult(E_POINTER)));
            if let Err(error) = &result {
                log(&format!("WebView2 couldn't create its browser environment: {error}"));
            }
            keep.environment.replace(Some(result));
            Ok(())
        }));
        self.pending.set(self.pending.get() + 1);
        // SAFETY: the folder is a NUL-terminated absolute path; both COM objects are live
        // on this STA. WebView2 retains the completion handler until it calls it.
        let started = unsafe {
            (self.loader.create)(PCWSTR::null(), PCWSTR(folder.as_ptr()), options.as_raw(), done.as_raw()).ok()
        };
        if started.is_err() {
            self.pending.set(self.pending.get() - 1);
        }
        started
    }

    /// True once no controller is still arriving and every browser's process has ended.
    fn gone(&self) -> bool {
        self.pending.get() == 0 && !self.processes.borrow().iter().any(|(_, process)| process.running())
    }

    fn remember_process(&self, view: &ICoreWebView2) {
        let mut id = 0;
        // SAFETY: live WebView2 on its STA and a valid out pointer.
        if unsafe { view.BrowserProcessId(&mut id) }.is_err() || id == 0 {
            return;
        }
        let mut processes = self.processes.borrow_mut();
        processes.retain(|(_, process)| process.running());
        if !processes.iter().any(|(kept, _)| *kept == id) {
            // SAFETY: ask only for a waitable handle to the browser PID returned above.
            match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, id) } {
                Ok(handle) => processes.push((id, BrowserProcess(handle))),
                Err(error) => log(&format!("WebView2 browser process {id} couldn't be watched at quit: {error}")),
            }
        }
    }
}

/// Starts closing WebView2 once the app's pages are gone, and waits for nothing: the window's
/// thread goes on turning the event loop, where WebView2's last callbacks come (a controller
/// still arriving after its page was dropped is closed as it comes). [`closed`] says when it
/// is done. Waiting here held the window's thread for up to 9 s on a busy PC.
pub(super) fn close() {
    let state = match RUNTIME.with(|runtime| runtime.replace(Runtime::Closed)) {
        Runtime::Running(engine) => {
            engine.closing.set(true);
            // The browser outside pages share is let go as the local pages' own browsers were.
            engine.outside.replace(None);
            Runtime::Closing(engine, Instant::now())
        }
        closing @ Runtime::Closing(..) => closing,
        _ => Runtime::Closed,
    };
    RUNTIME.with(|runtime| runtime.replace(state));
}

/// True once WebView2 has closed: no controller is still arriving and every browser's process
/// has ended, or [`CLOSE_WAIT`] has passed since [`close`]. Its last things are done then: the
/// local pages' browsers' folders are deleted (if one still holds its folder, they are at the
/// next start). Asked as the event loop turns; true too when nothing was closing.
pub(super) fn closed() -> bool {
    let waiting = RUNTIME.with(|runtime| match &*runtime.borrow() {
        Runtime::Closing(engine, since) => Some(!engine.gone() && since.elapsed() < CLOSE_WAIT),
        _ => None,
    });
    match waiting {
        None => return true,
        Some(true) => return false,
        Some(false) => {}
    }
    let Runtime::Closing(engine, _) = RUNTIME.with(|runtime| runtime.replace(Runtime::Closed)) else { return true };
    let gone = engine.gone();
    if !gone {
        log("WebView2's browser was still closing when SoftPresenter quit; it ends on its own.");
    }
    if let Some(queue) = &engine.queue {
        let _ = queue.ShutdownQueueAsync();
    }
    if gone {
        let _ = std::fs::remove_dir_all(engine.data.join(LOCAL_FOLDER));
    }
    true
}

/// For a quit with no turn of the event loop left (Windows ending the session): waits here
/// for [`closed`], which is at most [`CLOSE_WAIT`] from [`close`].
pub(super) fn wait_closed() {
    while !closed() {
        pump(0.01);
    }
}

/// Processes STA callbacks in standalone checks and while the app is finishing its quit.
pub(super) fn pump(seconds: f64) {
    let began = Instant::now();
    let duration = Duration::try_from_secs_f64(seconds).unwrap_or_default();
    loop {
        let mut message = MSG::default();
        // SAFETY: this drains only the current thread's queue, dispatching each valid message
        // to its own window procedure. A pending quit is left for the outer message loop.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    PostQuitMessage(message.wParam.0 as i32);
                    return;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if began.elapsed() >= duration {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[derive(Clone, Copy, Default)]
enum Recovery {
    #[default]
    None,
    Reload,
    Reopen,
}

struct Guard {
    opening: Cell<Opening>,
    /// The page's own browser's privilege, which follows the page's (none for the browser
    /// outside pages share: theirs never changes).
    privilege: Option<Privilege>,
    /// Whether the page's connections go through a proxy. Without one the page may never be
    /// Outside.
    proxied: bool,
    loading: Cell<Loading>,
    navigation: Cell<Option<u64>>,
    generation: Cell<u64>,
    recovery: Cell<Recovery>,
}

impl Guard {
    fn starting(&self) {
        self.loading.set(Loading::Loading);
        self.generation.set(self.generation.get().wrapping_add(1));
    }

    fn goes(&self, uri: &str, main: bool) -> bool {
        let before = self.opening.get();
        let mut allowed = navigation_allowed(uri, main, &self.opening);
        if allowed && self.opening.get() == Opening::Outside && !self.proxied {
            // Nothing keeps an outside page off local addresses: it doesn't load.
            self.opening.set(before);
            allowed = false;
        }
        // The proxy takes the privilege the page has now before anything else goes out.
        if let Some(privilege) = &self.privilege {
            privilege.set(self.opening.get());
        }
        allowed
    }

    fn install(self: &Rc<Self>, view: &ICoreWebView2, environment: &ICoreWebView2Environment) -> Result<()> {
        let mut token = 0;
        // SAFETY: all handlers belong to a live view on this STA. Their event arguments
        // are owned COM references supplied by WebView2, and the out parameters are local.
        unsafe {
            // WebRTC sends UDP of its own, which the proxy can't carry or check (and WebView2
            // reads no switch to stop it), and a page's own print waits on a preview no one
            // sees: every document loses both before its own scripts run.
            view.AddScriptToExecuteOnDocumentCreated(
                w!("for (const name of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'RTCDataChannel', \
                     'RTCIceTransport']) { try { delete globalThis[name]; } catch (_) {} } \
                     try { globalThis.print = () => {}; } catch (_) {}"),
                &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|status, _| {
                    if let Err(error) = status {
                        log(&format!("WebView2 couldn't keep WebRTC and printing off a web page: {error}"));
                    }
                    Ok(())
                })),
            )?;
            let settings = view.Settings()?;
            settings.SetAreDefaultScriptDialogsEnabled(false)?;
            settings.SetIsWebMessageEnabled(false)?;
            settings.SetAreDevToolsEnabled(false)?;
            settings.SetAreDefaultContextMenusEnabled(false)?;
            let settings4 = settings.cast::<ICoreWebView2Settings4>()?;
            settings4.SetIsPasswordAutosaveEnabled(false)?;
            settings4.SetIsGeneralAutofillEnabled(false)?;

            let state = self.clone();
            view.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    if state.navigation.replace(Some(id)) != Some(id) {
                        state.starting();
                    }
                    let mut uri = WebString::default();
                    let go = args.Uri(&mut uri.0).is_ok() && state.goes(&uri.text(), true);
                    args.SetCancel(!go)
                })),
                &mut token,
            )?;
            let state = self.clone();
            // The view's own event for its frames takes the ordinary handler; the frame handler
            // type is for an ICoreWebView2Frame's NavigationStarting.
            view.add_FrameNavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut uri = WebString::default();
                    let go = args.Uri(&mut uri.0).is_ok() && state.goes(&uri.text(), false);
                    args.SetCancel(!go)
                })),
                &mut token,
            )?;
            let state = self.clone();
            view.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    if state.navigation.get() == Some(id) {
                        let mut success = BOOL::default();
                        args.IsSuccess(&mut success)?;
                        state.loading.set(if success.as_bool() { Loading::Loaded } else { Loading::Failed });
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            view.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                    args.map_or(Ok(()), |args| args.SetHandled(true))
                })),
                &mut token,
            )?;
            view.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(|_, args| {
                    let Some(args) = args else { return Ok(()) };
                    args.SetCancel(true)?;
                    args.SetHandled(true)
                })),
                &mut token,
            )?;
            view.add_PermissionRequested(
                &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                    let Some(args) = args else { return Ok(()) };
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    args.cast::<ICoreWebView2PermissionRequestedEventArgs3>()?.SetSavesInProfile(false)
                })),
                &mut token,
            )?;
            // With the default dialogs disabled, leaving the request unaccepted dismisses it.
            view.add_ScriptDialogOpening(
                &ScriptDialogOpeningEventHandler::create(Box::new(|_, _| Ok(()))),
                &mut token,
            )?;
            view.cast::<ICoreWebView2_10>()?.add_BasicAuthenticationRequested(
                &BasicAuthenticationRequestedEventHandler::create(Box::new(|_, args| {
                    args.map_or(Ok(()), |args| args.SetCancel(true))
                })),
                &mut token,
            )?;
            // A page asking for a client certificate gets none, and no dialog opens.
            view.cast::<ICoreWebView2_5>()?.add_ClientCertificateRequested(
                &ClientCertificateRequestedEventHandler::create(Box::new(|_, args| {
                    let Some(args) = args else { return Ok(()) };
                    args.SetCancel(true)?;
                    args.SetHandled(true)
                })),
                &mut token,
            )?;
            // Sharing the screen or saving the page would open a picker: neither opens.
            view.cast::<ICoreWebView2_27>()?.add_ScreenCaptureStarting(
                &ScreenCaptureStartingEventHandler::create(Box::new(|_, args| {
                    let Some(args) = args else { return Ok(()) };
                    args.SetCancel(true)?;
                    args.SetHandled(true)
                })),
                &mut token,
            )?;
            view.cast::<ICoreWebView2_25>()?.add_SaveAsUIShowing(
                &SaveAsUIShowingEventHandler::create(Box::new(|_, args| {
                    args.map_or(Ok(()), |args| args.SetCancel(true))
                })),
                &mut token,
            )?;
            view.cast::<ICoreWebView2_18>()?.add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                    args.map_or(Ok(()), |args| args.SetCancel(true))
                })),
                &mut token,
            )?;
            // Register before the first Navigate. Match all source kinds, including
            // requests from shared and service workers.
            let state = self.clone();
            let environment = environment.clone();
            view.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let opening = state.opening.get();
                    let mut uri = WebString::default();
                    let request = args.Request();
                    let readable = request.as_ref().is_ok_and(|request| request.Uri(&mut uri.0).is_ok());
                    if readable && resource_allowed(&uri.text(), opening) {
                        return Ok(());
                    }
                    // A refused request is answered here; WebView2 has no way to cancel one.
                    let answered = environment
                        .CreateWebResourceResponse(None, 403, w!("Forbidden"), w!("Cache-Control: no-store\r\n"))
                        .and_then(|blocked| args.SetResponse(&blocked));
                    if let Err(error) = answered {
                        // It must not go where it asked: send it nowhere. The proxy still
                        // refuses it if this fails too.
                        let sent_nowhere = request.and_then(|request| request.SetUri(w!("about:blank")));
                        log(&format!(
                            "WebView2 couldn't refuse a web page's request ({error}); sent nowhere: {}",
                            sent_nowhere.is_ok()
                        ));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            view.cast::<ICoreWebView2_22>()
                .and_then(|view| {
                    view.AddWebResourceRequestedFilterWithRequestSourceKinds(
                        w!("*"),
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                        COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                    )
                })
                .map_err(|error| Error::new(error.code(), format!("couldn't add the local address filter: {error}")))?;

            let state = self.clone();
            view.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    args.ProcessFailedKind(&mut kind)?;
                    // Chromium restarts auxiliary processes itself. A lost browser takes
                    // the controller with it, while a lost renderer can be reloaded.
                    match kind {
                        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => {
                            state.recovery.set(Recovery::Reopen);
                            state.starting();
                        }
                        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                        | COREWEBVIEW2_PROCESS_FAILED_KIND_FRAME_RENDER_PROCESS_EXITED
                        | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE
                            if !matches!(state.recovery.get(), Recovery::Reopen) =>
                        {
                            state.recovery.set(Recovery::Reload);
                            state.starting();
                        }
                        _ => {}
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        Ok(())
    }
}

struct Controller(ICoreWebView2Controller);

impl Drop for Controller {
    fn drop(&mut self) {
        // SAFETY: this controller belongs to the current STA; Close releases its event
        // handlers and detaches it from the visual and the browser.
        let _ = unsafe { self.0.Close() };
    }
}

struct View {
    capture: Option<Capture>,
    generation: u64,
    visual: ContainerVisual,
    web: ICoreWebView2,
    controller: Controller,
}

impl View {
    fn new(
        composition: ICoreWebView2CompositionController,
        environment: &ICoreWebView2Environment,
        page: &PageState,
    ) -> Result<Self> {
        let controller = Controller(composition.cast()?);
        let (width, height) = page.size;
        let visual = page.engine.compositor.CreateContainerVisual()?;
        visual.SetSize(Vector2 { X: width as f32, Y: height as f32 })?;
        let root: IUnknown = visual.cast()?;
        // SAFETY: the controller and the detached visual are live on the same STA. The
        // controller retains its root target. Bounds are physical pixels at raster scale 1.
        let web = unsafe {
            let scale = controller.0.cast::<ICoreWebView2Controller3>()?;
            scale.SetBoundsMode(COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS)?;
            scale.SetShouldDetectMonitorScaleChanges(false)?;
            scale.SetRasterizationScale(1.0)?;
            controller.0.cast::<ICoreWebView2Controller2>()?.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                A: 0,
                R: 0,
                G: 0,
                B: 0,
            })?;
            composition.SetRootVisualTarget(&root)?;
            controller.0.SetBounds(RECT { left: 0, top: 0, right: width as i32, bottom: height as i32 })?;
            controller.0.CoreWebView2()?
        };
        page.guard.install(&web, environment)?;
        if page.engine.quiet {
            // SAFETY: a live WebView2 on its own STA. Its audio normally goes straight
            // to the system's speakers, independent of the app's output audio.
            unsafe { web.cast::<ICoreWebView2_8>()?.SetIsMuted(true)? };
        }
        let view = Self { capture: None, generation: page.guard.generation.get(), visual, web, controller };
        view.set_shown(page.shown.get())?;
        view.navigate(&page.address)?;
        Ok(view)
    }

    fn set_shown(&self, shown: bool) -> Result<()> {
        let target = if shown {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        };
        // SAFETY: both interfaces are live, on their owning STA.
        unsafe {
            self.controller.0.SetIsVisible(shown)?;
            self.web.cast::<ICoreWebView2_19>()?.SetMemoryUsageTargetLevel(target)
        }
    }

    fn navigate(&self, address: &str) -> Result<()> {
        // SAFETY: this WebView2 is live on the current STA; Navigate copies the string.
        unsafe { self.web.Navigate(&HSTRING::from(address)) }
    }
}

struct PageState {
    view: RefCell<Option<View>>,
    engine: Rc<Engine>,
    browser: Rc<Browser>,
    guard: Rc<Guard>,
    address: String,
    size: (u32, u32),
    frames: WebFrames,
    shown: Cell<bool>,
    opening: Cell<bool>,
}

impl PageState {
    fn failed(&self, operation: &str, error: &Error) {
        self.guard.loading.set(Loading::Failed);
        log(&format!("WebView2 {operation} for {}: {error}", host(&self.address)));
    }

    fn service(self: &Rc<Self>) {
        match self.guard.recovery.replace(Recovery::None) {
            Recovery::None => {}
            Recovery::Reload => {
                if let Some(view) = self.view.borrow_mut().as_mut() {
                    view.capture = None;
                    // SAFETY: live view on its STA. The navigation is checked by the
                    // installed guard, including any redirects.
                    if let Err(error) = unsafe { view.web.Reload() } {
                        self.failed("couldn't reload the page", &error);
                    }
                }
            }
            Recovery::Reopen => {
                self.view.replace(None);
                if self.engine.processes.borrow().iter().any(|(_, process)| process.running()) {
                    self.guard.recovery.set(Recovery::Reopen);
                    return;
                }
                self.guard.navigation.set(None);
            }
        }
        if self.view.borrow().is_some()
            || self.opening.get()
            || self.engine.closing.get()
            || self.guard.loading.get() == Loading::Failed
        {
            return;
        }
        let environment = self.browser.environment.borrow().clone();
        match environment {
            None => {}
            Some(Err(_)) => self.guard.loading.set(Loading::Failed),
            Some(Ok(environment)) => {
                if let Err(error) = self.open_view(&environment) {
                    self.failed("couldn't open the page", &error);
                }
            }
        }
    }

    fn open_view(self: &Rc<Self>, environment: &ICoreWebView2Environment) -> Result<()> {
        let environment10 = environment.cast::<ICoreWebView2Environment10>()?;
        let profile = self.engine.next_profile.get();
        self.engine.next_profile.set(profile + 1);
        let weak = Rc::downgrade(self);
        let engine = self.engine.clone();
        let environment = environment.clone();
        let done =
            CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(move |status, controller| {
                engine.pending.set(engine.pending.get() - 1);
                let result = status.and_then(|()| controller.ok_or_else(|| Error::from_hresult(E_POINTER)));
                if let Ok(composition) = &result
                    && let Ok(base) = composition.cast::<ICoreWebView2Controller>()
                {
                    // SAFETY: the callback is on the creating STA and the controller is live.
                    if let Ok(view) = unsafe { base.CoreWebView2() } {
                        engine.remember_process(&view);
                    }
                    if weak.strong_count() == 0 || engine.closing.get() {
                        drop(Controller(base));
                        return Ok(());
                    }
                }
                if let Some(page) = weak.upgrade() {
                    page.opening.set(false);
                    match result.and_then(|composition| View::new(composition, &environment, &page)) {
                        Ok(view) => {
                            page.view.replace(Some(view));
                        }
                        Err(error) => page.failed("couldn't open the page", &error),
                    }
                }
                Ok(())
            }));
        // SAFETY: controller options and completion handler are live on this STA. The
        // callback is retained by WebView2. Each page has its own in-private profile.
        let options = unsafe {
            let options = environment10.CreateCoreWebView2ControllerOptions()?;
            options.SetIsInPrivateModeEnabled(true)?;
            options.SetProfileName(&HSTRING::from(format!("WebBox{profile}")))?;
            options
        };
        self.opening.set(true);
        self.engine.pending.set(self.engine.pending.get() + 1);
        // SAFETY: the parent HWND belongs to this STA and is kept until the callback ends.
        let started = unsafe {
            environment10.CreateCoreWebView2CompositionControllerWithOptions(self.engine.parent.0, &options, &done)
        };
        if started.is_err() {
            self.opening.set(false);
            self.engine.pending.set(self.engine.pending.get() - 1);
        }
        started
    }
}

pub(super) struct Page(Rc<PageState>);

impl Page {
    pub fn open(address: &str, width: u32, height: u32, frames: WebFrames) -> std::result::Result<Self, String> {
        let parsed =
            url::Url::parse(address).map_err(|_| format!("The web address for {} couldn't be read.", host(address)))?;
        let opening = Opening::confirmed(address, parsed.host_str().unwrap_or_default());
        let engine = engine()?;
        let browser = engine.browser(opening).map_err(|problem| {
            if problem == UNGUARDED {
                log(&format!("{UNGUARDED} ({})", host(address)));
            }
            problem.to_owned()
        })?;
        if browser.environment.borrow().as_ref().is_some_and(Result::is_err) {
            return Err(START_FAILED.to_owned());
        }
        let own = opening != Opening::Outside;
        let state = Rc::new(PageState {
            view: RefCell::new(None),
            engine,
            guard: Rc::new(Guard {
                opening: Cell::new(opening),
                privilege: own.then(|| browser.privilege.clone()),
                proxied: browser.proxy.is_some(),
                loading: Cell::new(Loading::Loading),
                navigation: Cell::new(None),
                generation: Cell::new(0),
                recovery: Cell::new(Recovery::None),
            }),
            browser,
            address: address.to_owned(),
            size: (width, height),
            frames,
            shown: Cell::new(true),
            opening: Cell::new(false),
        });
        state.service();
        Ok(Self(state))
    }

    pub fn loading(&self) -> Loading {
        self.0.guard.loading.get()
    }

    pub fn set_shown(&self, shown: bool) {
        self.0.shown.set(shown);
        if let Some(view) = self.0.view.borrow_mut().as_mut() {
            if let Err(error) = view.set_shown(shown) {
                self.0.failed("couldn't change the page's visibility", &error);
            }
            if !shown {
                view.capture = None;
            }
        }
    }

    pub fn capture(&self) {
        self.0.service();
        let mut slot = self.0.view.borrow_mut();
        let Some(view) = slot.as_mut() else { return };
        let generation = self.0.guard.generation.get();
        if view.generation != generation {
            view.generation = generation;
            view.capture = None;
        }
        if self.loading() != Loading::Loaded || !self.0.shown.get() {
            return;
        }
        let graphics = &self.0.engine.graphics;
        let result = (|| {
            if view.capture.is_none() {
                view.capture = Some(Capture::new(graphics, &view.visual, self.0.size)?);
            }
            if let Some(capture) = view.capture.as_mut() {
                capture.read(graphics, &self.0.frames)?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            view.capture = None;
            self.0.failed("couldn't capture the page", &error);
        }
    }

    pub fn ask(&self, script: &str, reply: impl FnOnce(Option<String>) + 'static) {
        let Some(web) = self.0.view.borrow().as_ref().map(|view| view.web.clone()) else {
            reply(None);
            return;
        };
        let reply = Rc::new(RefCell::new(Some(reply)));
        let complete = reply.clone();
        let done = ExecuteScriptCompletedHandler::create(Box::new(move |status, json| {
            let text = status.ok().and_then(|()| serde_json::from_str::<String>(&json).ok());
            let callback = complete.borrow_mut().take();
            if let Some(callback) = callback {
                callback(text);
            }
            Ok(())
        }));
        // SAFETY: web is a live WebView2 on this STA. The SDK copies the script and retains
        // the completion handler for its single callback.
        let started = unsafe { web.ExecuteScript(&HSTRING::from(script), &done) };
        if started.is_err() {
            let callback = reply.borrow_mut().take();
            if let Some(callback) = callback {
                callback(None);
            }
        }
    }
}

struct Graphics {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    capture_device: IDirect3DDevice,
}

impl Graphics {
    fn new() -> Result<Self> {
        let mut device = None;
        let mut context = None;
        // SAFETY: the out parameters point to local storage. We own the returned device
        // and context, and use only this thread for immediate context calls.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        let device = device.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let context = context.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let dxgi: IDXGIDevice = device.cast()?;
        let shared: ID3D11Multithread = context.cast()?;
        // SAFETY: live D3D11 and DXGI interfaces. Windows Graphics Capture uses the
        // same device from its worker, so the immediate context takes the D3D11 lock.
        let capture_device = unsafe {
            // It returns whether protection was on before; it is on from here either way.
            let _was_protected = shared.SetMultithreadProtected(true);
            CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?
        };
        Ok(Self { device, context, capture_device })
    }

    fn staging(&self, width: u32, height: u32) -> Result<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        let mut texture = None;
        // SAFETY: the description and out pointer are live for this call. Staging textures
        // start without data and are filled by copies from the frame pool.
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut texture))? };
        texture.ok_or_else(|| Error::from_hresult(E_POINTER))
    }

    fn read(&self, texture: &ID3D11Texture2D, width: u32, height: u32) -> Result<Option<Vec<u8>>> {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: texture lives on this context's device and is a CPU-readable staging
        // texture. Only this thread maps, reads or unmaps our staging textures.
        unsafe {
            match self.context.Map(texture, 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32, Some(&mut mapped)) {
                Ok(()) => {}
                Err(error) if error.code() == DXGI_ERROR_WAS_STILL_DRAWING => return Ok(None),
                Err(error) => return Err(error),
            }
        }
        let row = width as usize * 4;
        let pitch = mapped.RowPitch as usize;
        let bytes = if !mapped.pData.is_null() && pitch >= row {
            let mut bytes = Vec::with_capacity(row * height as usize);
            for y in 0..height as usize {
                // SAFETY: Map guarantees a readable row of pitch bytes at each row offset.
                // Read only the pixel bytes of each row while the resource is still mapped.
                let source = unsafe { std::slice::from_raw_parts(mapped.pData.cast::<u8>().add(y * pitch), row) };
                bytes.extend_from_slice(source);
            }
            Some(bytes)
        } else {
            None
        };
        // SAFETY: the same live subresource was successfully mapped above.
        unsafe { self.context.Unmap(texture, 0) };
        let mut bytes = bytes.ok_or_else(|| Error::new(E_FAIL, "the mapped web picture has invalid rows"))?;
        // Graphics Capture gives premultiplied BGRA; the renderer accepts straight BGRA.
        crate::unpremultiply(&mut bytes);
        Ok(Some(bytes))
    }
}

struct Capture {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    size: (u32, u32),
    staging: [ID3D11Texture2D; 2],
    /// Slots with copies on their way, oldest first. Only map work from an earlier poll.
    pending: Vec<usize>,
}

impl Capture {
    fn new(graphics: &Graphics, visual: &ContainerVisual, size: (u32, u32)) -> Result<Self> {
        let (width, height) = size;
        let staging = [graphics.staging(width, height)?, graphics.staging(width, height)?];
        let item = GraphicsCaptureItem::CreateFromVisual(visual)?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &graphics.capture_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            SizeInt32 { Width: width as i32, Height: height as i32 },
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        let capture = Self { session, pool, size, staging, pending: Vec::with_capacity(2) };
        capture.session.SetIsCursorCaptureEnabled(false)?;
        // Detached visuals never put a border on a display. Older versions of Windows may
        // lack this setter, and Windows can decline the request.
        let _ = capture.session.SetIsBorderRequired(false);
        capture.session.StartCapture()?;
        Ok(capture)
    }

    fn read(&mut self, graphics: &Graphics, frames: &WebFrames) -> Result<()> {
        let (width, height) = self.size;
        // Try the newest copy first. If it's finished, the older copy can be dropped.
        for (position, &slot) in self.pending.iter().enumerate().rev() {
            if let Some(bytes) = graphics.read(&self.staging[slot], width, height)? {
                frames.put_bgra(width, height, bytes);
                self.pending.drain(..=position);
                break;
            }
        }

        // The pool is bounded. When a page runs between polls, take only its newest frame.
        let mut newest = None;
        for _ in 0..2 {
            match self.pool.TryGetNextFrame() {
                Ok(frame) => {
                    if let Some(old) = newest.replace(frame) {
                        old.Close()?;
                    }
                }
                Err(error) if error.code().is_ok() || error.code() == E_POINTER => break,
                Err(error) => return Err(error),
            }
        }
        if let Some(frame) = newest {
            let copied = (|| {
                let Some(slot) = (0..self.staging.len()).find(|slot| !self.pending.contains(slot)) else {
                    return Ok(());
                };
                let content = frame.ContentSize()?;
                if content.Width != width as i32 || content.Height != height as i32 {
                    return Ok(());
                }
                let surface = frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?;
                // SAFETY: the capture frame and surface are live. The source comes from
                // this device's fixed-size BGRA pool and matches the staging texture.
                unsafe {
                    let source: ID3D11Texture2D = surface.GetInterface()?;
                    graphics.context.CopyResource(&self.staging[slot], &source);
                    // Submit the asynchronous copy before the frame is returned to the pool.
                    graphics.context.Flush();
                }
                self.pending.push(slot);
                Ok(())
            })();
            let closed = frame.Close();
            copied.and(closed)?;
        }
        Ok(())
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
