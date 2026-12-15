//! WebKitGTK draws into a GTK3 offscreen window. Its snapshots keep the alpha channel so
//! captions can sit over a slide. Winit services GTK and WebKit on the app's main thread.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use ::gtk::cairo::{Context, Format, ImageSurface, Surface};
use ::gtk::gdk::RGBA;
use ::gtk::gio::Cancellable;
use ::gtk::gio::prelude::CancellableExt;
use ::gtk::glib::{self, MainContext};
use ::gtk::prelude::*;
use webkit2gtk::*;

use crate::Frame;
use crate::web::{GIVE_UP, Loading, Opening, WebFrames, cairo_frame, host, local_rule_json, navigation_allowed};

pub(super) static RULE_FAILURE_LOGGER: OnceLock<fn(&str)> = OnceLock::new();

fn problem(message: &str) {
    if let Some(log) = RULE_FAILURE_LOGGER.get() {
        log(message);
    } else {
        eprintln!("[web] {message}");
    }
}

struct Guard {
    opening: Cell<Opening>,
    rules_installed: Cell<bool>,
    loading: Cell<Loading>,
}

impl Guard {
    fn goes(&self, uri: &str, main: bool) -> bool {
        self.rules_installed.get() && navigation_allowed(uri, main, &self.opening)
    }

    fn watch(self: &Rc<Self>, view: &WebView) {
        let guard = self.clone();
        view.connect_decide_policy(move |_, decision, kind| {
            let allow = match kind {
                PolicyDecisionType::NavigationAction => decision
                    .downcast_ref::<NavigationPolicyDecision>()
                    .and_then(NavigationPolicyDecision::navigation_action)
                    .as_mut()
                    .and_then(|action| action.request())
                    .and_then(|request| request.uri())
                    // The action doesn't identify the target frame. Main-frame load events
                    // and the response policy enforce the top-level restrictions.
                    .is_some_and(|uri| guard.goes(&uri, false)),
                PolicyDecisionType::Response => {
                    decision.downcast_ref::<ResponsePolicyDecision>().is_some_and(|response| {
                        response
                            .request()
                            .and_then(|request| request.uri())
                            .is_some_and(|uri| guard.goes(&uri, response.is_main_frame_main_resource()))
                            && response.is_mime_type_supported()
                    })
                }
                _ => false,
            };
            if !allow {
                decision.ignore();
            }
            // Keep the default policy for allowed responses. A download it starts is cancelled.
            !allow
        });
        view.connect_create(|_, _| None);
        view.connect_permission_request(|_, request| {
            request.deny();
            true
        });
        // Returning true without retaining the dialog dismisses it with its default answer.
        view.connect_script_dialog(|_, _| true);
        view.connect_authenticate(|_, request| {
            request.cancel();
            true
        });

        let guard = self.clone();
        view.connect_load_changed(move |view, event| {
            // These events describe the main frame. In particular a provisional redirect
            // can lose local privileges before the response or its document arrives.
            match event {
                LoadEvent::Started => guard.loading.set(Loading::Loading),
                LoadEvent::Finished if guard.loading.get() == Loading::Loading => guard.loading.set(Loading::Loaded),
                _ => {}
            }
            if matches!(event, LoadEvent::Started | LoadEvent::Redirected | LoadEvent::Committed)
                && view.uri().is_some_and(|uri| !guard.goes(&uri, true))
            {
                guard.loading.set(Loading::Failed);
                view.stop_loading();
            }
        });
        let guard = self.clone();
        view.connect_load_failed(move |_, _, _, _| {
            guard.loading.set(Loading::Failed);
            true
        });
        let guard = self.clone();
        view.connect_web_process_terminated(move |view, _| {
            if guard.rules_installed.get() {
                guard.loading.set(Loading::Loading);
                view.reload();
            }
        });
    }
}

struct PendingLoad {
    view: glib::WeakRef<WebView>,
    guard: Weak<Guard>,
    manager: UserContentManager,
    cancel: Cancellable,
    uri: String,
}

impl PendingLoad {
    fn complete(self, filter: Option<&UserContentFilter>) {
        if self.cancel.is_cancelled() {
            return;
        }
        let (Some(view), Some(guard)) = (self.view.upgrade(), self.guard.upgrade()) else { return };
        let Some(filter) = filter else {
            guard.loading.set(Loading::Failed);
            return;
        };
        self.manager.add_filter(filter);
        guard.rules_installed.set(true);
        view.load_uri(&self.uri);
    }
}

const RULE_RETRY_DELAY: Duration = Duration::from_secs(60);

enum Rules {
    Unstarted { retry_at: Option<Instant> },
    Compiling(Vec<PendingLoad>),
    Ready { filter: UserContentFilter, _directory: tempfile::TempDir },
}

thread_local! {
    static RULES: RefCell<Rules> = const { RefCell::new(Rules::Unstarted { retry_at: None }) };
}

fn load_with_rules(load: PendingLoad) {
    let compile = RULES.with(|cache| {
        let mut state = cache.borrow_mut();
        match &mut *state {
            Rules::Unstarted { retry_at } if retry_at.is_none_or(|at| Instant::now() >= at) => {
                *state = Rules::Compiling(vec![load]);
                true
            }
            Rules::Compiling(waiting) => {
                waiting.push(load);
                false
            }
            Rules::Ready { filter, .. } => {
                let filter = filter.clone();
                drop(state);
                load.complete(Some(&filter));
                false
            }
            Rules::Unstarted { .. } => {
                drop(state);
                load.complete(None);
                false
            }
        }
    });
    if !compile {
        return;
    }
    let directory = match tempfile::tempdir() {
        Ok(directory) => directory,
        Err(error) => return rules_compiled(Err(error.to_string())),
    };
    let Some(path) = directory.path().to_str() else {
        return rules_compiled(Err("The content filter store path isn't UTF-8.".to_owned()));
    };
    let store = UserContentFilterStore::new(path);
    let source = glib::Bytes::from_owned(local_rule_json().into_bytes());
    store.save("SoftPresenterBlockLocalAddresses", &source, None::<&Cancellable>, move |result| {
        rules_compiled(result.map(|filter| (filter, directory)).map_err(|error| error.to_string()));
    });
}

fn rules_compiled(result: Result<(UserContentFilter, tempfile::TempDir), String>) {
    let filter = result.as_ref().ok().map(|(filter, _)| filter.clone());
    let next = match result {
        Ok((filter, directory)) => Rules::Ready { filter, _directory: directory },
        Err(reason) => {
            problem(&format!("Web pages could not load because WebKitGTK's local address rules failed: {reason}"));
            Rules::Unstarted { retry_at: Some(Instant::now() + RULE_RETRY_DELAY) }
        }
    };
    if let Rules::Compiling(waiting) = RULES.with(|cache| cache.replace(next)) {
        for load in waiting {
            load.complete(filter.as_ref());
        }
    }
}

fn check_sandbox() -> Result<(), String> {
    static SANDBOX: OnceLock<Result<(), String>> = OnceLock::new();
    SANDBOX
        .get_or_init(|| {
            // WebKit launches bubblewrap by its installed path. Some kernels and containers
            // refuse the namespaces it needs. Detect this before starting a web process.
            let output = std::process::Command::new("/usr/bin/bwrap")
                .args([
                    "--unshare-pid",
                    "--unshare-uts",
                    "--unshare-ipc",
                    "--unshare-net",
                    "--ro-bind",
                    "/",
                    "/",
                    "--",
                    "/usr/bin/true",
                ])
                .output();
            let reason = match output {
                Ok(output) if output.status.success() => return Ok(()),
                Ok(output) if !output.stderr.is_empty() => String::from_utf8_lossy(&output.stderr).trim().to_owned(),
                Ok(output) => output.status.to_string(),
                Err(error) => error.to_string(),
            };
            Err(format!("WebKitGTK couldn't start its web process sandbox: {reason}"))
        })
        .clone()
}

pub(super) struct Page {
    window: ::gtk::OffscreenWindow,
    view: WebView,
    guard: Rc<Guard>,
    frames: WebFrames,
    asked: Rc<Cell<Option<Instant>>>,
    cancel: Cancellable,
    size: (u32, u32),
}

impl Page {
    pub fn open(address: &str, width: u32, height: u32, frames: WebFrames) -> Result<Self, String> {
        let url =
            url::Url::parse(address).map_err(|_| format!("The web address for {} couldn't be read.", host(address)))?;
        ::gtk::init().map_err(|error| format!("WebKitGTK couldn't start: {error}"))?;
        check_sandbox()?;

        let context = WebContext::new_ephemeral();
        context.set_sandbox_enabled(true);
        context.connect_download_started(|_, download| download.cancel());

        let settings = Settings::new();
        settings.set_javascript_can_open_windows_automatically(false);
        settings.set_media_playback_requires_user_gesture(false);
        // The offscreen window has no native surface for accelerated compositing.
        settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
        let manager = UserContentManager::new();
        let view = WebView::builder().web_context(&context).user_content_manager(&manager).settings(&settings).build();
        view.set_background_color(&RGBA::new(0.0, 0.0, 0.0, 0.0));
        let opening = Opening::confirmed(address, url.host_str().unwrap_or_default());
        let guard = Rc::new(Guard {
            opening: Cell::new(opening),
            rules_installed: Cell::new(false),
            loading: Cell::new(Loading::Loading),
        });
        guard.watch(&view);

        let window = ::gtk::OffscreenWindow::new();
        window.set_default_size(width as i32, height as i32);
        window.add(&view);
        window.show_all();
        let cancel = Cancellable::new();
        load_with_rules(PendingLoad {
            view: view.downgrade(),
            guard: Rc::downgrade(&guard),
            manager,
            cancel: cancel.clone(),
            uri: url.into(),
        });

        Ok(Self { window, view, guard, frames, asked: Rc::new(Cell::new(None)), cancel, size: (width, height) })
    }

    pub fn set_shown(&self, shown: bool) {
        self.view.set_visible(shown);
    }

    pub fn mute(&self) {
        self.view.set_is_muted(true);
    }

    pub fn loading(&self) -> Loading {
        self.guard.loading.get()
    }

    pub fn capture(&self) {
        if self.loading() != Loading::Loaded || self.asked.get().is_some_and(|at| at.elapsed() < GIVE_UP) {
            return;
        }
        let now = Instant::now();
        self.asked.set(Some(now));
        let (asked, frames, (width, height)) = (self.asked.clone(), self.frames.clone(), self.size);
        self.view.snapshot(
            SnapshotRegion::Visible,
            SnapshotOptions::TRANSPARENT_BACKGROUND,
            Some(&self.cancel),
            move |result| {
                if asked.get() != Some(now) {
                    return;
                }
                asked.set(None);
                if let Some(frame) = result.ok().and_then(|surface| snapshot_frame(surface, width, height)) {
                    frames.put(frame);
                }
            },
        );
    }

    pub fn ask(&self, script: &str, reply: impl FnOnce(Option<String>) + 'static) {
        if !self.guard.rules_installed.get() {
            reply(None);
            return;
        }
        self.view.evaluate_javascript(script, None, None, Some(&self.cancel), move |result| {
            reply(result.ok().filter(|value| value.is_string()).map(|value| value.to_str().to_string()));
        });
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.view.stop_loading();
        // SAFETY: this main-thread window belongs to Page. No callback retains it, and Page
        // does not use it or its child after destroying it.
        unsafe { self.window.destroy() };
    }
}

fn snapshot_frame(surface: Surface, width: u32, height: u32) -> Option<Frame> {
    let mut image = ImageSurface::try_from(surface).ok()?;
    if image.format() != Format::ARgb32 || image.width() != width as i32 || image.height() != height as i32 {
        let scaled = ImageSurface::create(Format::ARgb32, width as i32, height as i32).ok()?;
        {
            let (scale_x, scale_y) = image.device_scale();
            let paint = Context::new(&scaled).ok()?;
            paint.scale(
                f64::from(width) * scale_x / f64::from(image.width()),
                f64::from(height) * scale_y / f64::from(image.height()),
            );
            paint.set_source_surface(&image, 0.0, 0.0).ok()?;
            paint.paint().ok()?;
        }
        image = scaled;
    }
    let mut frame = None;
    image.with_data(|bytes| frame = Some(cairo_frame(bytes, width, height, image.stride() as usize))).ok()?;
    frame
}

// Twice per 60 Hz GTK frame while a view is shown, and ten times a second while all views
// are resting. The app's WEB_*_EVERY clocks still decide when to ask for pictures.
const SHOWN_EVERY: Duration = Duration::from_millis(8);
const RESTING_EVERY: Duration = Duration::from_millis(100);
const PUMP_BUDGET: Duration = Duration::from_millis(2);

#[derive(Default)]
struct Pump {
    last: Option<Instant>,
    last_active: Option<Instant>,
    report_at: Option<Instant>,
    polls: u32,
    dispatches: u32,
    spent: Duration,
}

fn dispatch() -> u32 {
    let context = MainContext::default();
    let start = Instant::now();
    let mut dispatched = 0;
    while start.elapsed() < PUMP_BUDGET && context.iteration(false) {
        dispatched += 1;
    }
    dispatched
}

pub fn poll_gtk(active: bool, shown: bool, trace: Option<fn(&str)>) -> Option<Instant> {
    thread_local! { static PUMP: RefCell<Pump> = RefCell::new(Pump::default()); }
    PUMP.with(|pump| {
        let mut pump = pump.borrow_mut();
        let now = Instant::now();
        if active {
            pump.last_active = Some(now);
        } else if pump.last_active.is_none_or(|at| now.duration_since(at) >= Duration::from_secs(1)) {
            // Give cancellations and window teardown a few passes after the last page closes.
            *pump = Pump::default();
            return None;
        }
        let every = if shown { SHOWN_EVERY } else { RESTING_EVERY };
        if let Some(next) = pump.last.map(|last| last + every).filter(|next| *next > now) {
            return Some(next);
        }
        pump.last = Some(now);
        let dispatches = dispatch();
        if let Some(log) = trace {
            pump.polls += 1;
            pump.dispatches += dispatches;
            pump.spent += now.elapsed();
            if now >= *pump.report_at.get_or_insert(now + Duration::from_secs(1)) {
                log(&format!(
                    "GTK main loop: {} polls, {} dispatches, {:.2} ms total in the last second",
                    pump.polls,
                    pump.dispatches,
                    pump.spent.as_secs_f64() * 1000.0,
                ));
                pump.report_at = Some(now + Duration::from_secs(1));
                pump.polls = 0;
                pump.dispatches = 0;
                pump.spent = Duration::ZERO;
            }
        }
        Some(now + every)
    })
}

pub(super) fn pump(seconds: f64) {
    let Ok(duration) = Duration::try_from_secs_f64(seconds) else { return };
    let start = Instant::now();
    loop {
        dispatch();
        let left = duration.saturating_sub(start.elapsed());
        if left.is_zero() {
            break;
        }
        std::thread::sleep(left.min(SHOWN_EVERY));
    }
}
