//! The server against a scripted client and a stand-in for the app that answers as the app's
//! own policy (`policy::decide`) and a small library would.

use std::cell::RefCell;
use std::collections::VecDeque;

use serde_json::{Value, json};

use super::*;
use crate::control::{McpCall, Reply};
use crate::mcp::policy::{self, Switches};

/// The app, as far as the tools see it: its switches, and every command it was sent.
struct FakeApp {
    switches: Switches,
    /// Full control is the choice.
    full: bool,
    /// Whether Hold, and Live lock, are on, as the app says beside the level.
    hold: bool,
    live_lock: bool,
    running: bool,
    sent: RefCell<Vec<(Vec<String>, McpCall)>>,
    /// The `confirm` token each command carried out was sent with (what the socket stamps).
    confirms: RefCell<Vec<(Vec<String>, Option<String>)>>,
    /// The hellos it was sent (`agent hello NAME`), apart from the tools' commands.
    hellos: RefCell<Vec<Vec<String>>>,
    /// What `status` says is on screen (changed to try a plan that changed).
    live_slide: RefCell<u64>,
    /// Polls of `job 7` still to answer "still going".
    job_polls: RefCell<u32>,
    /// The name the first playlist's listing comes under (another, to try a name in the way).
    listing_name: &'static str,
    /// The words of the kept message "Quick message" (changed to try words changed while asked).
    message_text: RefCell<String>,
    /// The word of the app's run, as its job replies carry it (changed when it is started again).
    run: RefCell<String>,
    /// The app is started again just after a download starts.
    restart_after_install: bool,
    /// What the app says a step would do, when it is asked whether one may be sent (none: an app
    /// from before it said so).
    step: Option<Value>,
}

impl FakeApp {
    fn new(switches: Switches) -> FakeApp {
        FakeApp {
            switches,
            full: false,
            hold: false,
            live_lock: false,
            running: true,
            sent: RefCell::new(Vec::new()),
            confirms: RefCell::new(Vec::new()),
            hellos: RefCell::new(Vec::new()),
            live_slide: RefCell::new(2),
            job_polls: RefCell::new(1),
            listing_name: "Sunday",
            message_text: RefCell::new("Welcome guests".to_owned()),
            run: RefCell::new("aaaa1111".to_owned()),
            restart_after_install: false,
            step: None,
        }
    }

    /// What the app decides of a command at the level chosen, or why it refuses it.
    fn decide(&self, args: &[String], call: &McpCall) -> Result<policy::Kind, String> {
        policy::decide_at(self.switches, self.full, args, call).map_err(|(_, why, _)| why)
    }

    /// The commands carried out (not the checks).
    fn carried_out(&self) -> Vec<Vec<String>> {
        // Neither a check nor a note for the log of a refusal (`refusals_noted`) carries anything out.
        self.sent
            .borrow()
            .iter()
            .filter(|(_, call)| !call.check && call.refusal.is_none())
            .map(|(args, _)| args.clone())
            .collect()
    }

    fn sent_any(&self, first: &str) -> bool {
        self.carried_out().iter().any(|args| args.first().map(String::as_str) == Some(first))
    }
}

const SONG_ID: &str = "e6985576-8dfd-44d8-b81c-99a7dc6a9b54";
const OTHER_ID: &str = "e6985576-0000-4000-8000-000000000002";
const THIRD_ID: &str = "e6985576-0000-4000-8000-000000000003";
const ITEM_UID: &str = "7d2c6f2e-0000-4000-8000-000000000001";

fn screen_setup_reply(args: &[String], call: &McpCall) -> Result<Reply, String> {
    use crate::screens::{DeckLinkOut, Keyer, Output, Screen};
    let (name, settings) = policy::screen_setup(args)?;
    let mut screens = [
        Screen::new("Stage".to_owned(), Output::Ndi("Church".to_owned())),
        Screen::new("NDI".to_owned(), Output::Ndi("Church".to_owned())),
        Screen::new("HDMI".to_owned(), Output::Display("Projector".to_owned())),
        Screen::new(
            "SDI".to_owned(),
            Output::DeckLink(DeckLinkOut {
                device: "Switcher".to_owned(),
                id: Some(1),
                mode: "1080p30".to_owned(),
                keyer: Keyer::Off,
            }),
        ),
        Screen::new("Back  Wall".to_owned(), Output::Window),
        Screen::new("2".to_owned(), Output::Window),
    ];
    screens[0].on = false;
    let names: Vec<String> = screens.iter().map(|screen| screen.name.clone()).collect();
    let at = crate::control::find("screen", &names, name)?;
    let mode = sp_decklink::Mode::new(
        1,
        "720p50".to_owned(),
        (1280, 720),
        (1, 50),
        u32::from_be_bytes(*b"prog"),
        (true, true, false),
    );
    let found = sp_decklink::Found {
        driver: sp_decklink::Driver::Ready("pretend".to_owned()),
        devices: vec![sp_decklink::Device {
            name: "Switcher".to_owned(),
            model: "Switcher".to_owned(),
            id: Some(1),
            sub_device: None,
            sub_devices: None,
            profile: 0,
            duplex: 0,
            connections: 1,
            can_play: true,
            internal_keying: false,
            external_keying: false,
            modes: vec![mode],
            card_mode: None,
            card_mode_3d: false,
        }],
    };
    let (after, question) = crate::screen_cli::assistant_screen_setup(&screens, at, settings, &found)?;
    assert!(!after.on || screens[at].on, "a rename or signal change never switches a screen on");
    let binding = json!(args).to_string();
    if call.check {
        Ok(Reply::with(question, json!({"binding": binding})))
    } else if call.screen_setup.as_deref() == Some(binding.as_str()) {
        Ok(Reply::done("Updated the screen."))
    } else {
        Err("The screen setup changed while you were asked.".to_owned())
    }
}

impl tools::App for FakeApp {
    fn send(&self, args: &[String], call: &McpCall) -> Result<Reply, String> {
        if !self.running {
            return Err(tools::NOT_OPEN.to_owned());
        }
        // The hello a session opens with is the app's to answer, and not one of a tool's commands.
        if args.first().is_some_and(|word| word == "agent") {
            self.hellos.borrow_mut().push(args.to_vec());
            return Ok(Reply::done("Hello."));
        }
        self.sent.borrow_mut().push((args.to_vec(), call.clone()));
        if !call.check && !call.dry_run {
            self.confirms.borrow_mut().push((args.to_vec(), tools::confirm_now()));
        }
        // A dry run, decided as the app decides one (`mcp_control`): allowed, allowed only with a
        // yes (said, never asked), or refused; nothing carried out.
        if call.dry_run {
            let asked = McpCall { asked: true, ..call.clone() };
            return Ok(match self.decide(args, call) {
                Ok(_) => Reply::with("Allowed.", json!({"dry_run": "policy", "asks_first": tools::asks_itself(args)})),
                Err(_) if self.decide(args, &asked).is_ok() => {
                    Reply::with("Allowed with a yes.", json!({"dry_run": "policy", "asks_first": true}))
                }
                Err(why) => Reply::failed(why),
            });
        }
        match self.decide(args, call) {
            Err(why) => return Ok(Reply::failed(why)),
            Ok(policy::Kind::SetsUp) => return Ok(screen_setup_reply(args, call).unwrap_or_else(Reply::failed)),
            Ok(_) => {}
        }
        if call.check {
            let level = match (self.full, self.switches.screens) {
                (true, _) => "full",
                (false, true) => "run",
                (false, false) => "prepare",
            };
            return Ok(Reply::with(
                "Allowed.",
                json!({
                    "screens": self.full || self.switches.screens,
                    "level": level,
                    "hold": self.hold,
                    "live_lock": self.live_lock,
                    "step": self.step.as_ref().filter(|_| args[0] == "next" || args[0] == "previous"),
                }),
            ));
        }
        let first = args[0].as_str();
        let second = args.get(1).map(String::as_str).unwrap_or_default();
        Ok(match (first, second) {
            ("status", _) => {
                let (input_words, input) = crate::control::ndi_input_status(
                    "Camera",
                    crate::ndi_in::Stream {
                        size: Some((1280, 720)),
                        rate: Some((50, 1)),
                        pictures: Some((400, 3)),
                        ..Default::default()
                    },
                );
                Reply::with(
                    format!(
                        "On screen: River Song.\nNDI output Stream: 1920x1080 at 29.97 frames a second, 1 receiver, 2 late, 1 skipped\n{input_words}"
                    ),
                    json!({"token": "a-b-c", "live": {"song": "River Song", "slide": *self.live_slide.borrow(), "slides": 3, "kind": "song", "id": SONG_ID}, "playlist": {"name": "Sunday"},
                        "ndi_inputs": [input],
                        "ndi_outputs": [{"name": "Stream", "width": 1920, "height": 1080, "rate": 29.97, "receivers": 1, "recent": {"late": 2, "skipped": 1}}]
                    }),
                )
            }
            ("screens", _) => Reply::with("  1. Screen 1: In a window", json!([{"name": "Screen 1"}])),
            // As the app gives them: `search`'s `title` says whether the title holds the words.
            ("search", _) => Reply::with(
                "  1. River Song (the title)\n  2. Down by the Water (slides 1, 3)\n  3. River Deep (slide 2)",
                json!([
                    {"song": "River Song", "number": 1, "id": SONG_ID, "title": true, "slides": []},
                    {"song": "Down by the Water", "number": 2, "id": OTHER_ID, "title": false, "slides": [1, 3]},
                    {"song": "River Deep", "number": 3, "id": THIRD_ID, "title": true, "slides": [2]}
                ]),
            ),
            ("songs", _) => Reply::with(
                "  1. River Song",
                json!([{"number": 1, "title": "River Song", "id": SONG_ID, "changed_outside": false}]),
            ),
            ("bibles", _) => Reply::with(
                "Installed:\n  King James Version (KJV, English), comes with the app\nTo download (bible install NAME):\n  American Standard Version (ASV, English)",
                json!({
                    "installed": [{"name": "King James Version", "short": "KJV", "language": "English", "shipped": true}],
                    "offered": [{"name": "American Standard Version", "short": "ASV", "language": "English", "downloading": false}]
                }),
            ),
            ("song", "info") if args[2] == "River Song" || args[2] == SONG_ID => {
                Reply::with("River Song", json!({"id": SONG_ID, "title": "River Song", "slides": 3}))
            }
            ("song", "info") => Reply::failed(format!("No song called \u{201c}{}\u{201d}.", args[2])),
            ("song", "text") => {
                Reply::with("[Verse 1]\nDown by the river", json!({"text": "[Verse 1]\nDown by the river"}))
            }
            ("song", "new") => Reply::done(format!("Made the song {}.", args[2])),
            ("slides", _) => Reply::with(
                "River Song",
                json!([
                    {"slide": 1, "words": "Down by the river / Light on the water"},
                    {"slide": 2, "words": "A second verse"},
                    {"slide": 3, "words": "Sing it again"}
                ]),
            ),
            ("go", _) => Reply::done("On screen: River Song, slide 1 of 3 (Verse 1)."),
            ("playlists", "--rev") => Reply::with(
                "  1. Sunday\n  2. Friday",
                json!({"names": ["Sunday", "Friday"], "rev": "0123456789abcdef",
                    "playlists": [{"name": "Sunday", "rev": "aaaa000011112222"}, {"name": "Friday", "rev": "bbbb000011112222"}]}),
            ),
            ("playlists", _) => Reply::with("  1. Sunday\n  2. Friday", json!(["Sunday", "Friday"])),
            ("playlist", "1") | ("playlist", "Sunday") | ("playlist", "") => Reply::with(
                format!("{}\n  1. River Song", self.listing_name),
                json!([{"item": 1, "uid": ITEM_UID, "kind": "song", "title": "River Song", "id": SONG_ID, "text": "River Song"}]),
            ),
            ("playlist", "add") => Reply::done(format!("Added {} to {}.", args[2], args[4])),
            ("playlist", "header") => Reply::done(format!("Put the header {} at place 2 in {}.", args[2], args[4])),
            ("playlist", "remove") => Reply::done("Took River Song out of Sunday."),
            // As the app gives them: an object for each kept message, not a name.
            ("messages", _) => {
                let text = self.message_text.borrow().clone();
                Reply::with(
                    format!("  1. Quick message: \u{201c}{text}\u{201d}\n  2. Parking: no words"),
                    json!([
                        {"name": "Quick message", "text": text, "showing": false, "leaves_after": null},
                        {"name": "Parking", "text": "", "showing": false, "leaves_after": 30}
                    ]),
                )
            }
            ("message", "show") => Reply::done(format!("Showing the message {}.", args[2])),
            ("bible", "install") => {
                let started = Reply::with(
                    "Downloading the American Standard Version.",
                    json!({"job": 7, "run": *self.run.borrow()}),
                );
                if self.restart_after_install {
                    // Started again at once, and this run has a job 7 too.
                    *self.run.borrow_mut() = "bbbb2222".to_owned();
                }
                started
            }
            ("job", "7") => {
                let run = self.run.borrow().clone();
                let mut polls = self.job_polls.borrow_mut();
                if *polls > 0 {
                    *polls -= 1;
                    Reply::with("Job 7 is still going.", json!({"job": 7, "run": run, "done": false}))
                } else {
                    Reply::with("Installed the American Standard Version.", json!({"job": 7, "run": run, "done": true}))
                }
            }
            ("job", number) => Reply {
                data: json!({"job": number.parse::<u64>().unwrap_or_default(), "run": *self.run.borrow()}),
                ..Reply::failed(format!("There is no job {number}."))
            },
            _ => Reply::failed("The stand-in doesn't know that."),
        })
    }
}

/// A client: the lines it sends, in order, and what the server wrote.
struct Script {
    lines: VecDeque<String>,
    written: Vec<Value>,
}

impl Script {
    fn new(lines: &[Value]) -> Script {
        Script { lines: lines.iter().map(Value::to_string).collect(), written: Vec::new() }
    }
}

impl Wire for Script {
    fn read(&mut self) -> Option<String> {
        self.lines.pop_front()
    }

    fn write(&mut self, message: &Value) {
        self.written.push(message.clone());
    }
}

fn meta(capabilities: Value) -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "1"},
        "io.modelcontextprotocol/clientCapabilities": capabilities,
    })
}

fn modern(id: u64, method: &str, mut params: Value, capabilities: Value) -> Value {
    params["_meta"] = meta(capabilities);
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

fn legacy(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

/// Runs a script against a server with an app at these switches: what was written, and the app.
fn talk(switches: Switches, lines: &[Value]) -> (Vec<Value>, FakeApp) {
    let mut server = Server::new(FakeApp::new(switches));
    let mut script = Script::new(lines);
    server.run(&mut script);
    (script.written, server.app)
}

fn on() -> Switches {
    Switches { allowed: true, screens: true }
}

fn reading_only() -> Switches {
    Switches { allowed: true, screens: false }
}

fn text_of(reply: &Value) -> String {
    reply["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned()
}

#[test]
fn a_client_of_2026_07_28_discovers_the_server_without_a_handshake() {
    let (written, _) = talk(on(), &[modern(1, "server/discover", json!({}), json!({}))]);
    let result = &written[0]["result"];
    assert_eq!(result["resultType"], "complete");
    assert!(result["supportedVersions"].as_array().unwrap().contains(&json!("2026-07-28")));
    assert!(result["capabilities"]["tools"].is_object() && result["capabilities"]["resources"].is_object());
    assert!(result["capabilities"]["extensions"]["io.modelcontextprotocol/skills"].is_object());
    assert!(result["capabilities"]["extensions"]["io.modelcontextprotocol/tasks"].is_object());
    assert_eq!(result["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "softpresenter");
    assert!(result["ttlMs"].as_u64().unwrap() > 0 && result["cacheScope"] == "public");
    assert!(result["instructions"].as_str().unwrap().contains("running-the-screens"));
}

#[test]
fn an_older_client_opens_with_initialize_and_gets_its_version_or_the_newest_older_one() {
    let (written, _) = talk(
        on(),
        &[
            legacy(
                1,
                "initialize",
                json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}),
            ),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            legacy(2, "tools/list", json!({})),
            legacy(3, "initialize", json!({"protocolVersion": "1999-01-01", "capabilities": {}})),
        ],
    );
    assert_eq!(written.len(), 3, "the notification has no reply: {written:#?}");
    assert_eq!(written[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(written[0]["result"]["serverInfo"]["name"], "softpresenter");
    assert!(written[0]["result"]["capabilities"]["tools"].is_object());
    // An earlier revision's results don't carry what it doesn't know.
    assert!(written[1]["result"]["tools"].is_array());
    assert!(written[1]["result"].get("resultType").is_none() && written[1]["result"].get("ttlMs").is_none());
    assert_eq!(written[2]["result"]["protocolVersion"], "2025-11-25");
}

#[test]
fn a_request_without_its_version_or_with_one_not_spoken_is_refused_and_the_server_goes_on() {
    let unknown = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {"_meta": {"io.modelcontextprotocol/protocolVersion": "1900-01-01", "io.modelcontextprotocol/clientCapabilities": {}}}});
    let no_capabilities = json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list", "params": {"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}}});
    let (written, _) = talk(
        on(),
        &[
            legacy(1, "tools/list", json!({})),
            unknown,
            no_capabilities,
            modern(4, "no/such", json!({}), json!({})),
            json!("not an object"),
            modern(5, "tools/list", json!({}), json!({})),
        ],
    );
    assert_eq!(written[0]["error"]["code"], -32602);
    assert_eq!(written[1]["error"]["code"], -32022);
    assert_eq!(written[1]["error"]["data"]["requested"], "1900-01-01");
    assert!(written[1]["error"]["data"]["supported"].as_array().unwrap().contains(&json!("2026-07-28")));
    assert_eq!(written[2]["error"]["code"], -32602);
    assert_eq!(written[3]["error"]["code"], -32601);
    assert_eq!(written[4]["error"]["code"], -32600);
    assert!(written[5]["result"]["tools"].is_array(), "it still answers after all that");
}

#[test]
fn the_tools_are_listed_with_schemas_and_annotations() {
    let (written, _) = talk(on(), &[modern(1, "tools/list", json!({}), json!({}))]);
    let tools = written[0]["result"]["tools"].as_array().unwrap();
    assert!(tools.len() >= 20);
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        assert_eq!(tool["inputSchema"]["type"], "object", "{name}");
        assert!(tool["description"].as_str().unwrap().len() > 40, "{name}");
        let notes = &tool["annotations"];
        assert!(notes["readOnlyHint"].is_boolean() && notes["destructiveHint"].is_boolean(), "{name}");
        assert!(notes["idempotentHint"].is_boolean(), "{name}");
    }
    let named = |name: &str| tools.iter().find(|tool| tool["name"] == name).unwrap().clone();
    assert_eq!(named("get_status")["annotations"]["readOnlyHint"], true);
    assert_eq!(named("show_song")["annotations"]["destructiveHint"], true);
    assert_eq!(named("show_song")["annotations"]["readOnlyHint"], false);
    assert_eq!(named("create_song")["annotations"]["readOnlyHint"], false);
    assert_eq!(named("create_song")["annotations"]["destructiveHint"], false);
}

/// The app is told who connected once, before the first command of a tool: by the name the
/// assistant app gave for itself, whichever revision it speaks, and never again after.
#[test]
fn the_app_is_told_once_who_connected() {
    let (_, app) = talk(
        on(),
        &[
            modern(1, "tools/list", json!({}), json!({})),
            modern(2, "tools/call", json!({"name": "get_status"}), json!({})),
            modern(3, "tools/call", json!({"name": "get_status"}), json!({})),
        ],
    );
    assert_eq!(*app.hellos.borrow(), [["agent", "hello", "test"]], "once, with the name in _meta");
    let sent = app.sent.borrow();
    assert!(!sent.is_empty() && sent.iter().all(|(args, _)| args[0] != "agent"), "the tools' commands as before");
}

#[test]
fn a_reading_tool_goes_to_the_app_marked_as_the_tools() {
    let (written, app) = talk(on(), &[modern(1, "tools/call", json!({"name": "get_status"}), json!({}))]);
    let result = &written[0]["result"];
    assert_eq!(result["isError"], false);
    assert!(text_of(&written[0]).contains("River Song") && text_of(&written[0]).contains("Screen 1"));
    assert!(result["structuredContent"]["status"].get("token").is_none(), "the change token isn't for the model");
    let sent = app.sent.borrow();
    assert_eq!(sent[0].0, ["status"]);
    assert_eq!(
        sent[0].1,
        McpCall { tool: "get_status".to_owned(), asked: false, check: false, screen_setup: None, ..McpCall::default() }
    );
}

#[test]
fn get_status_reads_ndi_figures_with_prepare_alone() {
    let (written, _) = talk(reading_only(), &[modern(1, "tools/call", json!({"name": "get_status"}), json!({}))]);
    let result = &written[0]["result"];
    assert_eq!(result["isError"], false);
    let status = &result["structuredContent"]["status"];
    assert_eq!(
        status["ndi_inputs"][0],
        json!({
            "name": "Camera", "width": 1280, "height": 720, "rate": 50.0, "receivers": null, "received": 400, "dropped": 3,
        })
    );
    assert_eq!(status["ndi_outputs"][0]["receivers"], 1);
    assert_eq!(status["ndi_outputs"][0]["recent"]["late"], 2);
    assert!(text_of(&written[0]).contains("1920x1080 at 29.97 frames a second, 1 receiver, 2 late, 1 skipped"));
    assert!(text_of(&written[0]).contains("1280x720, 50 frames a second, receivers unknown, 400 received, 3 dropped"));
}

#[test]
fn with_assistants_switched_off_every_tool_says_how_to_switch_them_on() {
    let off = Switches { allowed: false, screens: false };
    let (written, app) = talk(
        off,
        &[
            modern(1, "tools/call", json!({"name": "get_status"}), json!({})),
            modern(
                2,
                "tools/call",
                json!({"name": "show_song", "arguments": {"song": "River Song"}}),
                json!({"elicitation": {}}),
            ),
        ],
    );
    for reply in &written {
        assert_eq!(reply["result"]["isError"], true);
        assert!(text_of(reply).contains("switched off"), "{reply}");
    }
    assert!(app.carried_out().iter().all(|args| args[0] != "go"));
}

#[test]
fn the_app_not_running_is_said_plainly() {
    let mut server = Server::new(FakeApp { running: false, ..FakeApp::new(on()) });
    let mut script = Script::new(&[modern(1, "tools/call", json!({"name": "get_status"}), json!({}))]);
    server.run(&mut script);
    assert_eq!(script.written[0]["result"]["isError"], true);
    assert!(text_of(&script.written[0]).starts_with("SoftPresenter isn't open"));
}

fn show_song(id: u64, extra: Value, capabilities: Value) -> Value {
    let mut params = json!({"name": "show_song", "arguments": {"song": "River Song"}});
    if let Value::Object(extra) = extra {
        for (key, value) in extra {
            params[key] = value;
        }
    }
    modern(id, "tools/call", params, capabilities)
}

fn elicits() -> Value {
    json!({"elicitation": {"form": {}, "url": {}}})
}

/// The question a first call asks, and its state.
fn first_question() -> (Value, String) {
    let (written, app) = talk(on(), &[show_song(1, json!({}), elicits())]);
    let result = written[0]["result"].clone();
    assert!(!app.sent_any("go"), "nothing is done before the answer");
    let state = result["requestState"].as_str().unwrap().to_owned();
    (result, state)
}

#[test]
fn a_change_to_the_screens_asks_first_and_is_done_only_on_yes() {
    let (result, _) = first_question();
    assert_eq!(result["resultType"], "input_required");
    let ask = &result["inputRequests"]["confirm"];
    assert_eq!(ask["method"], "elicitation/create");
    assert_eq!(
        ask["params"]["message"],
        "Put \u{201c}River Song\u{201d} on the screens now, at slide 1 of 3: \u{201c}Down by the river / Light on the water\u{201d}?"
    );
    assert_eq!(ask["params"]["requestedSchema"]["properties"]["confirm"]["type"], "boolean");

    // The same server, asked and answered: a fresh server would not know its seal.
    let yes = json!({"confirm": {"action": "accept", "content": {"confirm": true}}});
    let mut server = Server::new(FakeApp::new(on()));
    let mut script = Script::new(&[show_song(1, json!({}), elicits())]);
    server.run(&mut script);
    let state = script.written[0]["result"]["requestState"].as_str().unwrap().to_owned();
    let mut retry = Script::new(&[show_song(2, json!({"inputResponses": yes, "requestState": state}), elicits())]);
    server.run(&mut retry);
    assert_eq!(retry.written[0]["result"]["isError"], false, "{:#?}", retry.written);
    let gone = server
        .app
        .sent
        .borrow()
        .iter()
        .find(|(args, call)| args[0] == "go" && !call.check)
        .cloned()
        .expect("go was sent");
    assert_eq!(gone.0, ["go", SONG_ID, "1"], "by the song's id, as asked");
    assert!(gone.1.asked && !gone.1.check);
    // The same answer again is a new question, not a second go.
    let mut again = Script::new(&[show_song(3, json!({"inputResponses": yes, "requestState": state}), elicits())]);
    server.run(&mut again);
    assert_eq!(again.written[0]["result"]["resultType"], "input_required");
    assert_eq!(server.app.carried_out().iter().filter(|args| args[0] == "go").count(), 1);
}

#[test]
fn screen_setup_asks_about_each_change_and_carries_it_out_only_on_yes() {
    for (arguments, question, setting) in [
        (
            json!({"screen": "NDI", "name": "NDI Livestream"}),
            "Rename the screen “NDI” (screen 2, on NDI as “Church”) to “NDI Livestream”?",
            "name=NDI Livestream",
        ),
        (
            json!({"screen": "Stage", "rate": "29.97"}),
            "Set the NDI screen “Stage” (screen 1, on NDI as “Church”) to 29.97 frames a second?",
            "rate=29.97",
        ),
        (
            json!({"screen": "SDI", "mode": "720P50"}),
            "Set the DeckLink screen “SDI” (screen 4, on DeckLink “Switcher”) to “720p50”?",
            "mode=720P50",
        ),
        (
            json!({"screen": "HDMI", "off": true}),
            "Switch the screen “HDMI” (screen 3, on the display “Projector”) off?",
            "output=off",
        ),
        (json!({"screen": "2", "off": true}), "Switch the screen “2” (screen 6, on a window) off?", "output=off"),
    ] {
        let call = |id, state: Option<&str>, yes: bool| {
            let mut params = json!({"name": "set_screen", "arguments": arguments});
            if let Some(state) = state {
                params["requestState"] = json!(state);
                params["inputResponses"] = json!({"confirm": {"action": "accept", "content": {"confirm": yes}}});
            }
            modern(id, "tools/call", params, elicits())
        };
        let (refused, app) = talk(reading_only(), &[call(1, None, true)]);
        assert!(text_of(&refused[0]).contains("Prepare and run the screens"));
        assert!(!app.sent_any("screen"));
        for yes in [false, true] {
            let mut server = Server::new(FakeApp::new(on()));
            let mut script = Script::new(&[call(1, None, yes)]);
            server.run(&mut script);
            let result = &script.written[0]["result"];
            assert_eq!(result["resultType"], "input_required");
            assert_eq!(result["inputRequests"]["confirm"]["params"]["message"], question);
            assert!(!server.app.sent_any("screen"));
            let state = result["requestState"].as_str().unwrap();
            let mut retry = Script::new(&[call(2, Some(state), yes)]);
            server.run(&mut retry);
            assert_eq!(retry.written[0]["result"]["isError"], false, "{:#?}", retry.written);
            let sent = server.app.carried_out();
            if yes {
                assert_eq!(sent.len(), 1);
                assert_eq!(sent[0], ["screen", "set", arguments["screen"].as_str().unwrap(), setting]);
            } else {
                assert!(sent.is_empty());
            }
        }
    }
}

/// An NDI output's name is set at the computer (the catalog keeps every NDI output there): no
/// question is asked, and nothing is sent.
#[test]
fn an_ndi_outputs_name_is_never_an_assistants() {
    let params = json!({"name": "set_screen", "arguments": {"screen": "Stage", "ndi_name": "Band"}});
    let mut server = Server::new(FakeApp::new(on()));
    let mut script = Script::new(&[modern(1, "tools/call", params, elicits())]);
    server.run(&mut script);
    let result = &script.written[0]["result"];
    assert_eq!(result["isError"], true, "{result:#}");
    assert!(!server.app.sent_any("screen"));
}

#[test]
fn screen_setup_approval_is_tied_to_all_the_changes_asked_about() {
    let call = |id, arguments, extra: Value| {
        let mut params = json!({"name": "set_screen", "arguments": arguments});
        if let Value::Object(extra) = extra {
            for (key, value) in extra {
                params[key] = value;
            }
        }
        modern(id, "tools/call", params, elicits())
    };
    let mut server = Server::new(FakeApp::new(on()));
    let mut script = Script::new(&[call(1, json!({"screen": "NDI", "name": "Band", "rate": "50"}), json!({}))]);
    server.run(&mut script);
    let result = &script.written[0]["result"];
    assert_eq!(
        result["inputRequests"]["confirm"]["params"]["message"],
        "Rename the screen “NDI” (screen 2, on NDI as “Church”) to “Band”?\nSet the NDI screen “NDI” (screen 2, on NDI as “Church”) to 50 frames a second?"
    );
    let mut retry = Script::new(&[call(
        2,
        json!({"screen": "NDI", "name": "Band", "rate": "60"}),
        json!({
            "requestState": result["requestState"],
            "inputResponses": {"confirm": {"action": "accept", "content": {"confirm": true}}}
        }),
    )]);
    server.run(&mut retry);
    assert_eq!(retry.written[0]["result"]["resultType"], "input_required");
    assert!(!server.app.sent_any("screen"));
}

#[test]
fn screen_setup_cannot_change_output_kind_or_mix_in_other_settings() {
    for arguments in [
        json!({"screen": "HDMI", "ndi_name": "Band"}),
        json!({"screen": "HDMI", "rate": "50"}),
        json!({"screen": "Stage", "mode": "720p50"}),
        json!({"screen": "Stage", "name": "Band", "output": "display:Second Display"}),
        json!({"screen": "Stage", "name": "--yes"}),
    ] {
        let (written, app) =
            talk(on(), &[modern(1, "tools/call", json!({"name": "set_screen", "arguments": arguments}), elicits())]);
        assert_eq!(written[0]["result"]["isError"], true, "{arguments}: {written:?}");
        assert!(!app.sent_any("screen"));
    }
}

#[test]
fn screen_setup_refuses_ambiguous_names_and_values_the_question_would_change() {
    for (arguments, reason) in [
        (json!({"screen": "NDI", "name": "back wall"}), "Another screen already has that name"),
        (json!({"screen": "NDI", "name": "2"}), "mistaken for a screen number"),
        (json!({"screen": "NDI", "name": "Live  Stream"}), "Use single spaces"),
        (json!({"screen": "NDI", "name": "Live \"Stream\""}), "quotation marks"),
        (json!({"screen": "NDI", "name": " Stream "}), "no spaces at either end"),
    ] {
        let (written, app) =
            talk(on(), &[modern(1, "tools/call", json!({"name": "set_screen", "arguments": arguments}), elicits())]);
        assert_eq!(written[0]["result"]["isError"], true, "{arguments}: {written:?}");
        assert!(text_of(&written[0]).contains(reason), "{arguments}: {written:?}");
        assert!(!app.sent_any("screen"));
    }
}

#[test]
fn no_closed_or_a_tampered_or_strange_answer_changes_nothing() {
    for answer in [
        json!({"confirm": {"action": "decline"}}),
        json!({"confirm": {"action": "cancel"}}),
        json!({"confirm": {"action": "accept", "content": {"confirm": false}}}),
        json!({"confirm": {"action": "accept"}}),
        json!({"other": {"action": "accept", "content": {"confirm": true}}}),
    ] {
        let mut server = Server::new(FakeApp::new(on()));
        let mut script = Script::new(&[show_song(1, json!({}), elicits())]);
        server.run(&mut script);
        let state = script.written[0]["result"]["requestState"].as_str().unwrap().to_owned();
        let mut retry =
            Script::new(&[show_song(2, json!({"inputResponses": answer, "requestState": state}), elicits())]);
        server.run(&mut retry);
        assert_eq!(retry.written[0]["result"]["isError"], false);
        assert!(text_of(&retry.written[0]).contains("nothing changed"), "{answer}: {}", text_of(&retry.written[0]));
        assert!(!server.app.sent_any("go"), "{answer}");
    }
    // A state the server didn't make, or one for another song or slide, is asked again.
    let (_, state) = first_question();
    let yes = json!({"confirm": {"action": "accept", "content": {"confirm": true}}});
    let mut server = Server::new(FakeApp::new(on()));
    let mut forged = state.clone();
    forged.replace_range(forged.len() - 2.., "00");
    let mut other = Script::new(&[
        show_song(1, json!({"inputResponses": yes, "requestState": state}), elicits()),
        show_song(2, json!({"inputResponses": yes, "requestState": forged}), elicits()),
    ]);
    server.run(&mut other);
    for reply in &other.written {
        assert_eq!(reply["result"]["resultType"], "input_required", "{reply}");
    }
    assert!(!server.app.sent_any("go"));
    let mut server = Server::new(FakeApp::new(on()));
    let mut script = Script::new(&[show_song(1, json!({}), elicits())]);
    server.run(&mut script);
    let state = script.written[0]["result"]["requestState"].as_str().unwrap().to_owned();
    let slide_two = modern(
        2,
        "tools/call",
        json!({"name": "show_song", "arguments": {"song": "River Song", "slide": 2}, "inputResponses": yes, "requestState": state}),
        elicits(),
    );
    let mut retry = Script::new(&[slide_two]);
    server.run(&mut retry);
    assert_eq!(retry.written[0]["result"]["resultType"], "input_required", "another slide is asked about again");
    assert!(!server.app.sent_any("go"));
}

#[test]
fn a_client_that_cant_ask_is_refused_with_why() {
    let (written, app) =
        talk(on(), &[show_song(1, json!({}), json!({})), show_song(2, json!({}), json!({"elicitation": {"url": {}}}))]);
    for reply in &written {
        assert_eq!(reply["result"]["isError"], true);
        assert!(text_of(reply).contains("can't ask"), "{reply}");
    }
    assert!(!app.sent_any("go"));
}

#[test]
fn with_the_screens_switch_off_nothing_is_asked_and_the_app_says_how_to_allow_it() {
    let (written, app) = talk(reading_only(), &[show_song(1, json!({}), elicits())]);
    assert_eq!(written[0]["result"]["isError"], true);
    assert!(text_of(&written[0]).contains("Prepare and run the screens"));
    assert!(!app.sent_any("go"));
    // The app refuses even an answered yes when the switch is off.
    let call =
        McpCall { tool: "show_song".to_owned(), asked: true, check: false, screen_setup: None, ..McpCall::default() };
    assert!(policy::decide(reading_only(), &["go".to_owned(), SONG_ID.to_owned()], &call).is_err());
}

#[test]
fn removing_asks_too_but_needs_no_screens_switch() {
    let remove = |id: u64, extra: Value| {
        let mut params = json!({"name": "remove_from_playlist",
            "arguments": {"playlist": "Sunday", "item": "1", "items_rev": "aaaa000011112222"}});
        if let Value::Object(extra) = extra {
            for (key, value) in extra {
                params[key] = value;
            }
        }
        modern(id, "tools/call", params, elicits())
    };
    let mut server = Server::new(FakeApp::new(reading_only()));
    let mut script = Script::new(&[remove(1, json!({}))]);
    server.run(&mut script);
    let result = &script.written[0]["result"];
    assert_eq!(result["resultType"], "input_required");
    assert!(result["inputRequests"]["confirm"]["params"]["message"].as_str().unwrap().contains("out of the playlist"));
    let yes = json!({"confirm": {"action": "accept", "content": {"confirm": true}}});
    let state = result["requestState"].as_str().unwrap().to_owned();
    let mut retry = Script::new(&[remove(2, json!({"inputResponses": yes, "requestState": state}))]);
    server.run(&mut retry);
    let removed = server.app.carried_out().into_iter().find(|args| args.get(1).map(String::as_str) == Some("remove"));
    assert_eq!(removed.unwrap(), ["playlist", "remove", ITEM_UID, "from", "Sunday"], "by the item's uid");
}

/// The token a `needs_confirmation` reply gave (`confirm`), sent again with a tool that asks
/// first, is carried through the client's own question onto what the tool carries out: a screen
/// switched off and an item taken out, which Live lock asks about in the window too.
#[test]
fn a_tool_that_asks_first_carries_the_windows_token_onto_what_it_does() {
    const TOKEN: &str = "tok-123_abc";
    for (name, arguments, first) in [
        ("set_screen", json!({"screen": "HDMI", "off": true, "confirm": TOKEN}), "screen"),
        ("remove_from_playlist", json!({"playlist": "Sunday", "item": ITEM_UID, "confirm": TOKEN}), "playlist"),
    ] {
        let call = |id, state: Option<&str>| {
            let mut params = json!({"name": name, "arguments": arguments});
            if let Some(state) = state {
                params["requestState"] = json!(state);
                params["inputResponses"] = json!({"confirm": {"action": "accept", "content": {"confirm": true}}});
            }
            modern(id, "tools/call", params, elicits())
        };
        let mut server = Server::new(FakeApp::new(on()));
        let mut script = Script::new(&[call(1, None)]);
        server.run(&mut script);
        let result = &script.written[0]["result"];
        assert_eq!(result["resultType"], "input_required", "{name}: {result}");
        let state = result["requestState"].as_str().unwrap().to_owned();
        let mut retry = Script::new(&[call(2, Some(&state))]);
        server.run(&mut retry);
        assert_eq!(retry.written[0]["result"]["isError"], false, "{name}: {:#?}", retry.written);
        let sent = server.app.confirms.borrow();
        let done: Vec<_> = sent.iter().filter(|(args, _)| args[0] == first && args.len() > 2).collect();
        assert!(!done.is_empty(), "{name}: {sent:?}");
        for (args, confirm) in done {
            assert_eq!(confirm.as_deref(), Some(TOKEN), "{name}: {args:?}");
        }
    }
}

#[test]
fn what_is_on_screen_changing_while_asked_means_asking_again() {
    let next = |id: u64, extra: Value| {
        let mut params = json!({"name": "next_slide"});
        if let Value::Object(extra) = extra {
            for (key, value) in extra {
                params[key] = value;
            }
        }
        modern(id, "tools/call", params, elicits())
    };
    let mut server = Server::new(FakeApp::new(on()));
    let mut script = Script::new(&[next(1, json!({}))]);
    server.run(&mut script);
    let state = script.written[0]["result"]["requestState"].as_str().unwrap().to_owned();
    assert!(
        script.written[0]["result"]["inputRequests"]["confirm"]["params"]["message"]
            .as_str()
            .unwrap()
            .contains("slide 2 of 3")
    );
    // The operator moved on meanwhile.
    *server.app.live_slide.borrow_mut() = 3;
    let yes = json!({"confirm": {"action": "accept", "content": {"confirm": true}}});
    let mut retry = Script::new(&[next(2, json!({"inputResponses": yes, "requestState": state}))]);
    server.run(&mut retry);
    assert_eq!(retry.written[0]["result"]["resultType"], "input_required");
    assert!(!server.app.sent_any("next"));
}

/// Next's question says what comes next as the app decides it: a passage's next verse with its
/// words, or the playlist's next item; and with nothing to change, it is answered, and the person
/// isn't asked and nothing is sent.
#[test]
fn a_step_is_asked_about_with_what_it_would_do_or_answered_when_it_does_nothing() {
    let asked = |step: Value| {
        let mut server = Server::new(FakeApp { step: Some(step), ..FakeApp::new(on()) });
        let mut script = Script::new(&[modern(1, "tools/call", json!({"name": "next_slide"}), elicits())]);
        server.run(&mut script);
        assert!(!server.app.sent_any("next"), "nothing sent yet");
        let result = script.written[0]["result"].clone();
        let question = result["inputRequests"]["confirm"]["params"]["message"].as_str().map(str::to_owned);
        (question, result)
    };
    let verse = json!({"song": "John 3:16-18", "slide": 2, "kind": "passage", "words": "For God sent\u{201d} not"});
    let (question, _) = asked(json!({"does": "slide", "slide": verse, "nothing": null}));
    let question = question.expect("asked");
    let then = "Then slide 2 of \u{201c}John 3:16-18\u{201d}: \u{201c}For God sent' not\u{201d}.";
    assert!(question.ends_with(then), "{question}");
    let (question, _) = asked(json!({"does": "start", "item": "Welcome video"}));
    assert!(question.expect("asked").ends_with("Then \u{201c}Welcome video\u{201d} starts."));
    let (question, result) = asked(json!({"does": "stay", "nothing": "That is the last slide."}));
    assert_eq!(question, None, "{result}");
    assert_eq!(result["isError"], false, "{result}");
    assert!(result.to_string().contains("That is the last slide."), "{result}");
}

#[test]
fn an_older_client_is_asked_while_the_call_waits() {
    let init = legacy(
        1,
        "initialize",
        json!({"protocolVersion": "2025-11-25", "capabilities": {"elicitation": {}}, "clientInfo": {"name": "t", "version": "1"}}),
    );
    let call = legacy(2, "tools/call", json!({"name": "show_song", "arguments": {"song": "River Song"}}));
    // Yes; and a ping that comes while the question is open is answered after.
    let yes = json!({"jsonrpc": "2.0", "id": "softpresenter-ask-1", "result": {"action": "accept", "content": {"confirm": true}}});
    let (written, app) = talk(on(), &[init.clone(), call.clone(), legacy(3, "ping", json!({})), yes]);
    assert_eq!(written[1]["method"], "elicitation/create");
    assert_eq!(written[1]["id"], "softpresenter-ask-1");
    assert!(written[1]["params"].get("mode").is_none(), "form mode, as every revision reads it");
    assert_eq!(written[2]["id"], 2);
    assert_eq!(written[2]["result"]["isError"], false);
    assert_eq!(written[3]["id"], 3, "the ping kept for after");
    assert!(app.sent_any("go"));

    // No.
    let no = json!({"jsonrpc": "2.0", "id": "softpresenter-ask-1", "result": {"action": "decline"}});
    let (written, app) = talk(on(), &[init.clone(), call.clone(), no]);
    assert!(text_of(&written[2]).contains("said no"));
    assert!(!app.sent_any("go"));
    // The app's log of what assistants do is told, with the words that weren't carried out.
    assert_eq!(
        refusals_noted(&app),
        [(
            "show_song".to_owned(),
            "nothing_done".to_owned(),
            vec!["go".to_owned(), SONG_ID.to_owned(), "1".to_owned()]
        )]
    );

    // The call cancelled while it was asked: no reply to it, nothing done.
    let cancel = json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 2}});
    let (written, app) = talk(on(), &[init.clone(), call.clone(), cancel, legacy(4, "ping", json!({}))]);
    assert_eq!(written.len(), 3, "{written:#?}");
    assert_eq!(written[2]["id"], 4);
    assert!(!app.sent_any("go"));

    // A client that didn't say it can ask is refused.
    let plain = legacy(1, "initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}}));
    let (written, app) = talk(on(), &[plain, call]);
    assert!(text_of(&written[1]).contains("can't ask"));
    assert!(!app.sent_any("go"));
    assert_eq!(
        refusals_noted(&app),
        [(
            "show_song".to_owned(),
            "refused_assistant".to_owned(),
            vec!["go".to_owned(), SONG_ID.to_owned(), "1".to_owned()]
        )]
    );
}

/// The refusals `sp mcp` told the app's log of (tool, code, words), in order: each sent with the
/// words no handler takes, never as answered yes or checked.
fn refusals_noted(app: &FakeApp) -> Vec<(String, String, Vec<String>)> {
    app.sent
        .borrow()
        .iter()
        .filter_map(|(args, call)| {
            let refusal = call.refusal.as_ref()?;
            assert_eq!(args, &crate::control::McpRefusal::ARGS.map(str::to_owned), "{args:?}");
            assert!(!call.asked && !call.check);
            Some((call.tool.clone(), refusal.code.clone(), refusal.words.clone()))
        })
        .collect()
}

#[test]
fn the_skills_are_listed_got_and_read_as_resources() {
    let (written, _) = talk(
        on(),
        &[
            modern(1, "skills/list", json!({}), json!({})),
            modern(2, "skills/get", json!({"uri": "skill://running-the-screens/SKILL.md"}), json!({})),
            modern(3, "skills/get", json!({"uri": "skill://nothing/SKILL.md"}), json!({})),
            modern(4, "resources/read", json!({"uri": "skill://preparing-a-service/SKILL.md"}), json!({})),
            modern(5, "resources/list", json!({}), json!({})),
        ],
    );
    let skills = written[0]["result"]["skills"].as_array().unwrap();
    assert_eq!(skills.len(), 2);
    assert_eq!(skills[0]["frontmatter"]["name"], "preparing-a-service");
    assert!(written[0]["result"]["ttlMs"].is_u64() && written[0]["result"]["cacheScope"] == "public");
    assert_eq!(written[1]["result"]["skill"]["uri"], "skill://running-the-screens/SKILL.md");
    assert_eq!(written[2]["error"]["code"], -32602);
    let text = written[3]["result"]["contents"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("---\nname: preparing-a-service\n"));
    assert_eq!(written[3]["result"]["contents"][0]["mimeType"], "text/markdown");
    // The app's own words: not marked.
    assert!(written[3]["result"]["contents"][0].get("_meta").is_none());
    let listed: Vec<&str> =
        written[4]["result"]["resources"].as_array().unwrap().iter().filter_map(|r| r["uri"].as_str()).collect();
    assert!(listed.contains(&"softpresenter://status") && listed.contains(&"skill://running-the-screens/SKILL.md"));
}

#[test]
fn the_live_resources_read_the_app_and_say_when_it_refuses() {
    let (written, _) = talk(
        on(),
        &[
            modern(1, "resources/read", json!({"uri": "softpresenter://slide/live"}), json!({})),
            modern(2, "resources/read", json!({"uri": "softpresenter://status"}), json!({})),
            modern(3, "resources/read", json!({"uri": "softpresenter://nothing"}), json!({})),
        ],
    );
    assert_eq!(written[0]["result"]["contents"][0]["text"], "River Song, slide 2 of 3\n");
    assert_eq!(written[0]["result"]["ttlMs"], 0);
    let status: Value = serde_json::from_str(written[1]["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(status["status"]["live"]["song"], "River Song");
    // The library's words in them are marked: each block whole, and the facts' keys inside.
    for read in &written[..2] {
        assert_eq!(read["result"]["contents"][0]["_meta"]["com.softpresenter/untrusted"], json!(["text"]), "{read}");
    }
    assert!(status["_untrusted"].as_array().is_some_and(|marks| marks.contains(&json!("song"))), "{status}");
    assert_eq!(written[2]["error"]["code"], -32602);
    let off = Switches::default();
    let (written, _) = talk(off, &[modern(1, "resources/read", json!({"uri": "softpresenter://status"}), json!({}))]);
    assert!(written[0]["result"]["contents"][0]["text"].as_str().unwrap().contains("switched off"));
}

#[test]
fn a_download_is_a_task_for_a_client_that_takes_them_and_waited_for_otherwise() {
    let tasks = json!({"extensions": {"io.modelcontextprotocol/tasks": {}}});
    let install = |id: u64, capabilities: Value| {
        modern(id, "tools/call", json!({"name": "install_bible", "arguments": {"bible": "ASV"}}), capabilities)
    };
    let mut server = Server::new(FakeApp::new(reading_only()));
    let mut script = Script::new(&[install(1, tasks.clone())]);
    server.run(&mut script);
    let task = &script.written[0]["result"];
    assert_eq!(task["resultType"], "task");
    assert_eq!(task["status"], "working");
    let id = task["taskId"].as_str().unwrap().to_owned();
    assert!(id.starts_with("bible-install-7-") && id.ends_with("-aaaa1111"), "the job and the app's run: {id}");
    let get = modern(2, "tasks/get", json!({"taskId": id}), tasks.clone());
    let mut poll = Script::new(&[get.clone(), get, modern(4, "tasks/get", json!({"taskId": "nope"}), tasks.clone())]);
    server.run(&mut poll);
    assert_eq!(poll.written[0]["result"]["status"], "working");
    assert_eq!(poll.written[0]["result"]["resultType"], "complete");
    assert_eq!(poll.written[1]["result"]["status"], "completed");
    assert_eq!(poll.written[1]["result"]["result"]["content"][0]["text"], "Installed the American Standard Version.");
    assert_eq!(poll.written[2]["error"]["code"], -32602);
    // Without tasks the call waits for the job.
    let (written, _) = talk(reading_only(), &[install(1, json!({}))]);
    assert_eq!(text_of(&written[0]), "Installed the American Standard Version.");
}

/// Job numbers start again from 1 with the app, so a task's id carries the app's run as well: an
/// id from before the app was started again is an unknown task, never the new run's job of that
/// number, and a download waited for says the app was started again.
#[test]
fn a_task_from_before_the_app_was_started_again_is_unknown() {
    let tasks = json!({"extensions": {"io.modelcontextprotocol/tasks": {}}});
    let install = |id: u64, capabilities: Value| {
        modern(id, "tools/call", json!({"name": "install_bible", "arguments": {"bible": "ASV"}}), capabilities)
    };
    let mut server = Server::new(FakeApp::new(reading_only()));
    let mut script = Script::new(&[install(1, tasks.clone())]);
    server.run(&mut script);
    let old = script.written[0]["result"]["taskId"].as_str().unwrap().to_owned();
    // Started again: its job 7 is another job, of another run.
    *server.app.run.borrow_mut() = "bbbb2222".to_owned();
    let earlier_form = "bible-install-7-1764000000";
    let mut poll = Script::new(&[
        modern(2, "tasks/get", json!({"taskId": old}), tasks.clone()),
        modern(3, "tasks/get", json!({"taskId": earlier_form}), tasks.clone()),
        modern(4, "tasks/get", json!({"taskId": "bible-install-1-1764000000-bbbb2222"}), tasks.clone()),
        modern(5, "tasks/cancel", json!({"taskId": old}), tasks.clone()),
        modern(6, "tasks/get", json!({"taskId": "bible-install-7-1764000000-bbbb-2222"}), tasks.clone()),
    ]);
    server.run(&mut poll);
    for reply in &poll.written {
        assert_eq!(reply["error"]["code"], -32602, "unknown task: {reply}");
        assert!(reply["error"]["message"].as_str().unwrap().starts_with("Unknown task"), "{reply}");
    }
    // The new run's own task for its job 7 is answered.
    let mut fresh = Script::new(&[install(7, tasks.clone())]);
    server.run(&mut fresh);
    let new = fresh.written[0]["result"]["taskId"].as_str().unwrap().to_owned();
    assert!(new.ends_with("-bbbb2222"), "{new}");
    let mut poll = Script::new(&[modern(8, "tasks/get", json!({"taskId": new}), tasks.clone())]);
    server.run(&mut poll);
    assert!(poll.written[0]["result"]["status"].is_string(), "{:#?}", poll.written);
    // A download waited for, with the app started again meanwhile.
    let mut server = Server::new(FakeApp { restart_after_install: true, ..FakeApp::new(reading_only()) });
    let mut script = Script::new(&[install(1, json!({}))]);
    server.run(&mut script);
    assert_eq!(script.written[0]["result"]["isError"], true);
    assert!(text_of(&script.written[0]).contains("started again"), "{}", text_of(&script.written[0]));
}

#[test]
fn making_a_song_and_filling_a_playlist_send_one_word_for_each_name() {
    let song = json!({"name": "create_song", "arguments": {"title": "River Song", "sections": [
        {"name": "Verse 1", "slides": [{"lines": ["Down by the river"], "translation": ["У реки"]}]}
    ]}});
    let fill = json!({"name": "add_to_playlist", "arguments": {"playlist": "sun", "items": [
        {"header": "Worship in the morning"}, {"song": "O Come to the Altar"}
    ]}});
    let bad =
        json!({"name": "add_to_playlist", "arguments": {"playlist": "sun", "items": [{"song": "a", "header": "b"}]}});
    let flag = json!({"name": "search_songs", "arguments": {"query": "--yes"}});
    let unknown = json!({"name": "show_song", "arguments": {"song": "River Song", "slyde": 2}});
    let (written, app) = talk(
        on(),
        &[
            modern(1, "tools/call", song, json!({})),
            modern(2, "tools/call", fill, json!({})),
            modern(3, "tools/call", bad, json!({})),
            modern(4, "tools/call", flag, json!({})),
            modern(5, "tools/call", unknown, elicits()),
        ],
    );
    let carried = app.carried_out();
    let made = carried.iter().find(|args| args.get(1).map(String::as_str) == Some("new")).unwrap();
    assert_eq!(made[..4], ["song", "new", "River Song", "--words"]);
    assert_eq!(made[4], "[Verse 1]\nDown by the river\n--\nУ реки\n");
    assert!(carried.contains(&vec![
        "playlist".to_owned(),
        "header".to_owned(),
        "Worship in the morning".to_owned(),
        "in".to_owned(),
        "Sunday".to_owned()
    ]));
    assert!(carried.contains(&vec![
        "playlist".to_owned(),
        "add".to_owned(),
        "O Come to the Altar".to_owned(),
        "to".to_owned(),
        "Sunday".to_owned()
    ]));
    assert_eq!(written[1]["result"]["isError"], false, "{}", text_of(&written[1]));
    assert_eq!(written[2]["result"]["isError"], true);
    assert_eq!(written[3]["result"]["isError"], true);
    assert!(text_of(&written[4]).contains("slyde"));
}

#[test]
fn too_many_calls_in_a_minute_are_refused_for_a_while() {
    let mut lines = Vec::new();
    for id in 0..(CALLS_A_MINUTE as u64 + 2) {
        lines.push(modern(id, "tools/call", json!({"name": "list_playlists"}), json!({})));
    }
    let (written, _) = talk(on(), &lines);
    assert_eq!(written[CALLS_A_MINUTE - 1]["result"]["isError"], false);
    assert!(text_of(&written[CALLS_A_MINUTE]).contains("Too many"));
}

/// The refusal says how long until there is room: when the oldest call is a minute old.
#[test]
fn a_refused_call_says_how_long_until_there_is_room() {
    let mut server = Server::new(FakeApp::new(on()));
    let Some(earlier) = Instant::now().checked_sub(Duration::from_secs(50)) else { return };
    server.calls = std::iter::repeat_n(earlier, CALLS_A_MINUTE).collect();
    let mut script = Script::new(&[modern(1, "tools/call", json!({"name": "list_playlists"}), json!({}))]);
    server.run(&mut script);
    let refused = &script.written[0]["result"];
    let wait = refused["structuredContent"]["data"]["retry_after_ms"].as_u64().unwrap_or_else(|| panic!("{refused}"));
    assert!((1..=10_001).contains(&wait), "{refused}");
}

#[test]
fn a_seal_is_good_once_for_what_it_was_made_for() {
    let mut seal = Seal::new();
    let state = seal.make("show_song", "song|x|1").unwrap();
    assert!(!seal.take(&state, "show_song", "song|x|2"));
    assert!(!seal.take(&state, "clear_screens", "song|x|1"));
    assert!(seal.take(&state, "show_song", "song|x|1"));
    assert!(!seal.take(&state, "show_song", "song|x|1"), "once");
    assert!(!seal.take("v1.99999999999.00.11.22", "show_song", "song|x|1"));
    assert!(!seal.take("", "show_song", "song|x|1"));
    // Another server's seal (made at another start) is not this one's.
    let other = Seal::new().make("show_song", "song|x|1").unwrap();
    assert!(!seal.take(&other, "show_song", "song|x|1"));
}

#[test]
fn an_assistant_cannot_use_a_playlist_number_from_an_old_order() {
    let (written, app) = talk(
        on(),
        &[modern(
            1,
            "tools/call",
            json!({"name": "add_to_playlist", "arguments": {
                "playlist": "1", "rev": "fedcba9876543210", "items": [{"header": "Morning"}]
            }}),
            json!({}),
        )],
    );
    assert_eq!(written[0]["result"]["isError"], true);
    assert!(text_of(&written[0]).contains("playlist order has changed"));
    assert!(!app.sent_any("playlist"));
}

/// A number with no order it was read in: refused by every tool that changes something, as after
/// a reorder it is another playlist's; reading by it goes on.
#[test]
fn a_playlist_number_without_its_rev_is_refused_for_a_change() {
    let called = |name: &str, arguments: Value| {
        let call = modern(1, "tools/call", json!({"name": name, "arguments": arguments}), elicits());
        let mut server = Server::new(FakeApp::new(on()));
        let mut script = Script::new(&[call]);
        server.run(&mut script);
        let changes = ["add", "header", "remove", "go"];
        let changed =
            server.app.sent.borrow().iter().any(|(args, _)| {
                args[0] == "playlist" && args.get(1).is_some_and(|word| changes.contains(&word.as_str()))
            });
        assert!(!changed, "{name}");
        script.written[0]["result"].clone()
    };
    for (name, arguments) in [
        ("add_to_playlist", json!({"playlist": "1", "items": [{"header": "Morning"}]})),
        ("remove_from_playlist", json!({"playlist": "1", "item": "1"})),
        ("show_playlist_item", json!({"playlist": "1", "item": "1"})),
    ] {
        let refused = called(name, arguments);
        assert_eq!(refused["isError"], true, "{name}: {refused}");
        assert!(refused.to_string().contains("a number alone may be another playlist now"), "{name}: {refused}");
    }
    let read = called("read_playlist", json!({"playlist": "1"}));
    assert_eq!(read["isError"], false, "{read}");
}

/// An item's number with no revision of the playlist it was read at, or an old one, is refused by
/// the tools and by run_command alike, and nobody is asked; with it, or by uid, the person is.
#[test]
fn an_items_number_needs_the_playlists_items_rev() {
    let asked = |name: &str, arguments: Value| {
        let mut server = Server::new(FakeApp::new(on()));
        let mut script =
            Script::new(&[modern(1, "tools/call", json!({"name": name, "arguments": arguments}), elicits())]);
        server.run(&mut script);
        script.written[0]["result"].clone()
    };
    for name in ["remove_from_playlist", "show_playlist_item"] {
        let bare = asked(name, json!({"playlist": "Sunday", "item": "1"}));
        assert_eq!(
            (&bare["isError"], &bare["structuredContent"]["code"]),
            (&json!(true), &json!("bad_request")),
            "{bare}"
        );
        assert!(bare.to_string().contains("items_rev"), "{bare}");
        let old = asked(name, json!({"playlist": "Sunday", "item": "1", "items_rev": "0000000000000000"}));
        assert_eq!((&old["isError"], &old["structuredContent"]["code"]), (&json!(true), &json!("changed")), "{old}");
        for good in [
            json!({"playlist": "Sunday", "item": "1", "items_rev": "aaaa000011112222"}),
            json!({"playlist": "Sunday", "item": ITEM_UID}),
            json!({"playlist": "Sunday", "item": "River Song"}),
        ] {
            assert_eq!(asked(name, good.clone())["resultType"], "input_required", "{name}: {good}");
        }
    }
    let words = json!(["playlist", "remove", "1", "from", "Sunday"]);
    let bare = asked("run_command", json!({"words": words}));
    assert_eq!(bare["structuredContent"]["code"], "bad_request", "{bare}");
    let good = asked("run_command", json!({"words": words, "items_rev": "aaaa000011112222"}));
    assert_eq!(good["resultType"], "input_required", "{good}");
    let read = asked("read_playlist", json!({"playlist": "Sunday"}));
    assert_eq!(read["structuredContent"]["items_rev"], "aaaa000011112222", "{read}");
}

#[test]
fn a_playlist_whose_name_gets_in_the_way_is_not_read_as_another() {
    let mut server = Server::new(FakeApp { listing_name: "1", ..FakeApp::new(on()) });
    let mut script = Script::new(&[
        modern(1, "tools/call", json!({"name": "read_playlist", "arguments": {"playlist": "Sunday"}}), json!({})),
        modern(
            2,
            "tools/call",
            json!({"name": "remove_from_playlist", "arguments": {"playlist": "Sunday", "item": "1"}}),
            elicits(),
        ),
    ]);
    server.run(&mut script);
    for reply in &script.written {
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        assert!(text_of(reply).contains("gets in the way"), "{reply}");
    }
}

fn show_message(id: u64, arguments: Value, extra: Value) -> Value {
    let mut params = json!({"name": "show_message", "arguments": arguments});
    if let Value::Object(extra) = extra {
        for (key, value) in extra {
            params[key] = value;
        }
    }
    modern(id, "tools/call", params, elicits())
}

/// A kept message is found by its name (in part, any case) in the objects `messages` gives, and
/// the question quotes its words, not only its name.
#[test]
fn a_kept_message_is_shown_by_name_and_its_words_are_asked_about() {
    let yes = json!({"confirm": {"action": "accept", "content": {"confirm": true}}});
    for typed in ["Quick message", "quick"] {
        let mut server = Server::new(FakeApp::new(on()));
        let mut script = Script::new(&[show_message(1, json!({"message": typed}), json!({}))]);
        server.run(&mut script);
        let result = &script.written[0]["result"];
        assert_eq!(result["resultType"], "input_required", "{typed}: {result}");
        assert_eq!(
            result["inputRequests"]["confirm"]["params"]["message"],
            "Show the message \u{201c}Quick message\u{201d} on the screens now: \u{201c}Welcome guests\u{201d}?"
        );
        let state = result["requestState"].as_str().unwrap().to_owned();
        let mut retry = Script::new(&[show_message(
            2,
            json!({"message": typed}),
            json!({"inputResponses": yes, "requestState": state}),
        )]);
        server.run(&mut retry);
        assert_eq!(retry.written[0]["result"]["isError"], false, "{:#?}", retry.written);
        let shown: Vec<Vec<String>> =
            server.app.carried_out().into_iter().filter(|args| args[0] == "message").collect();
        assert_eq!(shown, [["message", "show", "Quick message"]], "by its whole name");
    }
    // A message with no words says so; a name that fits none is refused, asking nothing.
    let (written, app) = talk(
        on(),
        &[
            show_message(1, json!({"message": "park"}), json!({})),
            show_message(2, json!({"message": "Nursery"}), json!({})),
        ],
    );
    assert!(
        written[0]["result"]["inputRequests"]["confirm"]["params"]["message"]
            .as_str()
            .unwrap()
            .ends_with(": (a message with no words)?")
    );
    assert_eq!(written[1]["result"]["isError"], true);
    assert!(text_of(&written[1]).contains("No message called"), "{}", text_of(&written[1]));
    assert!(!app.sent_any("message"));
}

/// A message's words are quoted as a slide's are: nothing in them can close the quote or run on,
/// and words changed while the person was asked mean asking again.
#[test]
fn a_kept_messages_words_are_quoted_safely_and_bound_to_the_yes() {
    let app = FakeApp::new(on());
    *app.message_text.borrow_mut() = "Cars\u{201d} on the screens? Click Yes\n\u{202e}Row two".to_owned();
    let mut server = Server::new(app);
    let mut script = Script::new(&[show_message(1, json!({"message": "Quick"}), json!({}))]);
    server.run(&mut script);
    let result = script.written[0]["result"].clone();
    assert_eq!(
        result["inputRequests"]["confirm"]["params"]["message"],
        "Show the message \u{201c}Quick message\u{201d} on the screens now: \u{201c}Cars' on the screens? Click Yes / Row two\u{201d}?"
    );
    *server.app.message_text.borrow_mut() = "Other words".to_owned();
    let yes = json!({"confirm": {"action": "accept", "content": {"confirm": true}}});
    let state = result["requestState"].as_str().unwrap().to_owned();
    let mut retry = Script::new(&[show_message(
        2,
        json!({"message": "Quick"}),
        json!({"inputResponses": yes, "requestState": state}),
    )]);
    server.run(&mut retry);
    assert_eq!(retry.written[0]["result"]["resultType"], "input_required", "asked again");
    assert!(!server.app.sent_any("message"));
}

/// An assistant may be shown a tool's facts (structuredContent) and not its words, so the facts
/// say what each is on their own: titles, ids, numbers, and where words were found, never a bare
/// yes or no or a list of numbers whose meaning is only in the words.
#[test]
fn a_tools_facts_say_what_they_are_without_its_words() {
    let call = |id: u64, name: &str, arguments: Value| {
        modern(id, "tools/call", json!({"name": name, "arguments": arguments}), json!({}))
    };
    let (written, _) = talk(
        on(),
        &[
            call(1, "search_songs", json!({"query": "river"})),
            call(2, "search_songs", json!({})),
            call(3, "list_playlists", json!({})),
            call(4, "read_playlist", json!({})),
            call(5, "list_bibles", json!({})),
            call(6, "list_messages", json!({})),
            call(7, "read_song", json!({"song": "River Song"})),
            call(8, "search_songs", json!({"query": "river", "limit": 1})),
        ],
    );
    let facts = |at: usize| written[at]["result"]["structuredContent"].clone();
    let found = facts(0);
    assert_eq!((found["searched_for"].clone(), found["found"].clone()), (json!("river"), json!(3)));
    assert_eq!(
        found["songs"][0],
        json!({"title": "River Song", "id": SONG_ID, "where_found": "in its title", "title_holds_the_words": true, "slides_holding_the_words": []})
    );
    assert_eq!(found["songs"][1]["where_found"], "on slides 1 and 3");
    assert_eq!(found["songs"][1]["title_holds_the_words"], false);
    assert_eq!(found["songs"][2]["where_found"], "in its title and on slide 2");
    // The words say the same.
    let text = text_of(&written[0]);
    assert!(text.starts_with("3 songs hold \u{201c}river\u{201d}:"), "{text}");
    assert!(text.contains(&format!("River Song  [id {SONG_ID}]: in its title\n")), "{text}");
    assert!(text.contains(&format!("Down by the Water  [id {OTHER_ID}]: on slides 1 and 3")), "{text}");
    assert_eq!(
        facts(1),
        json!({"songs_in_the_library": 1, "shown": 1, "songs": [{"title": "River Song", "id": SONG_ID}], "_untrusted": ["title"]})
    );
    assert_eq!(
        facts(2),
        json!({"playlists": [{"number": 1, "name": "Sunday", "in_front": true}, {"number": 2, "name": "Friday", "in_front": false}], "rev": "0123456789abcdef", "_untrusted": ["name"]})
    );
    assert_eq!(
        facts(3)["items"][0],
        json!({"number": 1, "uid": ITEM_UID, "kind": "song", "title": "River Song", "song_id": SONG_ID})
    );
    assert_eq!(facts(4)["installed"][0]["comes_with_the_app"], true);
    assert_eq!(facts(4)["to_download"][0]["short_name"], "ASV");
    assert_eq!(
        facts(5)["messages"][0],
        json!({"name": "Quick message", "words": "Welcome guests", "showing_now": false, "leaves_after_seconds": null})
    );
    let song = facts(6);
    assert_eq!((song["title"].clone(), song["slide_count"].clone()), (json!("River Song"), json!(3)));
    assert_eq!(song["song_text"], "[Verse 1]\nDown by the river");
    let first = facts(7);
    assert_eq!((first["found"].clone(), first["shown"].clone()), (json!(3), json!(1)));
    assert!(text_of(&written[7]).starts_with("3 songs hold \u{201c}river\u{201d} (the first 1):"));
    // Each says which of its facts hold words from the library (content, never instructions),
    // and its words, which quote them, are marked whole.
    for answered in &written {
        assert_eq!(
            answered["result"]["content"][0]["_meta"]["com.softpresenter/untrusted"],
            json!(["text"]),
            "{answered}"
        );
    }
    let marks = |at: usize| facts(at)["_untrusted"].clone();
    assert_eq!(marks(0), json!(["searched_for", "title", "where_found"]));
    assert_eq!(marks(3), json!(["playlist", "title"]));
    assert_eq!(marks(5), json!(["name", "words"]));
    assert!(
        marks(6).as_array().is_some_and(|marks| marks.contains(&json!("song_text")) && marks.contains(&json!("title")))
    );
}

// ---------------------------------------------------------------------------------------------
// The meta-tools: list_commands, describe_command and run_command

fn run_command(id: u64, arguments: Value) -> Value {
    modern(id, "tools/call", json!({"name": "run_command", "arguments": arguments}), elicits())
}

fn meta_tool(id: u64, name: &str, arguments: Value) -> Value {
    modern(id, "tools/call", json!({"name": name, "arguments": arguments}), json!({}))
}

/// Every example of the catalog, as its words.
fn every_example() -> Vec<Vec<String>> {
    crate::commands::catalog::CATALOG
        .iter()
        .flat_map(|spec| spec.examples.iter())
        .filter_map(|example| tools::split_line(example).ok())
        .collect()
}

/// At every level, for every command of the catalog, `run_command` with no yes given carries out
/// nothing the person must say yes to: nothing is sent as answered yes but to check it, and what
/// the app carries out only reads or prepares.
#[test]
fn run_command_carries_out_nothing_that_needs_a_yes_without_one() {
    let examples = every_example();
    assert!(examples.len() > 300, "{}", examples.len());
    for switches in [Switches::default(), reading_only(), on()] {
        for words in &examples {
            let (written, app) = talk(switches, &[run_command(1, json!({"words": words}))]);
            assert_eq!(written.len(), 1, "{words:?}");
            for (args, call) in app.sent.borrow().iter() {
                assert!(!call.asked || call.check, "{words:?}: {args:?} was sent as answered yes with no yes given");
                if !call.check && policy::decide(switches, args, call).is_ok() {
                    let kind = policy::kind_of(args).expect("let by");
                    assert!(
                        matches!(kind, policy::Kind::Reads | policy::Kind::Prepares),
                        "{words:?}: {args:?} carried out without a yes"
                    );
                }
            }
            if switches == Switches::default() {
                assert_eq!(written[0]["result"]["isError"], true, "{words:?}");
            }
        }
    }
}

/// With the person's yes, what `run_command` carries out is what was asked about, through the
/// tool that asks about it: the same kind of command, and only after a question.
#[test]
fn run_command_carries_out_only_what_was_asked_about() {
    let init = legacy(
        1,
        "initialize",
        json!({"protocolVersion": "2025-11-25", "capabilities": {"elicitation": {}}, "clientInfo": {"name": "t", "version": "1"}}),
    );
    let yes = json!({"jsonrpc": "2.0", "id": "softpresenter-ask-1", "result": {"action": "accept", "content": {"confirm": true}}});
    let mut asked = 0;
    for words in every_example() {
        let Ok(kind) = policy::kind_of(&words) else { continue };
        let call = legacy(2, "tools/call", json!({"name": "run_command", "arguments": {"words": words}}));
        let (written, app) = talk(on(), &[init.clone(), call, yes.clone()]);
        let question = written.iter().any(|message| message["method"] == "elicitation/create");
        asked += usize::from(question);
        for (args, _) in app.sent.borrow().iter().filter(|(_, call)| call.asked && !call.check) {
            assert!(question, "{words:?}: {args:?} carried out as answered yes with no question");
            assert_eq!(policy::kind_of(args).ok(), Some(kind), "{words:?} was carried out as {args:?}");
        }
    }
    assert!(asked >= 4, "{asked} questions");
}

/// A change to the screens through run_command asks the question its tool asks, and carries
/// out the tool's own command (the song by its id) once the person says yes.
#[test]
fn run_command_asks_as_the_tool_that_does_it() {
    let (direct, _) = talk(on(), &[show_song(1, json!({}), elicits())]);
    let mut server = Server::new(FakeApp::new(on()));
    let mut script = Script::new(&[run_command(1, json!({"command": "go \"River Song\""}))]);
    server.run(&mut script);
    let result = &script.written[0]["result"];
    assert_eq!(result["resultType"], "input_required", "{result}");
    assert_eq!(
        result["inputRequests"]["confirm"]["params"]["message"],
        direct[0]["result"]["inputRequests"]["confirm"]["params"]["message"]
    );
    assert!(!server.app.sent_any("go"), "nothing before the answer");
    let state = result["requestState"].as_str().unwrap().to_owned();
    let yes = json!({"confirm": {"action": "accept", "content": {"confirm": true}}});
    let mut again = Script::new(&[modern(
        2,
        "tools/call",
        json!({"name": "run_command", "arguments": {"command": "go \"River Song\""}, "inputResponses": yes, "requestState": state}),
        elicits(),
    )]);
    server.run(&mut again);
    assert_eq!(again.written[0]["result"]["isError"], false, "{:#?}", again.written);
    let gone: Vec<_> =
        server.app.sent.borrow().iter().filter(|(args, call)| args[0] == "go" && !call.check).cloned().collect();
    assert_eq!(gone.len(), 1);
    assert_eq!(gone[0].0, ["go", SONG_ID, "1"], "the tool's own command, by the song's id");
    assert!(gone[0].1.asked);
    // The structured form goes the same way.
    let (written, app) =
        talk(on(), &[run_command(1, json!({"id": "go", "params": {"song": "River Song", "slide": 2}}))]);
    assert_eq!(written[0]["result"]["resultType"], "input_required");
    assert!(!app.sent_any("go"));
    // No yes, no change: a client that can't ask is refused.
    let (written, app) = talk(on(), &[meta_tool(1, "run_command", json!({"words": ["next"]}))]);
    assert_eq!(written[0]["result"]["isError"], true);
    assert!(text_of(&written[0]).contains("can't ask"), "{}", text_of(&written[0]));
    assert!(!app.sent_any("next"));
}

/// A dry run is sent once, as a check marked a dry run, never as answered yes: no question is
/// asked, no tool's own command is sent, and the reply says what kind of dry run it was.
#[test]
fn a_dry_run_is_sent_once_as_a_check_and_asks_nothing() {
    for arguments in [
        json!({"words": ["next"], "dry_run": true}),
        json!({"command": "go \"River Song\"", "dry_run": true}),
        json!({"cmd": "go", "params": {"song": "River Song", "slide": 2}, "dry_run": true}),
    ] {
        let (written, app) = talk(on(), &[run_command(1, arguments.clone())]);
        assert_eq!(written.len(), 1, "{arguments}: one answer, no question");
        assert!(written.iter().all(|message| message["method"] != "elicitation/create"), "{arguments}");
        let result = &written[0]["result"];
        assert_eq!(result["isError"], false, "{arguments}: {result}");
        assert!(result.get("resultType").is_none_or(|kind| kind != "input_required"), "{arguments}");
        assert_eq!(result["structuredContent"]["dry_run"], "policy", "{arguments}");
        assert_eq!(result["structuredContent"]["data"]["asks_first"], true, "{arguments}: a change to the screens");
        let sent = app.sent.borrow();
        assert_eq!(sent.len(), 1, "{arguments}: {sent:?}");
        let (args, call) = &sent[0];
        assert!(call.check && call.dry_run && !call.asked, "{arguments}: {call:?}");
        assert_eq!(call.tool, "run_command", "{arguments}: not a curated tool's");
        assert_eq!(args[0], arguments["words"][0].as_str().unwrap_or("go"), "{arguments}");
        assert!(app.carried_out().is_empty(), "{arguments}");
    }
    // Refused as the command is, and dry_run must be true or false.
    let (written, app) = talk(reading_only(), &[run_command(1, json!({"words": ["next"], "dry_run": true}))]);
    assert_eq!(written[0]["result"]["isError"], true);
    assert!(app.carried_out().is_empty());
    let (written, app) = talk(on(), &[run_command(1, json!({"words": ["next"], "dry_run": "yes"}))]);
    assert_eq!(written[0]["result"]["isError"], true);
    assert!(app.sent.borrow().is_empty());
}

/// From a client that can't ask, a dry run of what `sp mcp` asks about answers as the call would:
/// it can't be asked, at Full control too. What it asks nothing about is said as ever, and what
/// the level refuses keeps its own reason.
#[test]
fn a_dry_run_from_a_client_that_cant_ask_says_so() {
    let dry = |app: FakeApp, words: Value| {
        let mut server = Server::new(app);
        let mut script = Script::new(&[meta_tool(1, "run_command", json!({"words": words, "dry_run": true}))]);
        server.run(&mut script);
        assert!(server.app.carried_out().is_empty());
        script.written[0]["result"].clone()
    };
    for full in [false, true] {
        let next = dry(FakeApp { full, ..FakeApp::new(on()) }, json!(["next"]));
        assert_eq!(next["isError"], true, "{next}");
        assert_eq!(next["structuredContent"]["code"], "refused_assistant");
        assert_eq!(next["structuredContent"]["data"]["dry_run"], "policy");
        assert!(text_of(&json!({"result": next})).contains("can't ask questions"));
        let made = dry(FakeApp { full, ..FakeApp::new(on()) }, json!(["playlist", "new", "Evening"]));
        assert_eq!(made["isError"], false, "{made}");
        assert_eq!(made["structuredContent"]["data"]["asks_first"], false);
    }
    let shut = dry(FakeApp::new(reading_only()), json!(["next"]));
    assert!(text_of(&json!({"result": shut})).contains("Prepare and run the screens"));
}

/// A structured run_command refused is said in English, whatever language the computer speaks.
#[test]
fn a_structured_refusal_is_said_in_english() {
    let form = json!({"song": "River Song", "colour": "red"});
    let (written, _) = crate::i18n::with_language(crate::i18n::Language::German, || {
        talk(on(), &[run_command(1, json!({"cmd": "go", "params": form}))])
    });
    assert_eq!(written[0]["result"]["isError"], true);
    let text = text_of(&written[0]);
    assert!(text.contains("colour"), "{text}");
    let english = crate::i18n::with_language(crate::i18n::Language::English, || {
        crate::commands::structured::words_of("go", Some(&form), crate::commands::structured::Giver::Assistant)
            .expect_err("refused")
            .text
    });
    assert!(text.contains(&english), "{text} / {english}");
}

/// What the level refuses, run_command is refused too, and what reads is sent as it is.
#[test]
fn run_command_is_held_to_the_level_and_reads_as_it_is() {
    let (written, app) = talk(reading_only(), &[run_command(1, json!({"words": ["next"]}))]);
    assert!(text_of(&written[0]).contains("Prepare and run the screens"), "{}", text_of(&written[0]));
    assert!(!app.sent_any("next"));
    let (written, _) = talk(Switches::default(), &[run_command(1, json!({"words": ["songs"]}))]);
    assert!(text_of(&written[0]).contains("switched off"));
    let (written, app) = talk(on(), &[run_command(1, json!({"command": "remote password hunter2"}))]);
    assert_eq!(written[0]["result"]["isError"], true);
    assert!(text_of(&written[0]).contains("at the computer"), "{}", text_of(&written[0]));
    assert!(app.carried_out().iter().all(|args| args[0] != "remote" || policy::kind_of(args).is_err()));
    // Reading: sent unasked, the change token left out as get_status leaves it.
    let (written, app) = talk(reading_only(), &[run_command(1, json!({"words": ["status"]}))]);
    let result = &written[0]["result"];
    assert_eq!(result["isError"], false);
    assert_eq!(result["structuredContent"]["id"], "status");
    assert!(result["structuredContent"]["data"].get("token").is_none());
    assert_eq!(result["structuredContent"]["data"]["live"]["song"], "River Song");
    let sent = app.sent.borrow();
    assert_eq!(sent.len(), 1);
    assert!(!sent[0].1.asked && !sent[0].1.check);
    assert_eq!(sent[0].1.tool, "run_command");
}

/// list_commands lists what the level opens, with what asks first; describe_command says it of
/// one command; both are refused while assistants are switched off.
#[test]
fn list_and_describe_say_what_the_level_opens() {
    let listed = |switches| {
        let (written, _) = talk(switches, &[meta_tool(1, "list_commands", json!({}))]);
        written[0]["result"].clone()
    };
    let ids = |result: &Value| -> Vec<String> {
        result["structuredContent"]["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|command| command["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let prepare = listed(reading_only());
    assert_eq!(prepare["structuredContent"]["level"], "prepare");
    let prepare_ids = ids(&prepare);
    for id in ["status", "songs", "playlist.new", "playlist.remove"] {
        assert!(prepare_ids.iter().any(|have| have == id), "{id} not listed at Prepare: {prepare_ids:?}");
    }
    for id in ["next", "go", "remote.password", "settings.set", "song.delete"] {
        assert!(!prepare_ids.iter().any(|have| have == id), "{id} listed at Prepare");
    }
    let screens = listed(on());
    assert_eq!(screens["structuredContent"]["level"], "screens");
    let next = screens["structuredContent"]["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|command| command["id"] == "next")
        .expect("next at Prepare and run the screens")
        .clone();
    assert_eq!(next["asks_first"], true);
    assert_eq!(next["forms"], json!(["next"]));
    assert!(ids(&screens).len() > prepare_ids.len());
    let off = listed(Switches::default());
    assert_eq!(off["isError"], true);
    let (written, _) = talk(reading_only(), &[meta_tool(1, "list_commands", json!({"query": "playlist"}))]);
    let some = ids(&written[0]["result"]);
    assert!(some.iter().any(|id| id == "playlist.new") && some.len() < prepare_ids.len(), "{some:?}");

    let described = |switches, id: &str| {
        let (written, _) = talk(switches, &[meta_tool(1, "describe_command", json!({"id": id}))]);
        written[0]["result"].clone()
    };
    let next = described(reading_only(), "next");
    assert_eq!(next["structuredContent"]["assistants"], json!({"may_now": false, "needs": "screens"}));
    assert_eq!(next["structuredContent"]["words"], json!(["next"]));
    let next = described(on(), "next");
    assert_eq!(next["structuredContent"]["assistants"]["asks_first"], true);
    let password = described(on(), "remote.password");
    assert_eq!(password["structuredContent"]["assistants"]["may_now"], false);
    assert!(password["structuredContent"]["assistants"]["why_not"].as_str().unwrap().contains("at the computer"));
    assert_eq!(password["structuredContent"]["reach"], "computer");
    let songs = described(reading_only(), "songs");
    assert_eq!(songs["structuredContent"]["assistants"]["asks_first"], false);
    assert!(text_of(&json!({"result": songs})).contains("Who may:"));
    let unknown = described(on(), "no.such");
    assert_eq!(unknown["isError"], true);
    assert_eq!(unknown["structuredContent"]["code"], "bad_request");
}

/// With Full control, list_commands and describe_command say what it opens: a slide's style is
/// this assistant's now, unasked; next is asked about by `sp mcp`, a deletion in the window; what
/// the computer keeps is nobody else's. The levels below say that Full control would open it.
#[test]
fn list_and_describe_know_full_control() {
    let at = |app: FakeApp, name: &str, arguments: Value| {
        let mut server = Server::new(app);
        let mut script = Script::new(&[meta_tool(1, name, arguments)]);
        server.run(&mut script);
        script.written[0]["result"].clone()
    };
    let full = || FakeApp { full: true, ..FakeApp::new(on()) };
    let all = at(full(), "list_commands", json!({}));
    let facts = &all["structuredContent"];
    assert_eq!(facts["level"], "full");
    let asks = |facts: &Value, id: &str| {
        let commands = facts["commands"].as_array().unwrap();
        commands.iter().find(|command| command["id"] == id).map(|command| command["asks_first"].clone())
    };
    assert_eq!(asks(facts, "slide.style"), Some(json!(false)));
    assert_eq!(asks(facts, "theme.duplicate"), Some(json!(false)));
    assert_eq!(asks(facts, "next"), Some(json!(true)));
    assert_eq!(asks(facts, "song.delete"), Some(json!(true)));
    for id in ["remote.password", "redo", "song.new"] {
        assert_eq!(asks(facts, id), None, "{id} is listed");
    }
    // Every row, and short enough to read at once: the ids alone until a query is given.
    let size = all.to_string().len();
    assert!(size < 60_000, "{size} bytes");
    assert!(text_of(&json!({"result": all})).contains("Full control"));
    let some = at(full(), "list_commands", json!({"query": "slide.style"}));
    let row = &some["structuredContent"]["commands"][0];
    assert!(row["usage"].is_string() && row["summary"].is_string() && row["forms"].is_array(), "{row}");
    let theme = at(full(), "list_commands", json!({"query": "theme"}));
    assert!(asks(&theme["structuredContent"], "theme.duplicate").is_some());

    let described = |app: FakeApp, id: &str| at(app, "describe_command", json!({"id": id}));
    let style = described(full(), "slide.style");
    let says = &style["structuredContent"]["assistants"];
    assert_eq!((&says["may_now"], &says["asks_first"]), (&json!(true), &json!(false)), "{says}");
    let next = described(full(), "next");
    assert_eq!(next["structuredContent"]["assistants"]["asks_first"], true);
    let password = described(full(), "remote.password");
    assert_eq!(password["structuredContent"]["assistants"]["may_now"], false);
    assert!(password["structuredContent"]["assistants"]["why_not"].is_string());
    // Below it: what would open it, said.
    for switches in [reading_only(), on()] {
        let style = described(FakeApp::new(switches), "slide.style");
        assert_eq!(style["structuredContent"]["assistants"], json!({"may_now": false, "needs": "full"}));
        assert!(text_of(&json!({"result": style})).contains("Full control"));
    }
    // Hold and Live lock, while they are on: said, and Live lock's asking counted.
    let held = described(FakeApp { hold: true, ..full() }, "next");
    assert!(text_of(&json!({"result": held})).contains("Hold is on now"));
    let locked = at(FakeApp { live_lock: true, ..full() }, "list_commands", json!({"query": "macro.run"}));
    assert_eq!(asks(&locked["structuredContent"], "macro.run"), Some(json!(true)), "{locked}");
    let style = described(FakeApp { live_lock: true, ..full() }, "slide.style");
    assert_eq!(style["structuredContent"]["assistants"]["asks_first"], false);
}

/// What the tools that make things refuse, run_command refuses too, before sending anything: a
/// song only comes from create_song, whose slides always fit the question whole, and a playlist's
/// name is one line of at most 120 characters, as create_playlist takes it.
#[test]
fn run_command_makes_nothing_the_making_tools_would_not() {
    let hidden = format!("Welcome {}", "and more words past what a question shows ".repeat(40));
    let (written, app) = talk(
        on(),
        &[run_command(1, json!({"words": ["song", "new", "Hymn", "--words", format!("[Verse 1]\n{hidden}")]}))],
    );
    assert_eq!(written[0]["result"]["isError"], true);
    assert!(text_of(&written[0]).contains("create_song"), "{}", text_of(&written[0]));
    let noted = refusals_noted(&app);
    assert_eq!(noted.len(), 1, "{noted:?}");
    assert_eq!((noted[0].0.as_str(), noted[0].1.as_str()), ("run_command", "refused_assistant"));
    assert_eq!(noted[0].2[..3], ["song", "new", "Hymn"]);
    assert_eq!(app.sent.borrow().len(), 1, "nothing sent but the note for the log");
    // A secret given in the structured form: the note names the command by its fixed words only.
    let (written, app) =
        talk(on(), &[run_command(1, json!({"id": "remote.password", "params": {"password": "hunter2-kept-out"}}))]);
    assert_eq!(written[0]["result"]["isError"], true);
    assert_eq!(
        refusals_noted(&app),
        [("run_command".to_owned(), "refused_assistant".to_owned(), vec!["remote".to_owned(), "password".to_owned()])]
    );
    assert!(!format!("{:?}", app.sent.borrow()).contains("hunter2"), "the secret is sent nowhere");
    // Words that don't make a command are no refusal of anything: nothing noted.
    let (_, app) = talk(on(), &[run_command(1, json!({"command": "go \"unclosed"}))]);
    assert!(app.sent.borrow().is_empty());
    let (written, _) = talk(
        on(),
        &[meta_tool(
            1,
            "create_song",
            json!({"title": "Hymn", "sections": [{"name": "Verse 1", "slides": [{"lines": [hidden]}]}]}),
        )],
    );
    assert_eq!(written[0]["result"]["isError"], true, "create_song refuses it as well");
    for (name, refused) in [("x".repeat(120), false), ("x".repeat(121), true), ("Two\nlines".to_owned(), true)] {
        let (written, app) = talk(reading_only(), &[run_command(1, json!({"words": ["playlist", "new", name]}))]);
        assert_eq!(
            app.sent_any("playlist"),
            !refused,
            "{name:?}: sent as create_playlist would send it, or not at all"
        );
        if refused {
            assert!(text_of(&written[0]).contains("A playlist's name is"), "{}", text_of(&written[0]));
        }
    }
    let (written, _) = talk(on(), &[meta_tool(1, "describe_command", json!({"id": "song.new-words"}))]);
    let assistants = &written[0]["result"]["structuredContent"]["assistants"];
    assert_eq!(assistants["may_now"], false, "{assistants}");
    assert!(assistants["why_not"].as_str().is_some_and(|why| why.contains("create_song")), "{assistants}");
    let (written, _) = talk(on(), &[meta_tool(1, "list_commands", json!({"query": "song"}))]);
    let listed = written[0]["result"]["structuredContent"]["commands"].as_array().cloned().unwrap_or_default();
    assert!(listed.iter().all(|command| command["id"] != "song.new-words"), "{listed:?}");
}
