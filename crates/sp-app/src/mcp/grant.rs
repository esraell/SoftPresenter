//! Full control for agents: the parts that decide, as plain code, held by Settings › AI
//! assistants (`pane`) and asked by `App::mcp_control` for every request from an assistant.
//! Settings › AI assistants has a fourth choice, Full control, beside Off, Prepare and Prepare and
//! run the screens; an agent that holds it may use every command but those on the never-list
//! below, with the operator able to see, hold, limit and take back what it does.
//!
//! - [`Grants`]: the assistants' sessions, and who holds Full control. Each `sp mcp` says hello
//!   once (`agent hello NAME`) and is given a random token, which it sends with every request
//!   after (`mcp.session`): the session it names is who sent the request, for the log, the
//!   history (`By::Assistant`) and the window's notices, never what a request says of itself.
//!   While Full control is the choice, a request needs a session's token to hold it; a token that
//!   names no session (run out, ended by Stop assistants, made by an app since quit) is refused,
//!   and `sp mcp` says hello again. A device paired as an agent would hold it by its id (pairing
//!   isn't built: `remote pair --agent` says so). Every session expires, each can be revoked,
//!   Stop assistants revokes them all, and none outlives the app (no session or token is saved).
//!   The choice of Full control itself is kept for the next start (`ai-assistants.json`, written
//!   by the window's question alone, `pane`), and said in the notices as the app starts.
//! - [`never_for_agents`]: the commands no agent may send, at any level of access.
//! - [`LiveRate`]: at most 5 commands that change what is on the screens in any second, per agent.
//! - [`Hold`]: the operator's switch that refuses those commands from every agent.
//! - [`AuditRecord`]: one line of `agent-actions.jsonl` for each request an agent sends, with its
//!   secrets left out.
//!
//! What the token is, and isn't: any program running as the computer's user can reach the
//! control socket without one (`policy`'s module docs), and can say a hello of its own, under any
//! name, so the token is not a wall against such a program. It says which session sent a request
//! (for the log, undo and revoking), so one program can't send requests as another's session, and
//! a program that never said hello holds nothing. Each new session under Full control is named in
//! the window's notices, a second one under a name already there too. The plan's question for
//! each session (Allow / Deny in the window) isn't built: choosing Full control gives it to every
//! session, as the card says.
//!
//! **How it is wired:**
//! - The Full control choice is set only in the window (`pane`); choosing it calls
//!   [`Grants::set_offered`] with `true`, and choosing anything else, Revoke and Stop assistants
//!   with `false`. Either way every session ends: a token never outlives the level it was made at.
//! - The hello comes only from `sp mcp`'s own greeting (its tool is `hello`; no tool an assistant
//!   calls is), and is answered with the token, in the reply's data, to that process alone.
//! - `mcp_control` takes who sent a request from [`Grants::session`] alone; while Full control is
//!   the choice it asks [`Grants::admit`] right before carrying a request out, with `live` from
//!   `App::changes_whats_up` (the catalog's `Live`, `Remove` and `Setup` rows, and an edit or a
//!   setting that may change what people see now: `Spec::seen`), and writes an [`AuditRecord`] for
//!   every request, refused or not. Hold refuses those at every level; the rate is asked under
//!   Full control, where no yes paces it.
//! - [`never_for_agents`] is asked for every assistant tier, whatever else lets a request
//!   through; quitting ends every session and grant, as none is saved (the choice is: `pane`).
//! - Not decided by words, so for the handlers: no `ctl_*` handler calls the NDI or FFmpeg
//!   download code (`ndi_download`, `ffmpeg_fetch`) today, by a search of the calls, not traced
//!   further; and files stay closed to agents (`outside_call`) but for the one folder chosen at
//!   the computer.
//! - What would act after the grant has ended is the computer's: when a macro runs by itself
//!   (`macro startup`, [`Never::Unattended`]), and, decided by the macro's state, so in the
//!   handler (`App::ctl_macro_make`), any change to the steps of a macro that runs when
//!   SoftPresenter opens. Every session ends at quit (Full control may still be the choice at the
//!   next start, with no session holding it yet), so a step an agent left there would run at the
//!   next start with no grant held, no Hold and no rate. A macro's steps are a fixed set
//!   today, none of them on the list; once a step can carry a command or reach outside
//!   (automation's triggers and steps), the list is asked for each step an agent saves.
//! - `Caller::Device` is made only from a device Remote Control signed in, never from words in a
//!   request; until `Reply` gains its `code`, [`Refusal::reply`] puts it in `data.code`.
//!
//! Open for the owner (allowed here, not on the never-list as written): `slide web URL` (a web
//! page's scripts on the screens, refused to remote pages), `notices clear|seen` (they could
//! clear the notices that show what an agent did), and `menu Import|SetUp` (they open the
//! computer's own windows). `screen set … output=ndi:NAME` (a screen sent to anyone on the
//! network) is set at the computer only: the catalog refuses it to every page and agent.

use std::time::{Duration, Instant};

use crate::control::Reply;

/// The longest any grant lasts: a paired agent device's default, and the most for an assistant's
/// session too.
pub const LONGEST_GRANT: Duration = Duration::from_secs(12 * 60 * 60);

/// The most sessions and grants held at once. Nothing says when an `sp mcp` has gone (it reaches
/// the app a request at a time), so a new session takes the place of the one used longest ago;
/// that one's next request is refused, and its `sp mcp` says hello again. Devices are never put
/// out for a session: with no session to give way, a new one is refused.
pub const MOST_GRANTS: usize = 16;

/// Changes to the screens an agent may make in any one second.
pub const LIVE_PER_SECOND: usize = 5;

/// The replies' codes for what this module refuses: `refused_here`, `refused_assistant`, `held`
/// and `rate_limited`, from the one table of codes.
pub use crate::commands::codes::Code;

/// Why a request from an agent is refused: its code, words for the agent (English, as the
/// policy's are: an assistant reads them), and how long to wait when waiting helps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: Code,
    pub text: String,
    pub retry_after_ms: Option<u64>,
}

impl Refusal {
    fn new(code: Code, text: impl Into<String>) -> Refusal {
        Refusal { code, text: text.into(), retry_after_ms: None }
    }

    /// The refusal as the control socket's reply: not done, its words, its code, and how long
    /// to wait when waiting helps.
    pub fn reply(&self) -> Reply {
        let mut reply = Reply::refused(self.code, self.text.clone());
        reply.retry_after_ms = self.retry_after_ms.map(|wait| u32::try_from(wait).unwrap_or(u32::MAX));
        reply
    }
}

// ---------------------------------------------------------------------------------------------
// The never-list

/// Why a command is never an agent's, whatever it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Never {
    /// A key, password or sign-in given or read, or the computer's clipboard read.
    Secret,
    /// Who can connect: Remote Control, pairing, devices showing their screens.
    WhoConnects,
    /// Agents' own access: granting it, lifting Hold, answering the window's questions.
    Grant,
    /// Other programs' settings, or the computer's own setup.
    OtherPrograms,
    /// Software from the internet: updates, NDI and FFmpeg.
    FromInternet,
    /// Whether this computer sends anonymous reports.
    Reports,
    /// Quitting the app, or taking the keyboard for its window.
    TheApp,
    /// A new place data goes to, or comes from: an output target, a live-value source.
    Egress,
    /// The studio's gear set up at the computer: connecting the sound desk or the video
    /// switcher, the limits on what may be sent to them, and a Stream Deck key's picture file.
    Studio,
    /// A rule that opens a microphone when a camera goes on air, on the sound desk or in the
    /// switcher's own mixer: nobody presses anything when it acts (the owner, 24 Dec 2026).
    OpensMic,
    /// What SoftPresenter does by itself later, when no agent's grant may be held: a macro run
    /// when it opens. Every session ends at quit, so what an agent left there would act with
    /// nobody's grant, and no Hold or rate to stop it.
    Unattended,
    /// Any other shape the catalog keeps at the computer alone (reach `Computer`): a file or a
    /// folder on it, NDI's state, an outside address.
    AtComputer,
}

impl Never {
    /// A short word for the log, each part its own (the tests hold them apart); the log says
    /// `refused_here` with the words for now.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn word(self) -> &'static str {
        match self {
            Never::Secret => "secret",
            Never::WhoConnects => "who_connects",
            Never::Grant => "agent_access",
            Never::OtherPrograms => "other_programs",
            Never::FromInternet => "from_internet",
            Never::Reports => "reports",
            Never::TheApp => "the_app",
            Never::Egress => "egress",
            Never::Studio => "studio_setup",
            Never::OpensMic => "opens_a_mic",
            Never::Unattended => "unattended",
            Never::AtComputer => "at_computer",
        }
    }

    fn text(self) -> &'static str {
        match self {
            Never::Secret => {
                "Keys, passwords, sign-ins and the computer's clipboard stay at the computer: no agent can give or read them in SoftPresenter."
            }
            Never::WhoConnects => {
                "Who can connect to SoftPresenter (Remote Control, pairing, devices showing their screens) is decided at the computer, not by an agent."
            }
            Never::Grant => {
                "What agents may do is decided in SoftPresenter's window: no agent can grant access, lift Hold or answer the window's questions."
            }
            Never::OtherPrograms => {
                "Other programs' settings, and the computer's own setup, are changed at the computer, not by an agent."
            }
            Never::FromInternet => {
                "Software from the internet is installed or updated at the computer, not by an agent."
            }
            Never::Reports => {
                "Whether this computer sends anonymous reports is its owner's choice, made at the computer, not by an agent."
            }
            Never::TheApp => "Quitting SoftPresenter, or bringing its window to the front, is done at the computer.",
            Never::Egress => {
                "A new place for SoftPresenter to send data to, or to fetch or take data from, is added at the computer, not by an agent."
            }
            Never::Studio => {
                "The studio's gear is set up at the computer, not by an agent: connecting or disconnecting the sound desk or the video switcher, what may be sent to them, the highest level sent to the desk, rules that act by themselves, the desk's soft keys and scenes (they may change its main output), and the pictures on a Stream Deck's keys."
            }
            Never::OpensMic => OPENS_A_MIC,
            Never::Unattended => {
                "What SoftPresenter does by itself when it opens is set at the computer, not by an agent: it would act after the agent's full control has ended."
            }
            Never::AtComputer => {
                "That is done at the computer, not by an agent: it opens files or folders on it, or reaches what only the computer may."
            }
        }
    }
}

/// Why no agent sets, or changes, what opens a microphone when a camera goes on air.
pub const OPENS_A_MIC: &str = "A person decides at the computer which camera opens a microphone, never an AI assistant, even with full control. The rules a person has set keep working.";

/// The refusal for a command no agent may send, at any level of access; `None` for any other.
pub fn never_for_agents(args: &[String]) -> Option<Refusal> {
    never_kind(args).map(|never| Refusal::new(Code::RefusedHere, never.text()))
}

/// Which part of the never-list a command is on, if any.
///
/// The words are read as the handlers read them, and wider: each handler lowercases the first
/// two words, and here they are trimmed too. Where a whole command concerns what is never an
/// agent's (`remote`, `mirror`, `reports`, `agents`, `source`, `output`), only the shapes listed
/// as open are let by, so a sub-command added later stays refused until it is looked at. Of the
/// studio's commands (`mixer`, `atem`, `room`, `deck`), the shapes the catalog keeps at the
/// computer are refused (a test holds the two together). Any other shape the catalog keeps at the
/// computer alone (reach `Computer`) is too.
pub fn never_kind(args: &[String]) -> Option<Never> {
    named_never(args).or_else(|| {
        crate::commands::resolve::resolve(args)
            .filter(|parsed| parsed.spec.reach == crate::commands::catalog::Reach::Computer)
            .map(|_| Never::AtComputer)
    })
}

/// The never-list's own shapes, by their words.
fn named_never(args: &[String]) -> Option<Never> {
    let word = |at: usize| args.get(at).map(|w| w.trim().to_lowercase()).unwrap_or_default();
    let (first, second) = (word(0), word(1));
    let count = args.len();
    // The command alone, or with one of these words after it, and nothing more.
    let alone_or = |open: &[&str]| count == 1 || (count == 2 && open.contains(&second.as_str()));
    // A name after the sub-command: one word that isn't an option (`source test --json {…}`
    // fetches whatever address the JSON gives).
    let named = count == 3 && !word(2).is_empty() && !word(2).starts_with('-');
    let refused = |open: bool, never: Never| (!open).then_some(never);
    match first.as_str() {
        "remote" => refused(alone_or(&["status"]), Never::WhoConnects),
        "mirror" => refused(alone_or(&["status", "stop"]), Never::WhoConnects),
        "reports" => refused(alone_or(&["show"]), Never::Reports),
        "mcp" => Some(Never::OtherPrograms),
        "update" => Some(Never::FromInternet),
        "front" => Some(Never::TheApp),
        "voxlive" | "timelychurch" if second == "connect" => Some(Never::Secret),
        // `retry` reads a key or sign-in kept on this computer again (the computer may ask).
        "voxlive" if second == "retry" => Some(Never::Secret),
        // `canva import` takes over another program's sign-in on this computer.
        "canva" if matches!(second.as_str(), "connect" | "import" | "retry") => Some(Never::Secret),
        // No such command today; one that downloads either runtime would be this.
        "ndi" | "ffmpeg" if matches!(second.as_str(), "install" | "download" | "fetch" | "get" | "update") => {
            Some(Never::FromInternet)
        }
        "menu" if count > 1 => menu_never(&args[1..].join(" ")),
        // The window's questions: an agent's grant, a confirmation, a device showing its screen,
        // anonymous reports. Each is answered at the computer.
        "notices" if second == "answer" => Some(Never::Grant),
        "settings" if second == "set" => {
            args.get(2..).unwrap_or_default().iter().map(String::as_str).find_map(setting_never)
        }
        // Agents' own commands: the log, undo by session and Hold off are never an agent's. The
        // rest of `agents` is the computer's by the catalog (reach `Computer`), so no tier opens
        // it either; `agent hello` is taken only from `sp mcp`'s own greeting (`App::mcp_control`).
        "agents" | "agent" => refused(
            alone_or(&["status", "stop"])
                || (count == 3 && second == "hold" && word(2) == "on")
                || (first == "agent" && second == "hello"),
            Never::Grant,
        ),
        // Live values' sources: added and changed at the computer; `test` with an address or
        // JSON fetches whatever it names.
        "source" | "sources" => refused(
            alone_or(&["list"])
                || (named && matches!(second.as_str(), "pause" | "resume" | "remove" | "delete" | "test")),
            Never::Egress,
        ),
        // Data going out (OSC, webhooks, files): a target is added or changed at the computer.
        "output" | "outputs" => refused(
            alone_or(&["list"]) || (named && matches!(second.as_str(), "pause" | "resume" | "remove" | "test")),
            Never::Egress,
        ),
        // The sound desk and the video switcher: whether this computer is connected to one, on or
        // off (a person's choice at it), and what may be sent to it
        // (each kind is off until allowed at the computer, so that nothing sent from elsewhere can
        // widen it: the desk's ceiling and its rules acting by themselves too). A soft key and a
        // scene do what is set at the desk, whatever those limits say. Reading them, and what the
        // limits let through, are left to the tier; `mixer ceiling` alone reads.
        "mixer"
            if matches!(second.as_str(), "connect" | "disconnect" | "allow" | "automation" | "softkey" | "scene")
                || (second == "ceiling" && count > 2) =>
        {
            Some(Never::Studio)
        }
        // Which camera opens which microphones: the desk's rule, and the switcher's own (an
        // input's sound that follows the video). Taking a camera out of the rule opens none. A
        // pair linked under a rule is refused by the handler, which knows the rule
        // (`commands::settings`).
        "mixer"
            if second == "follow"
                && crate::commands::resolve::resolve(args)
                    .is_some_and(|parsed| parsed.spec.id == "mixer.follow-set") =>
        {
            Some(Never::OpensMic)
        }
        "atem" if second == "audio" && args.last().is_some_and(|last| last.trim().eq_ignore_ascii_case("afv")) => {
            Some(Never::OpensMic)
        }
        "atem" if matches!(second.as_str(), "connect" | "on" | "off" | "disconnect" | "allow") => Some(Never::Studio),
        // This computer paired to drive a Room box's screens, with the code the box shows.
        "room" if second == "attach" => Some(Never::WhoConnects),
        // Whether a macro runs when SoftPresenter opens, on or off: it would run at the next
        // start, after every grant has ended. (A change to the steps of a macro that already
        // runs then is refused by the handler, which knows the macro: `App::ctl_macro_make`.)
        "macro" if second == "startup" => Some(Never::Unattended),
        // A Stream Deck key's picture is a file on the computer, wherever in the words it is named
        // (`deck set` reads the options anywhere after the key).
        "deck" if second == "set" && args.iter().any(|word| word.trim().to_lowercase().starts_with("--picture")) => {
            Some(Never::Studio)
        }
        _ => None,
    }
}

/// A menu item that is a never-list command by another way, found as `sp menu` finds it (by its
/// id or the words on it, in any case).
fn menu_never(typed: &str) -> Option<Never> {
    use crate::menubar::Action as A;
    [typed, typed.trim()].into_iter().filter_map(crate::menubar::chosen).find_map(|action| match action {
        A::Quit => Some(Never::TheApp),
        A::CheckForUpdates => Some(Never::FromInternet),
        // Writes the `sp` command into the computer's own folders.
        A::InstallCommandLine => Some(Never::OtherPrograms),
        // Puts the computer's clipboard, which may hold a password, into words an agent reads.
        A::Paste | A::PasteMatchStyle => Some(Never::Secret),
        _ => None,
    })
}

/// A setting no agent may change. None of these exists today: Full control is chosen only in the
/// window, and a key for it, or for who connects, added later is refused here first.
fn setting_never(kept: &str) -> Option<Never> {
    let key = kept.split('=').next().unwrap_or_default().trim().to_lowercase();
    let has = |part: &str| key.contains(part);
    if has("assistant") || has("agent") || has("mcp") || has("full_control") || key.starts_with("ai") {
        Some(Never::Grant)
    } else if has("remote") || has("mirror") || has("pair") || has("password") {
        Some(Never::WhoConnects)
    } else if has("report") {
        Some(Never::Reports)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------------------------
// Grants

/// What kind of agent holds a grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WhoKind {
    /// An assistant's `sp mcp` session on this computer.
    Assistant,
    /// A program on the network, paired as an agent (not built yet: `remote pair --agent`).
    #[cfg_attr(not(test), allow(dead_code))]
    Device,
}

/// Who sent a request, as the log, undo and the Settings card name it: never the token.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Who {
    pub kind: WhoKind,
    /// The session's id (16 hex digits, random, made here), or the device's id.
    pub id: String,
    /// The name the agent gave, cleaned for showing.
    pub client: String,
}

/// An assistant session's token: sent to its `sp mcp` process once, and kept here only as its
/// hash. Its `Debug` never shows it, and it can't be saved.
pub struct Token(String);

impl Token {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(…)")
    }
}

/// How a request says who sent it.
#[derive(Clone, Copy, Debug)]
pub enum Caller<'a> {
    /// An assistant session's token, as its `sp mcp` sent it.
    Session(&'a str),
    /// A device Remote Control signed in, by its id. Nothing makes one yet: pairing a device as
    /// an agent isn't built.
    #[cfg_attr(not(test), allow(dead_code))]
    Device(&'a str),
}

#[derive(Debug)]
enum Key {
    /// The SHA-256 of the session's token (hex), as Remote Control keeps a device's.
    Session(String),
    #[cfg_attr(not(test), allow(dead_code))]
    Device(String),
}

#[derive(Debug)]
struct Grant {
    key: Key,
    who: Who,
    until: Instant,
    /// When it was last asked for: the session used longest ago gives way to a new one.
    used: Instant,
    live: LiveRate,
}

/// The assistants' sessions, and who holds Full control now. Kept in memory only: quitting ends
/// every one (whether Full control is the choice is kept for the next start by `pane`, which
/// sets [`Grants::set_offered`] again as the app starts).
#[derive(Debug, Default)]
pub struct Grants {
    /// Full control is the choice in Settings › AI assistants.
    offered: bool,
    held: Vec<Grant>,
}

/// A grant shown in the Settings card and the top bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    pub who: Who,
    pub left: Duration,
}

impl Grants {
    /// Whether Full control is the choice in Settings › AI assistants. Choosing it, or anything
    /// else, ends every session and grant at once: each `sp mcp` says hello again for a new
    /// token, so a token made at one level is never good at another (one made before Full
    /// control was chosen never holds it; the window names each session that does).
    pub fn set_offered(&mut self, offered: bool) {
        self.offered = offered;
        self.held.clear();
    }

    /// Whether Full control is the choice now.
    pub fn offered(&self) -> bool {
        self.offered
    }

    /// A session for an assistant's `sp mcp`, at its hello, for `lasts` (at most
    /// [`LONGEST_GRANT`]): its token, which goes to that process alone, and who it is. Made at any
    /// level the switches let assistants in at (the caller asks them); it holds Full control
    /// while Full control is the choice, and only names the sender otherwise. With
    /// [`MOST_GRANTS`] held, the session used longest ago gives way.
    pub fn grant_session(&mut self, client: &str, lasts: Duration, now: Instant) -> Result<(Token, Who), Refusal> {
        self.forget_expired(now);
        if self.held.len() >= MOST_GRANTS {
            let oldest = self
                .held
                .iter()
                .enumerate()
                .filter(|(_, grant)| matches!(grant.key, Key::Session(_)))
                .min_by_key(|(_, grant)| grant.used)
                .map(|(at, _)| at);
            match oldest {
                Some(at) => {
                    self.held.remove(at);
                }
                None => return Err(too_many()),
            }
        }
        let unanswered =
            || Refusal::new(Code::RefusedAssistant, "Nothing was granted: the system's random source didn't answer.");
        let token = crate::remote::auth::random_word(32).map_err(|_| unanswered())?;
        let mut id = [0u8; 8];
        aws_lc_rs::rand::SecureRandom::fill(&aws_lc_rs::rand::SystemRandom::new(), &mut id)
            .map_err(|_| unanswered())?;
        let who =
            Who { kind: WhoKind::Assistant, id: crate::remote::auth::hex(&id), client: super::shown_tool(client) };
        let key = Key::Session(crate::remote::auth::token_hash(&token));
        self.held.push(Grant {
            key,
            who: who.clone(),
            until: now + lasts.min(LONGEST_GRANT),
            used: now,
            live: LiveRate::default(),
        });
        Ok((Token(token), who))
    }

    /// Gives a device paired as an agent Full control for `lasts` (at most [`LONGEST_GRANT`]),
    /// by the id Remote Control signs it in with. Granting it again starts its time again.
    /// Nothing calls it yet: pairing a device as an agent isn't built (`remote pair --agent`).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn grant_device(&mut self, device: &str, name: &str, lasts: Duration, now: Instant) -> Result<Who, Refusal> {
        self.held.retain(|grant| !matches!(&grant.key, Key::Device(id) if id == device));
        if !self.offered {
            return Err(Refusal::new(
                Code::RefusedAssistant,
                "Full control isn't chosen in SoftPresenter's Settings › AI assistants; nothing was granted.",
            ));
        }
        self.forget_expired(now);
        if self.held.len() >= MOST_GRANTS {
            return Err(too_many());
        }
        let who = Who { kind: WhoKind::Device, id: device.to_owned(), client: super::shown_tool(name) };
        let key = Key::Device(device.to_owned());
        self.held.push(Grant {
            key,
            who: who.clone(),
            until: now + lasts.min(LONGEST_GRANT),
            used: now,
            live: LiveRate::default(),
        });
        Ok(who)
    }

    fn forget_expired(&mut self, now: Instant) {
        self.held.retain(|grant| now < grant.until);
    }

    /// The grant a caller holds: a session whatever the level, a device only while Full control
    /// is the choice (it holds nothing else).
    fn find(&mut self, caller: Caller<'_>, now: Instant) -> Option<&mut Grant> {
        self.forget_expired(now);
        let offered = self.offered;
        let hash = match caller {
            Caller::Session(token) => Some(crate::remote::auth::token_hash(token)),
            Caller::Device(_) => None,
        };
        let grant = self.held.iter_mut().find(|grant| match (&grant.key, caller, &hash) {
            (Key::Session(kept), Caller::Session(_), Some(hash)) => kept == hash,
            (Key::Device(kept), Caller::Device(id), _) => offered && kept == id,
            _ => false,
        })?;
        grant.used = now;
        Some(grant)
    }

    /// The session a token names, at any level: who sent the request. `None` for no token, or
    /// one that names no session (made up, run out, ended, or made by an app since quit).
    pub fn session(&mut self, token: Option<&str>, now: Instant) -> Option<Who> {
        let token = token.filter(|token| !token.is_empty())?;
        self.find(Caller::Session(token), now).map(|grant| grant.who.clone())
    }

    /// Who a caller is, while it holds Full control.
    #[cfg(test)]
    pub fn check(&mut self, caller: Caller<'_>, now: Instant) -> Result<Who, Refusal> {
        let offered = self.offered;
        self.find(caller, now).filter(|_| offered).map(|grant| grant.who.clone()).ok_or_else(no_grant)
    }

    /// Whether a request from an agent may go on under Full control, asked in this order: Full
    /// control is the choice and the caller holds a session or grant, the command isn't on the
    /// never-list, and, for a change to the screens (`live`), Hold is off and the agent's rate
    /// allows it. `count` is false for a request that only asks whether it would be allowed: it
    /// is told of Hold and the rate, but takes nothing from the rate. A request refused earlier
    /// never counts against the rate.
    pub fn admit(
        &mut self,
        caller: Caller<'_>,
        args: &[String],
        live: bool,
        count: bool,
        hold: &Hold,
        now: Instant,
    ) -> Result<Who, Refusal> {
        let offered = self.offered;
        let grant = self.find(caller, now).filter(|_| offered).ok_or_else(no_grant)?;
        if let Some(refusal) = never_for_agents(args) {
            return Err(refusal);
        }
        if live {
            if let Some(refusal) = hold.refusal() {
                return Err(refusal);
            }
            if count {
                grant.live.take(now)?;
            } else {
                grant.live.would_take(now)?;
            }
        }
        Ok(grant.who.clone())
    }

    /// Takes one session or grant back, by its id (as [`Who::id`] gives it): its next request is
    /// refused. Whether there was one.
    pub fn revoke(&mut self, id: &str) -> bool {
        let before = self.held.len();
        self.held.retain(|grant| grant.who.id != id);
        self.held.len() != before
    }

    /// Stop assistants: takes every session and grant back. How many there were.
    pub fn revoke_all(&mut self) -> usize {
        let count = self.held.len();
        self.held.clear();
        count
    }

    /// The app quits: every grant ends; Full control is the choice after the start only as the
    /// window's kept choice sets it again (`pane::View::load`), and each session says hello again.
    #[cfg(test)]
    pub fn end_at_quit(&mut self) {
        self.revoke_all();
        self.offered = false;
    }

    /// The sessions and grants held now, for `agents status` (and the Settings card, each with
    /// Revoke, once it lists them).
    pub fn holders(&mut self, now: Instant) -> Vec<Holder> {
        self.forget_expired(now);
        self.held.iter().map(|grant| Holder { who: grant.who.clone(), left: grant.until - now }).collect()
    }
}

fn too_many() -> Refusal {
    Refusal::new(
        Code::RefusedAssistant,
        "Too many agents hold full control already; revoke one in SoftPresenter's Settings › AI assistants first.",
    )
}

/// What a request is told while Full control is the choice and it names no session: the token
/// `sp mcp` was given at its hello is missing or no longer good. `sp mcp` reads the `session`
/// word in the reply's data and says hello again.
pub const NO_SESSION: &str = "This request names no session of SoftPresenter's: an assistant's sp mcp says hello first and sends the token it is given with each request. It may have run out, been ended by Stop assistants, or come from before SoftPresenter was last opened; nothing was done.";

/// The refusal of a request that names no session ([`NO_SESSION`]), with the word `sp mcp`
/// looks for to say hello again.
pub fn no_session() -> Reply {
    let mut reply = Reply::refused(Code::RefusedAssistant, NO_SESSION);
    reply.data = serde_json::json!({ "session": "needed" });
    reply
}

/// Whether a reply is [`no_session`]'s: the token sent is missing or no longer good.
pub fn says_no_session(reply: &Reply) -> bool {
    !reply.ok
        && reply.code.as_deref() == Some(Code::RefusedAssistant.word())
        && reply.data.get("session").and_then(serde_json::Value::as_str) == Some("needed")
}

fn no_grant() -> Refusal {
    Refusal::new(
        Code::RefusedAssistant,
        "This agent doesn't hold full control of SoftPresenter: it was never allowed, it was revoked, or its time ran out. The person at the computer can allow it again.",
    )
}

// ---------------------------------------------------------------------------------------------
// The rate of changes to the screens, and Hold

/// At most [`LIVE_PER_SECOND`] commands that change what is on the screens (`App::changes_whats_up`) in
/// any one second, by one agent: the times of the last few let through. A stuck loop can't step
/// or flash the screens faster than that.
#[derive(Debug, Default)]
pub struct LiveRate {
    recent: std::collections::VecDeque<Instant>,
}

impl LiveRate {
    /// Counts one change now, or refuses it, saying how long until one would be let through.
    pub fn take(&mut self, now: Instant) -> Result<(), Refusal> {
        self.would_take(now)?;
        self.recent.push_back(now);
        Ok(())
    }

    /// Whether one change now would be let through, counting nothing: the same refusal
    /// [`LiveRate::take`] would give.
    pub fn would_take(&mut self, now: Instant) -> Result<(), Refusal> {
        const SECOND: Duration = Duration::from_secs(1);
        while self.recent.front().is_some_and(|at| now.saturating_duration_since(*at) >= SECOND) {
            self.recent.pop_front();
        }
        if self.recent.len() >= LIVE_PER_SECOND {
            let oldest = self.recent.front().copied().unwrap_or(now);
            let wait = (oldest + SECOND).saturating_duration_since(now);
            let wait_ms = u64::try_from(wait.as_nanos().div_ceil(1_000_000)).unwrap_or(u64::MAX).max(1);
            return Err(Refusal {
                code: Code::RateLimited,
                text: format!(
                    "Too many changes to the screens from this agent: at most {LIVE_PER_SECOND} a second. Try again in {wait_ms} ms."
                ),
                retry_after_ms: Some(wait_ms),
            });
        }
        Ok(())
    }
}

/// Hold: while on, an agent changes nothing people see: every command from every agent that puts
/// something on the screens, moves on, takes something off or deletes something, sets up a screen,
/// or edits what is up (`App::changes_whats_up`), is refused, at every level. Reading goes on, and
/// so does editing what isn't up, so an agent can prepare during a service.
/// Turned on and off at the computer, by `sp agents hold on|off` (a key for it in the top
/// bar, and on a Stream Deck, are the design session's to draw); kept in memory, so off after a
/// quit.
#[derive(Debug, Default)]
pub struct Hold {
    since: Option<Instant>,
}

impl Hold {
    pub fn hold(&mut self, now: Instant) {
        self.since.get_or_insert(now);
    }

    pub fn release(&mut self) {
        self.since = None;
    }

    /// Since when Hold has been on, while it is.
    pub fn since(&self) -> Option<Instant> {
        self.since
    }

    /// The refusal of a change to the screens while Hold is on.
    pub fn refusal(&self) -> Option<Refusal> {
        self.since.map(|_| {
            Refusal::new(
                Code::Held,
                "AI assistants are on hold: they can't change anything people see, or delete anything, until the operator releases Hold. Reading goes on, and so does editing what isn't on the screens.",
            )
        })
    }
}

// ---------------------------------------------------------------------------------------------
// The audit log

/// The most characters of each of a command's words the audit log keeps, the most words, and the
/// most characters of a reply's words.
pub const WORD_MOST: usize = 200;
pub const WORDS_MOST: usize = 32;
pub const SUMMARY_MOST: usize = 200;

/// One line of `agent-actions.jsonl` in the data folder (`mcp::audit`): a request from an
/// agent that changed something or was refused. Local only: song titles and words may be in it,
/// so no report ever carries it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct AuditRecord {
    /// When, in milliseconds since 1970 (the clock `now` replies use).
    pub at: u64,
    pub who: Who,
    /// The tool that sent it, as the log shows a tool (`run_command:show_song` when
    /// `run_command` carried it out through that tool).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tool: String,
    /// The command's id in the catalog.
    pub cmd: String,
    /// The command's words, without secrets ([`AuditRecord::params_of`]).
    pub params: Vec<String>,
    pub dry_run: bool,
    /// The request's key, for a retry that mustn't repeat it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// `ok`, or the code it was refused or failed with.
    pub code: String,
    /// The person said yes to the question first (as the assistant's server says).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub asked: bool,
    /// Only asked whether it would be allowed: refused before anything was done.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub checked: bool,
    /// The reply's words, on one line and cut short ([`SUMMARY_MOST`]).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub summary: String,
    /// What it changed: ids and revisions (the reply's `data.changed`).
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    pub changed: serde_json::Value,
    /// The history's step, when it took one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undo: Option<u64>,
}

impl AuditRecord {
    pub fn new(at: u64, who: Who, cmd: &str, args: &[String], code: &str) -> AuditRecord {
        AuditRecord {
            at,
            who,
            tool: String::new(),
            cmd: cmd.to_owned(),
            params: AuditRecord::params_of(args),
            dry_run: false,
            key: None,
            code: code.to_owned(),
            asked: false,
            checked: false,
            summary: String::new(),
            changed: serde_json::Value::Null,
            undo: None,
        }
    }

    /// A command's words as the log keeps them. A never-list command keeps only its first two
    /// words: several carry a key, or an address and its headers (`source add`). Any other
    /// goes through `control::shown_args`, then the word after an option named for a secret, a
    /// password or a token (or the value of `--option=value`) is left out too. Then each word is
    /// cut to [`WORD_MOST`] characters, and the words to [`WORDS_MOST`] (a song's words can be
    /// long; the log says what was done, not all it held).
    pub fn params_of(args: &[String]) -> Vec<String> {
        let mut kept = AuditRecord::without_secrets(args);
        if kept.len() > WORDS_MOST {
            kept.truncate(WORDS_MOST);
            kept.push("…".to_owned());
        }
        for word in &mut kept {
            if word.chars().count() > WORD_MOST {
                *word = format!("{}…", word.chars().take(WORD_MOST).collect::<String>());
            }
        }
        kept
    }

    fn without_secrets(args: &[String]) -> Vec<String> {
        if never_kind(args).is_some() {
            let mut kept: Vec<String> = args.iter().take(2).cloned().collect();
            if args.len() > 2 {
                kept.push("…".to_owned());
            }
            return kept;
        }
        let secretly_named = |word: &str| {
            let word = word.to_lowercase();
            ["secret", "password", "token"].iter().any(|part| word.contains(part))
        };
        let secret_option = |word: &str| word.starts_with('-') && secretly_named(word);
        let mut kept = crate::control::shown_args(args);
        let mut hide_next = false;
        for word in &mut kept {
            if std::mem::take(&mut hide_next) {
                *word = "…".to_owned();
            } else if secret_option(word) {
                match word.split_once('=') {
                    Some((option, _)) => *word = format!("{option}=…"),
                    None => hide_next = true,
                }
            } else if let Some((key, _)) = word.split_once('=').filter(|(key, _)| secretly_named(key)) {
                // A setting named for one (`api_token=…`), as `settings set` and `screen set` take.
                *word = format!("{key}=…");
            }
        }
        kept
    }

    /// The record as one line of JSON, ending in a newline (a newline in a word is escaped).
    pub fn line(&self) -> String {
        let mut line = serde_json::to_string(self).unwrap_or_default();
        line.push('\n');
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    fn never(line: &str) -> Option<Never> {
        never_kind(&words(line))
    }

    const SECOND: Duration = Duration::from_secs(1);

    /// Every row of the never-list as the plan writes it (§5.3), and the studio's, refused with
    /// `refused_here`.
    #[test]
    fn the_never_list_as_written_is_refused() {
        let rows: &[(&str, Never)] = &[
            // Secrets.
            ("voxlive connect KEY", Never::Secret),
            ("canva connect ID SECRET", Never::Secret),
            ("timelychurch connect CODE", Never::Secret),
            ("voxlive retry", Never::Secret),
            ("canva retry", Never::Secret),
            ("remote password hunter2", Never::WhoConnects),
            ("remote certificate new", Never::WhoConnects),
            // Who can connect.
            ("remote on", Never::WhoConnects),
            ("remote off", Never::WhoConnects),
            ("remote listen network", Never::WhoConnects),
            ("remote listen this-computer", Never::WhoConnects),
            ("remote port 5000", Never::WhoConnects),
            ("remote pair", Never::WhoConnects),
            ("remote pair --editing", Never::WhoConnects),
            ("remote forget all", Never::WhoConnects),
            ("remote overlays on", Never::WhoConnects),
            ("remote overlays pair", Never::WhoConnects),
            ("mirror on", Never::WhoConnects),
            ("mirror off", Never::WhoConnects),
            ("mirror ask off", Never::WhoConnects),
            ("mirror allow", Never::WhoConnects),
            ("mirror allow ABC", Never::WhoConnects),
            ("mirror deny ABC", Never::WhoConnects),
            // Granting Full control itself, and the window's questions.
            ("notices answer 3 mirror:allow", Never::Grant),
            ("notices answer 3 keychain:try-again", Never::Grant),
            ("notices answer 3 reports:on", Never::Grant),
            ("notices answer 3 camera:settings", Never::Grant),
            ("notices answer 3 camera:restart", Never::Grant),
            ("notices answer 4 agent:allow", Never::Grant),
            ("agents hold off", Never::Grant),
            ("agents live-lock on", Never::Grant),
            ("agents live-lock off", Never::Grant),
            ("agents allow s-1", Never::Grant),
            ("agents log --since 10:00", Never::Grant),
            ("agents hello Claude", Never::Grant),
            ("settings set full_control=on", Never::Grant),
            ("settings set continuous=on ai_assistants=full", Never::Grant),
            // Other programs.
            ("mcp connect code", Never::OtherPrograms),
            ("mcp disconnect desktop", Never::OtherPrograms),
            // Code from the internet.
            ("update", Never::FromInternet),
            ("update check", Never::FromInternet),
            ("update status", Never::FromInternet),
            ("update install", Never::FromInternet),
            ("update agree", Never::FromInternet),
            ("update cancel", Never::FromInternet),
            ("update daily off", Never::FromInternet),
            ("ndi install", Never::FromInternet),
            ("ffmpeg download", Never::FromInternet),
            // Reports, Quit, front.
            ("reports on", Never::Reports),
            ("reports off", Never::Reports),
            ("reports reset-id", Never::Reports),
            ("menu Quit", Never::TheApp),
            ("front", Never::TheApp),
            ("front --start", Never::TheApp),
            // New egress.
            ("output add webhook https://example.org/hook --events slide.*", Never::Egress),
            ("output add osc 192.168.1.5:9000", Never::Egress),
            ("output set 1 url=https://example.org", Never::Egress),
            ("source add scores fetch https://example.org/scores.json", Never::Egress),
            ("source edit scores --url https://example.org/other", Never::Egress),
            ("source test scores fetch https://example.org/x", Never::Egress),
            ("sources add x file /etc/passwd", Never::Egress),
            // The studio's gear, as the catalog keeps it at the computer.
            ("mixer connect 192.168.1.20", Never::Studio),
            ("mixer allow scenes on", Never::Studio),
            ("mixer ceiling 6", Never::Studio),
            ("mixer automation on", Never::Studio),
            ("atem connect 192.168.1.240", Never::Studio),
            ("mixer disconnect --yes", Never::Studio),
            ("atem on", Never::Studio),
            ("atem off", Never::Studio),
            ("atem disconnect", Never::Studio),
            ("atem allow all", Never::Studio),
            ("deck set 1 9 Logo --picture logo.png", Never::Studio),
            ("room attach 192.168.1.50:4316 --code 123456 --check 3FA2-0B1C-9D4E-77AA", Never::WhoConnects),
            // What opens a microphone when a camera goes on air.
            ("mixer follow 1 unmute 1 2 mute 3", Never::OpensMic),
            ("mixer follow 1 mute 3", Never::OpensMic),
            ("Mixer FOLLOW 2 open 1", Never::OpensMic),
            ("atem audio 2 afv", Never::OpensMic),
            ("ATEM Audio Camera 2 AFV", Never::OpensMic),
            // What would act after the grant has ended: a macro run when SoftPresenter opens.
            ("macro startup Start on", Never::Unattended),
            ("macro startup Start off", Never::Unattended),
            ("Macro STARTUP Start on", Never::Unattended),
        ];
        let mut logged: Vec<&str> = rows.iter().map(|(_, why)| why.word()).collect();
        logged.sort_unstable();
        logged.dedup();
        assert_eq!(logged.len(), 11, "every part of the list, each with its own word for the log");
        for (line, why) in rows {
            assert_eq!(never(line), Some(*why), "{line}");
            let refusal = never_for_agents(&words(line)).expect(line);
            assert_eq!(refusal.code, Code::RefusedHere, "{line}");
            assert_eq!(refusal.reply().code.as_deref(), Some("refused_here"));
            assert!(!refusal.reply().ok);
        }
    }

    /// The handlers lowercase the first two words; the list reads them so, and trimmed.
    #[test]
    fn case_and_spaces_dont_get_past_it() {
        for line in [&["REMOTE", "On"][..], &["Mirror", "ALLOW"], &[" remote", "on "], &["remote", " status x"]] {
            let args: Vec<String> = line.iter().map(|w| (*w).to_owned()).collect();
            assert_eq!(never_kind(&args), Some(Never::WhoConnects), "{line:?}");
        }
        assert_eq!(never("VoxLive CONNECT"), Some(Never::Secret));
        assert_eq!(never("Canva Import"), Some(Never::Secret));
        assert_eq!(never("UPDATE check"), Some(Never::FromInternet));
        assert_eq!(never("Notices ANSWER 1 outside:keep"), Some(Never::Grant));
        assert_eq!(never("Settings SET Remote_Port=80"), Some(Never::WhoConnects));
        // A sub-command added later to a closed command stays closed.
        assert_eq!(never("remote something-new"), Some(Never::WhoConnects));
        assert_eq!(never("mirror name Church"), Some(Never::WhoConnects));
        assert_eq!(never("reports send-now"), Some(Never::Reports));
        assert_eq!(never("source fetch-now x"), Some(Never::Egress));
        // An option where a name goes is never a name.
        let inline = vec!["source".to_owned(), "test".to_owned(), "--json".to_owned()];
        assert_eq!(never_kind(&inline), Some(Never::Egress));
        let inline = vec!["source".to_owned(), "test".to_owned(), r#"--json={"url":"http://10.0.0.1"}"#.to_owned()];
        assert_eq!(never_kind(&inline), Some(Never::Egress));
    }

    /// Menu items are found as `sp menu` finds them: by id or by the words on them, in any case.
    #[test]
    fn a_menu_item_that_is_a_never_list_command_is_refused_however_named() {
        use crate::menubar::Action as A;
        let items = crate::menubar::labelled_items();
        for (action, why) in [
            (A::Quit, Never::TheApp),
            (A::CheckForUpdates, Never::FromInternet),
            (A::InstallCommandLine, Never::OtherPrograms),
            (A::Paste, Never::Secret),
            (A::PasteMatchStyle, Never::Secret),
        ] {
            let id = crate::menubar::id_of(action);
            for typed in [id.clone(), id.to_uppercase(), id.to_lowercase()] {
                assert_eq!(never_kind(&["menu".to_owned(), typed.clone()]), Some(why), "{typed}");
            }
            if let Some((_, label)) = items.iter().find(|(have, _)| *have == action) {
                let mut args = vec!["menu".to_owned()];
                args.extend(label.split(' ').map(str::to_owned));
                assert_eq!(never_kind(&args), Some(why), "{label}");
                assert_eq!(never_kind(&["menu".to_owned(), label.to_uppercase()]), Some(why), "{label}");
            }
        }
        // Any other item is no part of the named list: chosen from the menu bar, it is a row the
        // catalog keeps at the computer (`menu` alone lists them).
        assert_eq!(never("menu"), None);
        for open in ["menu Bold", "menu ClearAll", "menu NextSlide", "menu Copy", "menu Nothing-such"] {
            assert_eq!(named_never(&words(open)), None, "{open}");
            assert_eq!(never(open), Some(Never::AtComputer), "{open}");
        }
    }

    /// What Full control is for is on no part of the named list: running the show, editing,
    /// reading, the services' other commands, and what only lowers an agent's power. Of these,
    /// the shapes the catalog keeps at the computer alone are never an agent's all the same.
    #[test]
    fn everything_else_is_left_to_the_tier() {
        for line in [
            "status",
            "help remote",
            "next",
            "clear all",
            "go Amazing 2",
            "song new Hymn --words Words",
            "song delete Hymn --yes",
            "slide text Hymn 1 Words",
            "screen set Front output=ndi:Church",
            "settings",
            "settings set continuous=on end_mark=on",
            "remote",
            "remote status",
            "mirror",
            "mirror status",
            "mirror stop",
            "reports",
            "reports show",
            "voxlive",
            "voxlive screens",
            "voxlive disconnect --yes",
            "canva sync",
            "canva stop",
            "canva disconnect --yes",
            "timelychurch check",
            "timelychurch disconnect --yes",
            "notices",
            "notices seen",
            "agents",
            "agents status",
            "agents stop",
            "agents hold on",
            "agent hello Claude Code",
            "source",
            "source list",
            "source pause scores",
            "source resume scores",
            "source remove scores",
            "source test scores",
            "output list",
            "output test 2",
            "output remove 2",
            "value set total 1200",
            "value add speaker",
            "bible install KJV",
            "",
        ] {
            let args = words(line);
            assert_eq!(named_never(&args), None, "{line}");
            let at_computer = crate::commands::resolve::resolve(&args)
                .is_some_and(|parsed| parsed.spec.reach == crate::commands::catalog::Reach::Computer);
            assert_eq!(never_kind(&args), at_computer.then_some(Never::AtComputer), "{line}");
        }
        assert_eq!(never_kind(&[]), None);
    }

    /// The sound desk: connecting to it or letting it go, and the limits on what may be sent to it, stay at the
    /// computer; reading it, and what the limits let through, are left to the tier.
    #[test]
    fn the_sound_desks_connection_and_limits_stay_at_the_computer() {
        for line in [
            "mixer connect 192.168.1.20",
            "mixer connect",
            "MIXER Connect 10.0.0.2:51326",
            "mixer disconnect",
            "mixer disconnect --yes",
            "mixer allow mutes on",
            "mixer allow scenes off",
            "mixer ALLOW levels on",
            "mixer allow",
            "mixer ceiling -6",
            "mixer ceiling 10",
            "mixer automation on",
            "mixer automation off",
            "mixer softkey 2 press",
            "mixer scene 3 --yes",
        ] {
            assert_eq!(never(line), Some(Never::Studio), "{line}");
            assert_eq!(never_for_agents(&words(line)).map(|refusal| refusal.code), Some(Code::RefusedHere));
        }
        for line in [
            "mixer",
            "mixer status",
            "mixer ceiling",
            "mixer mute 1",
            "mixer unmute ch1 st1",
            "mixer toggle 1",
            "mixer level 1 -10",
            "mixer pan 1 main left",
            "mixer follow",
            "mixer follow 1 off",
            "mixer follow clear",
            "atem audio",
            "atem audio 2 on",
            "atem audio 2 off",
            "mixer link",
            "mixer link 7",
            "mixer name 1 Pastor",
        ] {
            assert_eq!(never(line), None, "{line}");
        }
    }

    /// The video switcher: its link connected, switched on or off, or forgotten, and allowing kinds of action to be sent, stay at
    /// the computer; the actions it allows, forbidding and reading are left to the tier.
    #[test]
    fn the_switchers_connection_and_what_it_allows_stay_at_the_computer() {
        for line in [
            "atem connect 192.168.1.240",
            "ATEM CONNECT x",
            "atem on",
            "ATEM On",
            "atem off",
            "atem disconnect",
            "atem allow cut",
            "atem allow all",
            "atem allow",
        ] {
            assert_eq!(never(line), Some(Never::Studio), "{line}");
        }
        for line in [
            "atem",
            "atem status",
            "atem check",
            "atem forbid all",
            "atem keyer fill 7 key 8",
            "atem cut",
            "atem program 2",
            "atem dsk on",
            "atem stream stop",
        ] {
            assert_eq!(never(line), None, "{line}");
        }
    }

    /// A Room box is attached (this computer paired to drive its screens) at the computer;
    /// the rooms listed, and one let go, are left to the tier.
    #[test]
    fn a_room_box_is_attached_at_the_computer() {
        for line in ["room attach 192.168.1.50:4316 --code 123456 --check 3FA2-0B1C-9D4E-77AA", "Room ATTACH x"] {
            assert_eq!(never(line), Some(Never::WhoConnects), "{line}");
        }
        for line in ["room", "room list", "room detach Hall"] {
            assert_eq!(never(line), None, "{line}");
        }
    }

    /// A Stream Deck key's picture is a file on the computer, wherever the option is; the rest of
    /// a key, the page and the brightness are left to the tier.
    #[test]
    fn a_stream_deck_keys_picture_is_chosen_at_the_computer() {
        for line in [
            "deck set 1 9 Logo --picture logo.png",
            "deck set 1 9 Logo --color #112233 --picture /etc/hosts",
            "DECK SET 1 9 Logo --PICTURE x.png",
            "deck set 1 9 Logo --picture=x.png",
        ] {
            assert_eq!(never(line), Some(Never::Studio), "{line}");
        }
        for line in [
            "deck",
            "deck list",
            "deck page next",
            "deck set 2 1 Next --do next",
            "deck clear 1 9",
            "deck brightness 40",
            "deck on",
        ] {
            assert_eq!(never(line), None, "{line}");
        }
    }

    /// What the catalog keeps at the computer of the studio's commands (the sound desk, the video
    /// switcher, Stream Decks and Room boxes) is on the never-list, so no grant reaches it, and
    /// the rest of those commands is left to the tier: each row's examples, both ways.
    #[test]
    fn the_studios_rows_kept_at_the_computer_are_the_never_lists() {
        use crate::commands::catalog::{CATALOG, Reach};
        let mut checked = 0;
        for spec in CATALOG.iter().filter(|spec| matches!(spec.words[0], "mixer" | "atem" | "deck" | "room")) {
            for example in spec.examples {
                assert!(!example.contains(['"', '\'']), "{}: split “{example}” as the app would", spec.id);
                let refused = never(example);
                // Of the switcher's sound, following the video alone is refused.
                let kept = spec.reach == Reach::Computer || *example == "atem audio 2 afv";
                assert_eq!(refused.is_some(), kept, "{}: “{example}”: {refused:?}", spec.id);
                checked += 1;
            }
        }
        assert!(checked > 50, "only {checked} examples");
    }

    /// Every shape the catalog keeps at the computer alone is on the never-list, whatever its
    /// command: `ndi status` and `song import … --playlist` among them.
    #[test]
    fn every_row_kept_at_the_computer_is_never_an_agents() {
        use crate::commands::catalog::{CATALOG, Param, Reach};
        let mut checked = 0;
        for spec in CATALOG.iter().filter(|spec| spec.reach == Reach::Computer) {
            for example in spec.examples {
                let mut args = crate::commands::resolve::tests::received(spec, example);
                if spec.params.iter().any(|param| matches!(param, Param::Secret { .. })) {
                    args.pop();
                }
                assert!(never_kind(&args).is_some(), "{}: “{example}”", spec.id);
                checked += 1;
            }
        }
        assert!(checked > 90, "only {checked} examples");
        for line in ["ndi status", "song import hymns.txt --playlist Sunday at 2"] {
            let args: Vec<String> = line.split(' ').map(str::to_owned).collect();
            assert_eq!(never_kind(&args), Some(Never::AtComputer), "{line}");
        }
    }

    #[test]
    fn a_refusal_has_its_code_status_and_wait() {
        assert_eq!(Code::RefusedHere.word(), "refused_here");
        assert_eq!(Code::RefusedAssistant.word(), "refused_assistant");
        assert_eq!(Code::Held.word(), "held");
        assert_eq!(Code::RateLimited.word(), "rate_limited");
        assert_eq!(Code::RateLimited.http(), 429);
        assert_eq!(Code::Held.http(), 403);
        let refusal = Refusal { code: Code::RateLimited, text: "wait".into(), retry_after_ms: Some(120) };
        let reply = refusal.reply();
        assert!(!reply.ok);
        assert_eq!((reply.code.as_deref(), reply.retry_after_ms), (Some("rate_limited"), Some(120)));
    }

    fn offered() -> Grants {
        let mut grants = Grants::default();
        grants.set_offered(true);
        grants
    }

    /// A session is made at any level assistants are let in at, and names the sender there; one
    /// made before Full control is chosen ends as it is, and one made under it holds it until it
    /// is left. A device holds nothing else.
    #[test]
    fn nothing_is_granted_unless_full_control_is_chosen() {
        let now = Instant::now();
        let mut grants = Grants::default();
        let hold = Hold::default();
        let (token, who) = grants.grant_session("Claude Code", LONGEST_GRANT, now).unwrap();
        assert_eq!(grants.session(Some(token.as_str()), now), Some(who.clone()), "it names the sender");
        assert_eq!(grants.check(Caller::Session(token.as_str()), now).unwrap_err().code, Code::RefusedAssistant);
        let me = Caller::Session(token.as_str());
        assert_eq!(
            grants.admit(me, &words("status"), false, true, &hold, now).unwrap_err().code,
            Code::RefusedAssistant
        );
        assert!(grants.grant_device("dev1", "Server", LONGEST_GRANT, now).is_err());
        assert_eq!(grants.holders(now).len(), 1);
        // Chosen: the session made before it ends, and never holds it; a hello after does.
        grants.set_offered(true);
        assert_eq!(grants.session(Some(token.as_str()), now), None, "ended as Full control was chosen");
        assert_eq!(
            grants.admit(me, &words("status"), false, true, &hold, now).unwrap_err().code,
            Code::RefusedAssistant
        );
        assert!(grants.holders(now).is_empty());
        let (after, who) = grants.grant_session("Claude Code", LONGEST_GRANT, now).unwrap();
        let me = Caller::Session(after.as_str());
        assert_eq!(grants.admit(me, &words("status"), false, true, &hold, now), Ok(who));
        // Left again: that one ends too.
        grants.set_offered(false);
        assert_eq!(grants.session(Some(after.as_str()), now), None, "ended as Full control was left");
    }

    /// Who sent a request is the session its token names: none for no token, an empty one, or
    /// one that names nothing; never the id or name a request says of itself.
    #[test]
    fn a_session_is_named_by_its_token_alone() {
        let now = Instant::now();
        let mut grants = Grants::default();
        let (token, who) = grants.grant_session("Claude Code", LONGEST_GRANT, now).unwrap();
        assert_eq!(who.id.len(), 16);
        assert!(who.id.chars().all(|c| c.is_ascii_hexdigit()), "{}", who.id);
        for wrong in [None, Some(""), Some("x"), Some(who.id.as_str()), Some(&token.as_str()[1..])] {
            assert_eq!(grants.session(wrong, now), None, "{wrong:?}");
        }
        // A second hello under the same name is a session of its own, told apart by its token.
        let (other, other_who) = grants.grant_session("Claude Code", LONGEST_GRANT, now).unwrap();
        assert_eq!(other_who.client, who.client);
        assert_ne!(other_who.id, who.id);
        assert_eq!(grants.session(Some(other.as_str()), now), Some(other_who));
        assert_eq!(grants.session(Some(token.as_str()), now), Some(who));
        assert_eq!(grants.session(Some(token.as_str()), now + LONGEST_GRANT), None, "run out");
    }

    /// Nothing says when an `sp mcp` has gone, so a new session takes the place of the one used
    /// longest ago; a device is never put out for one.
    #[test]
    fn a_new_session_takes_the_place_of_the_one_used_longest_ago() {
        let now = Instant::now();
        let mut grants = offered();
        let mut tokens = Vec::new();
        for at in 0..MOST_GRANTS {
            let (token, _) = grants.grant_session(&format!("S{at}"), LONGEST_GRANT, now).unwrap();
            tokens.push(token);
        }
        // The first is used now; the second, then, is the one used longest ago.
        assert!(grants.session(Some(tokens[0].as_str()), now + SECOND).is_some());
        let (newest, _) = grants.grant_session("New", LONGEST_GRANT, now + SECOND).unwrap();
        assert_eq!(grants.holders(now + SECOND).len(), MOST_GRANTS);
        assert!(grants.session(Some(tokens[1].as_str()), now + SECOND).is_none(), "put out");
        assert!(grants.session(Some(tokens[0].as_str()), now + SECOND).is_some());
        assert!(grants.session(Some(newest.as_str()), now + SECOND).is_some());
    }

    #[test]
    fn a_session_holds_its_grant_by_its_token_alone() {
        let now = Instant::now();
        let mut grants = offered();
        let (token, who) = grants.grant_session("Claude Code", LONGEST_GRANT, now).unwrap();
        assert_eq!(who.kind, WhoKind::Assistant);
        assert_eq!(who.client, "Claude Code");
        assert_ne!(who.id, token.as_str(), "the id shown is not the token");
        assert!(token.as_str().len() >= 43, "256 bits");
        assert_eq!(grants.check(Caller::Session(token.as_str()), now).unwrap(), who);
        let spaced = format!("{} ", token.as_str());
        for wrong in ["", "x", &token.as_str()[1..], who.id.as_str(), spaced.as_str()] {
            assert_eq!(grants.check(Caller::Session(wrong), now).unwrap_err().code, Code::RefusedAssistant, "{wrong}");
        }
        // A device's id is never a session's token, nor the other way round.
        assert!(grants.check(Caller::Device(token.as_str()), now).is_err());
        assert!(grants.check(Caller::Device(&who.id), now).is_err());
        // The token is kept only as its hash, and never shown.
        let shown = format!("{grants:?} {token:?} {who:?}");
        assert!(!shown.contains(token.as_str()), "{shown}");
        assert!(shown.contains(&crate::remote::auth::token_hash(token.as_str())));
        let (other, _) = grants.grant_session("Claude Code", LONGEST_GRANT, now).unwrap();
        assert_ne!(other.as_str(), token.as_str());
    }

    #[test]
    fn every_grant_expires() {
        let now = Instant::now();
        let mut grants = offered();
        let (token, _) = grants.grant_session("A", Duration::from_secs(60), now).unwrap();
        grants.grant_device("dev1", "Server", Duration::from_secs(10 * 24 * 3600), now).unwrap();
        let holders = grants.holders(now + SECOND);
        assert_eq!(holders.len(), 2);
        assert_eq!((holders[0].who.client.as_str(), holders[0].left), ("A", Duration::from_secs(59)));
        assert_eq!((holders[1].who.kind, holders[1].left), (WhoKind::Device, LONGEST_GRANT - SECOND));
        assert!(grants.check(Caller::Session(token.as_str()), now + Duration::from_secs(59)).is_ok());
        assert!(grants.check(Caller::Session(token.as_str()), now + Duration::from_secs(60)).is_err());
        // Asked for ten days, held twelve hours at most.
        assert!(grants.check(Caller::Device("dev1"), now + LONGEST_GRANT - SECOND).is_ok());
        assert!(grants.check(Caller::Device("dev1"), now + LONGEST_GRANT).is_err());
        assert!(grants.holders(now + LONGEST_GRANT).is_empty(), "forgotten once run out");
        // A grant of no time is never held.
        let (none, _) = grants.grant_session("B", Duration::ZERO, now).unwrap();
        assert!(grants.check(Caller::Session(none.as_str()), now).is_err());
    }

    #[test]
    fn revoking_one_leaves_the_others_and_stop_agents_revokes_all() {
        let now = Instant::now();
        let mut grants = offered();
        let (a, who_a) = grants.grant_session("A", LONGEST_GRANT, now).unwrap();
        let (b, _) = grants.grant_session("B", LONGEST_GRANT, now).unwrap();
        grants.grant_device("dev1", "Server", LONGEST_GRANT, now).unwrap();
        assert!(grants.revoke(&who_a.id));
        assert!(!grants.revoke(&who_a.id), "once");
        assert!(!grants.revoke(a.as_str()), "by its id, never its token");
        assert!(grants.check(Caller::Session(a.as_str()), now).is_err());
        assert!(grants.check(Caller::Session(b.as_str()), now).is_ok());
        assert!(grants.revoke("dev1"));
        assert!(grants.check(Caller::Device("dev1"), now).is_err());
        let (c, _) = grants.grant_session("C", LONGEST_GRANT, now).unwrap();
        assert_eq!(grants.revoke_all(), 2);
        for token in [&b, &c] {
            assert!(grants.check(Caller::Session(token.as_str()), now).is_err());
        }
        assert!(grants.holders(now).is_empty());
    }

    #[test]
    fn turning_full_control_off_or_quitting_ends_every_grant() {
        let now = Instant::now();
        let mut grants = offered();
        let (token, _) = grants.grant_session("A", LONGEST_GRANT, now).unwrap();
        grants.set_offered(false);
        grants.set_offered(true);
        assert!(grants.check(Caller::Session(token.as_str()), now).is_err(), "not back after choosing it again");
        let (token, _) = grants.grant_session("A", LONGEST_GRANT, now).unwrap();
        grants.grant_device("dev1", "Server", LONGEST_GRANT, now).unwrap();
        grants.end_at_quit();
        assert!(grants.check(Caller::Session(token.as_str()), now).is_err());
        assert!(grants.check(Caller::Device("dev1"), now).is_err());
        let (token, _) = grants.grant_session("A", LONGEST_GRANT, now).unwrap();
        assert!(grants.check(Caller::Session(token.as_str()), now).is_err(), "chosen again after the start");
    }

    #[test]
    fn grants_are_capped_and_names_cleaned() {
        let now = Instant::now();
        let mut grants = offered();
        for at in 0..MOST_GRANTS {
            grants.grant_device(&format!("dev{at}"), "Server", LONGEST_GRANT, now).unwrap();
        }
        assert_eq!(grants.grant_session("One more", LONGEST_GRANT, now).unwrap_err().code, Code::RefusedAssistant);
        // Granting a device again starts its time again, and takes no more room.
        grants.grant_device("dev0", "Server", LONGEST_GRANT, now + SECOND).unwrap();
        assert_eq!(grants.holders(now + SECOND).len(), MOST_GRANTS);
        // Room again once one runs out.
        let later = now + LONGEST_GRANT;
        let (_, who) = grants.grant_session("Bad\u{202e}\nname", LONGEST_GRANT, later).unwrap();
        assert_eq!(who.client, "Badname");
        assert_eq!(grants.holders(later).len(), 2);
        let (_, who) = grants.grant_session(&"x".repeat(500), LONGEST_GRANT, later).unwrap();
        assert_eq!(who.client.len(), 48);
    }

    #[test]
    fn at_most_five_changes_to_the_screens_in_any_second() {
        let start = Instant::now();
        let mut rate = LiveRate::default();
        for _ in 0..LIVE_PER_SECOND {
            assert!(rate.take(start).is_ok());
        }
        let refused = rate.take(start + Duration::from_millis(300)).unwrap_err();
        assert_eq!(refused.code, Code::RateLimited);
        assert_eq!(refused.retry_after_ms, Some(700));
        assert!(rate.take(start + SECOND).is_ok());
        // A stuck loop, a request every 10 ms for 10 s: never more than 5 in any second, and
        // what was refused doesn't count.
        let mut rate = LiveRate::default();
        let mut allowed = Vec::new();
        for tick in 0..1000u64 {
            let now = start + Duration::from_millis(tick * 10);
            match rate.take(now) {
                Ok(()) => allowed.push(now),
                Err(refusal) => assert!(refusal.retry_after_ms.is_some_and(|ms| (1..=1000).contains(&ms))),
            }
        }
        for (at, first) in allowed.iter().enumerate() {
            let within = allowed[at..].iter().take_while(|later| later.duration_since(*first) < SECOND).count();
            assert!(within <= LIVE_PER_SECOND, "{within} within a second");
        }
        assert_eq!(allowed.len(), 50);
    }

    #[test]
    fn hold_refuses_changes_to_the_screens_only() {
        let now = Instant::now();
        let mut hold = Hold::default();
        assert!(hold.refusal().is_none());
        hold.hold(now);
        hold.hold(now + SECOND);
        assert_eq!(hold.since(), Some(now), "held since it was first turned on");
        assert_eq!(hold.refusal().unwrap().code, Code::Held);
        hold.release();
        assert!(hold.refusal().is_none());
    }

    /// The order: a grant first, then the never-list, then Hold and the rate for a change to the
    /// screens; Hold's refusals never use up the rate.
    #[test]
    fn a_request_is_admitted_in_order() {
        let now = Instant::now();
        let mut grants = offered();
        let mut hold = Hold::default();
        let (token, who) = grants.grant_session("A", LONGEST_GRANT, now).unwrap();
        let me = Caller::Session(token.as_str());
        let code = |result: Result<Who, Refusal>| result.map_err(|refusal| refusal.code);
        assert_eq!(
            code(grants.admit(Caller::Session("nope"), &words("remote on"), true, true, &hold, now)),
            Err(Code::RefusedAssistant)
        );
        assert_eq!(code(grants.admit(me, &words("remote on"), false, true, &hold, now)), Err(Code::RefusedHere));
        assert_eq!(code(grants.admit(me, &words("song new X --words Y"), false, true, &hold, now)), Ok(who.clone()));
        hold.hold(now);
        for _ in 0..20 {
            assert_eq!(code(grants.admit(me, &words("next"), true, true, &hold, now)), Err(Code::Held));
        }
        assert_eq!(
            code(grants.admit(me, &words("slide text S 1 W"), false, true, &hold, now)),
            Ok(who.clone()),
            "editing goes on"
        );
        hold.release();
        for _ in 0..LIVE_PER_SECOND {
            assert_eq!(code(grants.admit(me, &words("next"), true, true, &hold, now)), Ok(who.clone()));
        }
        assert_eq!(code(grants.admit(me, &words("next"), true, true, &hold, now)), Err(Code::RateLimited));
        // Each agent has its own rate.
        let (other, _) = grants.grant_session("B", LONGEST_GRANT, now).unwrap();
        assert!(grants.admit(Caller::Session(other.as_str()), &words("next"), true, true, &hold, now).is_ok());
        // A revoked agent's next request is refused, whatever it is.
        grants.revoke(&who.id);
        assert_eq!(code(grants.admit(me, &words("status"), false, true, &hold, now)), Err(Code::RefusedAssistant));
    }

    /// Asking whether a change to the screens would be let through (a check) is told of Hold
    /// and the rate, and takes nothing from the rate.
    #[test]
    fn a_check_is_told_of_hold_and_the_rate_and_takes_nothing() {
        let now = Instant::now();
        let mut grants = offered();
        let mut hold = Hold::default();
        let (token, _) = grants.grant_session("A", LONGEST_GRANT, now).unwrap();
        let me = Caller::Session(token.as_str());
        let code = |result: Result<Who, Refusal>| result.map(|_| ()).map_err(|refusal| refusal.code);
        for _ in 0..20 {
            assert_eq!(code(grants.admit(me, &words("next"), true, false, &hold, now)), Ok(()));
        }
        for _ in 0..LIVE_PER_SECOND {
            assert_eq!(code(grants.admit(me, &words("next"), true, true, &hold, now)), Ok(()));
        }
        assert_eq!(code(grants.admit(me, &words("next"), true, false, &hold, now)), Err(Code::RateLimited));
        hold.hold(now);
        assert_eq!(code(grants.admit(me, &words("next"), true, false, &hold, now)), Err(Code::Held));
    }

    /// The refusal of a request that names no session carries the word `sp mcp` says hello
    /// again on; no other refusal does.
    #[test]
    fn a_request_naming_no_session_is_told_so_in_a_word_sp_mcp_reads() {
        let reply = no_session();
        assert!(!reply.ok && says_no_session(&reply));
        assert_eq!(reply.code.as_deref(), Some("refused_assistant"));
        assert!(!says_no_session(&no_grant().reply()));
        assert!(!says_no_session(&Reply::refused(Code::Held, "x")));
        let mut done = no_session();
        done.ok = true;
        assert!(!says_no_session(&done));
    }

    fn who() -> Who {
        Who { kind: WhoKind::Assistant, id: "s1".into(), client: "Claude Code".into() }
    }

    #[test]
    fn an_audit_line_is_one_json_line_without_secrets() {
        let record = AuditRecord::new(1_766_000_000_000, who(), "slide.text", &words("slide text Hymn 1 Words"), "ok");
        let line = record.line();
        assert!(line.ends_with('\n') && line.matches('\n').count() == 1);
        let read: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(read["at"], 1_766_000_000_000u64);
        assert_eq!(read["who"], serde_json::json!({"kind": "assistant", "id": "s1", "client": "Claude Code"}));
        assert_eq!(read["cmd"], "slide.text");
        assert_eq!(read["params"], serde_json::json!(["slide", "text", "Hymn", "1", "Words"]));
        assert_eq!(read["dry_run"], false);
        assert_eq!(read["code"], "ok");
        assert!(read.get("key").is_none() && read.get("changed").is_none() && read.get("undo").is_none());

        // Words with a newline (a song's lines) stay on one line.
        let args =
            vec!["slide".to_owned(), "text".to_owned(), "Hymn".to_owned(), "1".to_owned(), "a\nb\r\nc".to_owned()];
        let mut record = AuditRecord::new(1, who(), "slide.text", &args, "ok");
        record.dry_run = true;
        record.key = Some("k-1".into());
        record.changed = serde_json::json!({"songs": [{"id": "x", "rev": "abc"}]});
        record.undo = Some(7);
        let line = record.line();
        assert_eq!(line.matches('\n').count(), 1);
        let read: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(read["params"][4], "a\nb\r\nc");
        assert_eq!(read["undo"], 7);
        assert_eq!(read["key"], "k-1");
        assert_eq!(read["changed"]["songs"][0]["rev"], "abc");
    }

    /// Long words are cut, and many words too: the log says what was done, not all it held.
    #[test]
    fn an_audit_line_keeps_words_short() {
        let long = "La ".repeat(400);
        let args = vec!["song".to_owned(), "new".to_owned(), "Hymn".to_owned(), "--words".to_owned(), long];
        let params = AuditRecord::params_of(&args);
        assert_eq!(params[4].chars().count(), WORD_MOST + 1);
        assert!(params[4].ends_with('…'));
        // A song's title of many words could end in a file, which keeps only two words; a quick
        // message's words are kept, up to the most.
        let mut args = words("message show --text");
        args.extend((0..50).map(|n| n.to_string()));
        let params = AuditRecord::params_of(&args);
        assert_eq!(params.len(), WORDS_MOST + 1);
        assert_eq!(params.last().map(String::as_str), Some("…"));
    }

    #[test]
    fn secrets_are_left_out_of_the_audit_log() {
        let params = |line: &str| AuditRecord::params_of(&words(line));
        // A never-list command keeps only its first two words.
        assert_eq!(params("remote password hunter2"), ["remote", "password", "…"]);
        assert_eq!(params("voxlive connect sk-live-123"), ["voxlive", "connect", "…"]);
        assert_eq!(params("canva connect id secret"), ["canva", "connect", "…"]);
        assert_eq!(
            params("source add s fetch https://x.example --secret-header Authorization:Bearer-abc"),
            ["source", "add", "…"]
        );
        assert_eq!(params("notices answer 3 mirror:allow"), ["notices", "answer", "…"]);
        assert_eq!(params("remote on"), ["remote", "on"]);
        // What a live value is set to stays out (`shown_args`): only its path is kept.
        assert_eq!(params("value set x --token abc"), ["value", "set", "x", "…"]);
        // Any other: the word after an option named for a secret, or its value.
        assert_eq!(params("song rename x --token abc"), ["song", "rename", "x", "--token", "…"]);
        assert_eq!(
            params("thing --Secret-Header=a:b --password p --keep k"),
            ["thing", "--Secret-Header=…", "--password", "…", "--keep", "k"]
        );
        // Through `shown_args` too (as for `sp`'s own log).
        let line =
            AuditRecord::new(1, who(), "remote.password", &words("remote password hunter2"), "refused_here").line();
        assert!(!line.contains("hunter2"), "{line}");
    }
}
