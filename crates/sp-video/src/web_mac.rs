//! Web pages on macOS: the system's web view (WKWebView), in a borderless window far off every
//! screen, its pictures taken with its own snapshot call and drawn into RGBA frames.
//!
//! Three of the web view's settings used here are not in Apple's published interface, and are
//! called only when the web view answers to them (so a macOS without them gets a slower page,
//! never a crash):
//!
//! - window occlusion detection, turned off: without it, WebKit treats a page whose window is
//!   off-screen as hidden and all but stops it (no animation frames, timers twice a second,
//!   pictures taking a second), which was measured;
//! - drawing its own background, turned off: so a page with no background of its own is
//!   see-through over the slide, as a caption layer must be;
//! - WebRTC's peer connections, turned off: the content rules never see their connections
//!   (UDP, and TURN over TCP), and the web block probe showed an outside page reaching this
//!   computer through them. A page has no `RTCPeerConnection` then, as on Linux; the VoxLive
//!   screen page doesn't use one. If a macOS lacks the setting, the view logs it and keeps
//!   WebRTC.
//!
//! [`Guard`] checks navigations and permissions. A WebKit content rule list also checks what
//! an outside page loads (see `web.rs`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use block2::{DynBlock, RcBlock};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSBackingStoreType, NSColor, NSImage, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask};
use objc2_core_foundation::{CFRunLoop, CGPoint, CGRect, CGSize, kCFRunLoopDefaultMode};
use objc2_foundation::{NSError, NSNumber, NSObject, NSObjectProtocol, NSString, NSURL, NSURLRequest};
use objc2_web_kit::{
    WKAudiovisualMediaTypes, WKContentRuleList, WKContentRuleListStore, WKFrameInfo, WKMediaCaptureType, WKNavigation,
    WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationResponse,
    WKNavigationResponsePolicy, WKPermissionDecision, WKSecurityOrigin, WKSnapshotConfiguration, WKUIDelegate,
    WKWebView, WKWebViewConfiguration, WKWebsiteDataStore, WKWindowFeatures,
};

use crate::web::{GIVE_UP, Loading, Opening, WebFrames, host, local_rule_json, may_go};

/// How far the page has got (0 loading, 1 loaded, 2 failed) and its remaining privileges.
#[derive(Default)]
struct State {
    loading: Cell<u8>,
    opening: Cell<Opening>,
    rules_installed: Cell<bool>,
}

impl State {
    fn allows_navigation(&self, scheme: &str, host: &str, main: bool) -> bool {
        let opening = self.opening.get();
        if !self.rules_installed.get() || !may_go(scheme, host, main, opening) {
            return false;
        }
        // A local page can leave for the web, but it cannot take its local privileges with it.
        self.opening.set(opening.after_navigation(host, main));
        true
    }
}

define_class!(
    // SAFETY:
    // - NSObject has no subclassing requirements.
    // - `Guard` does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SoftPresenterWebGuard"]
    #[ivars = State]
    struct Guard;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for Guard {}

    // SAFETY: each method's selector, arguments and return match the protocol's.
    unsafe impl WKNavigationDelegate for Guard {
        /// A page or frame going somewhere: only to an allowed address, never a download, and
        /// never into a new window.
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_action(
            &self,
            _web: &WKWebView,
            action: &WKNavigationAction,
            decision: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            // Whether the page asked for a download (the `download` attribute of a link) is known
            // from macOS 11.3; before, the action can't say, and a download is still refused
            // when its answer comes (in `decide_response`, as something the view can't show).
            let can_say_download = action.respondsToSelector(sel!(shouldPerformDownload));
            // SAFETY: plain getters on live objects WebKit hands the delegate;
            // `shouldPerformDownload` is called only when the action answers to it.
            let (url, main, new_window, download) = unsafe {
                let target = action.targetFrame();
                (
                    action.request().URL(),
                    target.as_ref().is_some_and(|frame| frame.isMainFrame()),
                    target.is_none(),
                    can_say_download && action.shouldPerformDownload(),
                )
            };
            let go = !new_window
                && !download
                && url.is_some_and(|url| {
                    let scheme = url.scheme().map(|scheme| scheme.to_string()).unwrap_or_default();
                    let host = url.host().map(|host| host.to_string()).unwrap_or_default();
                    self.ivars().allows_navigation(&scheme, &host, main)
                });
            decision.call((if go { WKNavigationActionPolicy::Allow } else { WKNavigationActionPolicy::Cancel },));
        }

        /// What came back: shown if the web view can show it, otherwise (a download) not.
        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn decide_response(
            &self,
            _web: &WKWebView,
            response: &WKNavigationResponse,
            decision: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
        ) {
            // SAFETY: a plain getter on a live object.
            let shown = unsafe { response.canShowMIMEType() };
            decision
                .call((if shown { WKNavigationResponsePolicy::Allow } else { WKNavigationResponsePolicy::Cancel },));
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn finished(&self, _web: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.ivars().loading.set(1);
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn failed_to_start(&self, _web: &WKWebView, _navigation: Option<&WKNavigation>, _error: &NSError) {
            self.ivars().loading.set(2);
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn failed(&self, _web: &WKWebView, _navigation: Option<&WKNavigation>, _error: &NSError) {
            self.ivars().loading.set(2);
        }

        /// The page's own process stopped (it ran out of memory, say): load it again, so a
        /// screen doesn't stay blank.
        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn process_ended(&self, web: &WKWebView) {
            if self.ivars().rules_installed.get() {
                self.ivars().loading.set(0);
                // SAFETY: a plain call on a live web view, on the main thread.
                unsafe { web.reload() };
            }
        }
    }

    // SAFETY: each method's selector, arguments and return match the protocol's.
    unsafe impl WKUIDelegate for Guard {
        /// A page asking for a new window gets none.
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn new_window(
            &self,
            _web: &WKWebView,
            _configuration: &WKWebViewConfiguration,
            _action: &WKNavigationAction,
            _features: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            None
        }

        /// A page asking for the camera or microphone is refused (the app has no reason to
        /// give a slide either, and macOS would ask the operator in the middle of a service).
        /// WebKit asks this from macOS 12; macOS 11 never calls it.
        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn camera(
            &self,
            _web: &WKWebView,
            _origin: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            _kind: WKMediaCaptureType,
            decision: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            decision.call((WKPermissionDecision::Deny,));
        }
    }
);

impl Guard {
    fn new(mtm: MainThreadMarker) -> Retained<Guard> {
        let this = Guard::alloc(mtm).set_ivars(State::default());
        // SAFETY: NSObject's plain initialiser.
        unsafe { msg_send![super(this), init] }
    }
}

/// A page waiting for compilation. Weak references let a page close while it waits.
struct PendingLoad {
    view: Weak<WKWebView>,
    guard: Weak<Guard>,
    request: Retained<NSURLRequest>,
}

impl PendingLoad {
    fn complete(self, rules: Option<&WKContentRuleList>) {
        let (Some(view), Some(guard)) = (self.view.load(), self.guard.load()) else { return };
        let Some(rules) = rules else {
            guard.ivars().loading.set(2);
            return;
        };
        // SAFETY: plain calls on live objects on the main thread. Install the rules in this
        // view's controller before the initial request reaches WebKit.
        unsafe {
            view.configuration().userContentController().addContentRuleList(rules);
            guard.ivars().rules_installed.set(true);
            view.loadRequest(&self.request);
        }
    }
}

enum RuleList {
    Unstarted { retry_at: Option<Instant> },
    Compiling(Vec<PendingLoad>),
    Ready(Retained<WKContentRuleList>),
}

const RULE_RETRY_DELAY: Duration = Duration::from_secs(60);

impl RuleList {
    fn start(&mut self, now: Instant) -> bool {
        if matches!(self, RuleList::Unstarted { retry_at } if retry_at.is_none_or(|at| now >= at)) {
            *self = RuleList::Compiling(Vec::new());
            return true;
        }
        false
    }
}

thread_local! {
    static RULE_LIST: RefCell<RuleList> = const { RefCell::new(RuleList::Unstarted { retry_at: None }) };
}

pub(super) static RULE_FAILURE_LOGGER: OnceLock<fn(&str)> = OnceLock::new();

fn load_with_rules(mtm: MainThreadMarker, load: PendingLoad) {
    let compile = RULE_LIST.with(|cache| {
        let mut state = cache.borrow_mut();
        let compile = state.start(Instant::now());
        match &mut *state {
            RuleList::Compiling(waiting) => {
                waiting.push(load);
            }
            RuleList::Ready(rules) => {
                let rules = rules.clone();
                drop(state);
                load.complete(Some(&rules));
            }
            RuleList::Unstarted { .. } => {
                drop(state);
                load.complete(None);
            }
        }
        compile
    });
    if !compile {
        return;
    }
    // SAFETY: the WebKit rule store is obtained on the main thread.
    let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(mtm) }) else {
        rules_compiled(Err("WebKit's rule list store is unavailable.".to_owned()), Instant::now());
        return;
    };
    let done = RcBlock::new(|rules: *mut WKContentRuleList, error: *mut NSError| {
        // SAFETY: WebKit calls this on the main thread with live objects or null pointers.
        let result = unsafe {
            if let Some(error) = error.as_ref() {
                Err(error.localizedDescription().to_string())
            } else {
                Retained::retain(rules).ok_or_else(|| "WebKit returned no rule list.".to_owned())
            }
        };
        rules_compiled(result, Instant::now());
    });
    // SAFETY: the store is live on the main thread, both strings are valid, and WebKit copies
    // the completion block and calls it once, on the main thread.
    unsafe {
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(&NSString::from_str("SoftPresenterBlockLocalAddresses")),
            Some(&NSString::from_str(&local_rule_json())),
            Some(&done),
        );
    }
}

fn rules_compiled(result: Result<Retained<WKContentRuleList>, String>, now: Instant) {
    let next = match &result {
        Ok(rules) => RuleList::Ready(rules.clone()),
        Err(_) => RuleList::Unstarted { retry_at: Some(now + RULE_RETRY_DELAY) },
    };
    let RuleList::Compiling(waiting) = RULE_LIST.with(|cache| cache.replace(next)) else { return };
    if let Err(reason) = &result {
        let message = format!("Web pages could not load because WebKit's local address rules failed: {reason}");
        if let Some(log) = RULE_FAILURE_LOGGER.get() {
            log(&message);
        } else {
            eprintln!("[web] {message}");
        }
    }
    for load in waiting {
        load.complete(result.as_deref().ok());
    }
}

/// A page in its off-screen window.
pub struct Page {
    window: Retained<NSWindow>,
    view: Retained<WKWebView>,
    guard: Retained<Guard>,
    frames: WebFrames,
    /// When the picture on its way was asked for.
    asked: Rc<Cell<Option<Instant>>>,
    size: (usize, usize),
}

impl Page {
    pub fn open(address: &str, width: u32, height: u32, frames: WebFrames) -> Result<Page, String> {
        let mtm = MainThreadMarker::new().ok_or("A web page is opened on the main thread.")?;
        let url = NSURL::URLWithString(&NSString::from_str(address))
            .ok_or_else(|| format!("The web address for {} couldn't be read.", host(address)))?;
        // Grant local privileges only when Foundation also reads a local host.
        let opening = Opening::confirmed(address, &url.host().map_or_else(String::new, |host| host.to_string()));
        // The window: borderless, see-through, far off every screen, never in the window
        // cycle, Mission Control or the Window menu, and never taking a click.
        let place = CGRect::new(off_screen(), CGSize::new(f64::from(width), f64::from(height)));
        // SAFETY: a plain initialiser on the main thread.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                place,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: the window is kept by `Page` and closed in its `drop`, so AppKit must not
        // release it on close as well.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setIgnoresMouseEvents(true);
        window.setHasShadow(false);
        window.setExcludedFromWindowsMenu(true);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::Transient
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenNone,
        );
        // The page is laid out `width` × `height` CSS pixels and drawn at that many pixels:
        // on a Retina screen (two pixels a point) its view is half the size in points, zoomed
        // to half, so WebKit doesn't draw four times the pixels only for them to be shrunk.
        let scale = window.backingScaleFactor().max(1.0);
        let points = CGSize::new(f64::from(width) / scale, f64::from(height) / scale);
        window.setContentSize(points);

        // SAFETY: plain configuration calls on new objects, on the main thread.
        let view = unsafe {
            let configuration = WKWebViewConfiguration::new(mtm);
            // Nothing is kept between pages, or on disk.
            configuration.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
            // A page's video or sound plays without a click: a slide is never clicked.
            configuration.setMediaTypesRequiringUserActionForPlayback(WKAudiovisualMediaTypes::None);
            let preferences = configuration.preferences();
            preferences.setJavaScriptCanOpenWindowsAutomatically(false);
            // Set before the view takes the preferences. The setter takes one BOOL and returns
            // nothing, and is called only when the preferences say they have it.
            let peer_connections = sel!(_setPeerConnectionEnabled:);
            let answers: bool = msg_send![&*preferences, respondsToSelector: peer_connections];
            if answers {
                let _: () = msg_send![&*preferences, _setPeerConnectionEnabled: false];
            } else if let Some(log) = RULE_FAILURE_LOGGER.get() {
                log("This Mac's web view has no setting to turn WebRTC off: web pages keep it.");
            }
            WKWebView::initWithFrame_configuration(
                WKWebView::alloc(mtm),
                CGRect::new(CGPoint::new(0.0, 0.0), points),
                &configuration,
            )
        };
        let guard = Guard::new(mtm);
        guard.ivars().opening.set(opening);
        // SAFETY: the delegates are weak references; `guard` is kept by `Page` for as long as
        // the view.
        unsafe {
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*guard)));
            view.setUIDelegate(Some(ProtocolObject::from_ref(&*guard)));
            view.setPageZoom(1.0 / scale);
        }
        // The two settings outside Apple's published interface (see the module's notes), each
        // only when the view answers to it.
        // SAFETY: `respondsToSelector:` is NSObject's; each setter takes one BOOL and returns
        // nothing, and is called only when the view says it has it.
        unsafe {
            let answers = |selector| -> bool { msg_send![&*view, respondsToSelector: selector] };
            if answers(sel!(_setWindowOcclusionDetectionEnabled:)) {
                let _: () = msg_send![&*view, _setWindowOcclusionDetectionEnabled: false];
            }
            if answers(sel!(_setDrawsBackground:)) {
                let _: () = msg_send![&*view, _setDrawsBackground: false];
            } else if answers(sel!(setDrawsBackground:)) {
                let _: () = msg_send![&*view, setDrawsBackground: false];
            }
        }
        window.setContentView(Some(&view));
        window.orderFrontRegardless();
        let request = NSURLRequest::requestWithURL(&url);
        load_with_rules(mtm, PendingLoad { view: Weak::from(&view), guard: Weak::from(&guard), request });
        Ok(Page {
            window,
            view,
            guard,
            frames,
            asked: Rc::new(Cell::new(None)),
            size: (width as usize, height as usize),
        })
    }

    /// Shows or hides the page's view in its window. Hidden, WebKit counts the page as not
    /// visible and rests it (no animation frames, slow timers); shown, it runs at once.
    pub fn set_shown(&self, shown: bool) {
        self.view.setHidden(!shown);
    }

    /// Puts the window back where it is kept, far off every screen, when it is found on a
    /// display (the system has moved it: it is see-through, kept in front and as big as a
    /// screen, so a page there would show over whatever is on that display); true then. A
    /// window on no display is left where it is.
    pub fn keep_off_screen(&self) -> bool {
        let found = self.window.screen().is_some();
        if found {
            self.window.setFrameOrigin(off_screen());
        }
        found
    }

    pub fn loading(&self) -> Loading {
        match self.guard.ivars().loading.get() {
            1 => Loading::Loaded,
            2 => Loading::Failed,
            _ => Loading::Loading,
        }
    }

    pub fn capture(&self) {
        // Nothing until the page has loaded, so a half-drawn page is never shown.
        if self.loading() != Loading::Loaded || self.asked.get().is_some_and(|at| at.elapsed() < GIVE_UP) {
            return;
        }
        let Some(mtm) = MainThreadMarker::new() else { return };
        self.asked.set(Some(Instant::now()));
        let (asked, frames, (width, height)) = (self.asked.clone(), self.frames.clone(), self.size);
        let done = RcBlock::new(move |image: *mut NSImage, _error: *mut NSError| {
            asked.set(None);
            // SAFETY: WebKit passes a live image, or null when there is none.
            let Some(image) = (unsafe { image.as_ref() }) else { return };
            // SAFETY: a null rectangle and no context or hints ask for the whole image.
            let picture = unsafe { image.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None) };
            if let Some(frame) = picture.and_then(|picture| crate::mac::draw_at(&picture, width, height)) {
                frames.put(frame);
            }
        });
        // SAFETY: plain calls on the main thread; the block is copied by WebKit and called
        // once, on the main thread.
        unsafe {
            let configuration = WKSnapshotConfiguration::new(mtm);
            configuration.setAfterScreenUpdates(false);
            configuration.setSnapshotWidth(Some(&NSNumber::new_f64(self.view.frame().size.width)));
            self.view.takeSnapshotWithConfiguration_completionHandler(Some(&configuration), &done);
        }
    }

    pub fn ask(&self, script: &str, reply: impl FnOnce(Option<String>) + 'static) {
        if !self.guard.ivars().rules_installed.get() {
            reply(None);
            return;
        }
        let reply = RefCell::new(Some(reply));
        let done = RcBlock::new(move |result: *mut AnyObject, _error: *mut NSError| {
            // SAFETY: WebKit passes the script's result as a live object, or null.
            let text = unsafe { result.as_ref() }
                .and_then(|result| result.downcast_ref::<NSString>())
                .map(|text| text.to_string());
            if let Some(reply) = reply.borrow_mut().take() {
                reply(text);
            }
        });
        // SAFETY: a plain call on the main thread; the block is copied and called once.
        unsafe { self.view.evaluateJavaScript_completionHandler(&NSString::from_str(script), Some(&done)) };
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        // SAFETY: plain calls on live objects, on the main thread (where `Page` lives).
        unsafe {
            self.view.stopLoading();
            self.view.setNavigationDelegate(None);
            self.view.setUIDelegate(None);
        }
        self.window.setContentView(None);
        self.window.close();
    }
}

/// Where a page's window is kept: far off every screen.
fn off_screen() -> CGPoint {
    CGPoint::new(-40000.0, -40000.0)
}

/// Runs the main thread's run loop for a while.
pub fn pump(seconds: f64) {
    // SAFETY: the default mode is a static string the framework defines; running the current
    // thread's run loop for a while has no other requirement.
    unsafe { CFRunLoop::run_in_mode(kCFRunLoopDefaultMode, seconds, false) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn going_outside_in_the_main_frame_drops_local_privileges() {
        assert!(!State::default().allows_navigation("https", "example.org", true), "outside fails closed");
        for opening in [Opening::Local, Opening::LoopbackHttp] {
            let state = State { opening: Cell::new(opening), ..State::default() };
            assert!(!state.allows_navigation("https", "example.org", true), "no navigation before rules");
            assert!(!state.allows_navigation("https", "router.lan", true), "even for a local box");
            state.rules_installed.set(true);
            assert!(state.allows_navigation("https", "router.lan", true));
            assert!(state.allows_navigation("https", "example.org", false));
            assert!(!state.allows_navigation("http", "example.org", true));
            assert_eq!(state.opening.get(), opening, "only the main frame changes privileges");
            assert!(state.allows_navigation("https", "example.org", true));
            assert_eq!(state.opening.get(), Opening::Outside);
            for main in [true, false] {
                assert!(!state.allows_navigation("https", "router.lan", main));
                assert!(!state.allows_navigation("http", "127.0.0.1", main));
            }
        }
    }

    #[test]
    fn rule_compile_failure_can_be_retried_on_a_later_open() {
        let start = |now| RULE_LIST.with(|cache| cache.borrow_mut().start(now));
        let now = Instant::now();
        assert!(start(now));
        assert!(!start(now), "other opens share the compilation already in flight");
        rules_compiled(Err("test compilation failure".to_owned()), now);
        assert!(!start(now));
        assert!(!start(now + Duration::from_secs(59)));
        let retry = now + Duration::from_secs(60);
        assert!(start(retry), "the next open can compile again after a minute");
        assert!(!start(retry), "only one retry is started");
        rules_compiled(Err("test retry failure".to_owned()), retry);
        assert!(!start(retry), "a failed retry starts a fresh cooldown");
        assert!(start(retry + Duration::from_secs(60)));
    }
}
