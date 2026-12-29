//! The help, and `sp help --json`, from the catalog's rows.
//!
//! The help's words are kept here, in [`SECTIONS`]: a line for each command shape, or for a few
//! shapes typed alike, each naming the rows it stands for. [`help`] lays them out as
//! `control::HELP` is laid out, and a test holds the two equal until the hand-kept text gives way
//! to this: then a command's help is in one place, beside its row's id. The words aren't made
//! from the rows' `summary` and `params`: the help says more than a summary does, and its forms
//! (`DB|up|down|off`, `[in PLAYLIST]`, `name=NEW`) more than the params say so far.
//!
//! [`json`] gives every row as data: its words, its typed params, what it does for policy, how it
//! finishes, its examples and its help lines. `docs/commands.md` is made here too, by a test:
//! each row with who may send it, as the one decision (`commands::policy`) says.

use serde_json::{Value, json};

use super::catalog::{CATALOG, Key, Param, Spec, Unit};

/// The column a command's words about it start at, and the lines under it too.
const ABOUT: usize = 31;
/// The longest usage the words go beside at [`ABOUT`]: two spaces before it, two after.
const SHORT: usize = ABOUT - 4;

/// A part of the help under its heading.
#[derive(Clone, Copy, Debug)]
pub struct Section {
    pub heading: &'static str,
    pub lines: &'static [Line],
}

/// One entry of the help: a command as typed, what it does, and the rows it stands for.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    /// The command as typed; where it goes on over more lines, a `\n` at each break, and the
    /// rest under it at [`ABOUT`]. Empty: a blank line.
    pub usage: &'static str,
    /// The rows it stands for, by id; none for a note.
    pub rows: &'static [&'static str],
    /// What it does, in the lines the help breaks it into.
    pub about: &'static [&'static str],
    /// The column its first line of `about` starts at, beside the usage, where that isn't the
    /// usual: [`ABOUT`] after a usage of [`SHORT`] characters or fewer, else the line under it.
    /// 0 puts it under.
    pub at: Option<usize>,
}

impl Line {
    const fn at(self, column: usize) -> Line {
        Line { at: Some(column), ..self }
    }

    /// The column the first line of `about` starts at; 0 when it goes under the usage.
    fn about_at(&self) -> usize {
        let first = self.usage.lines().next().unwrap_or_default().chars().count();
        self.at.unwrap_or(if !self.about.is_empty() && first <= SHORT { ABOUT } else { 0 })
    }
}

const fn line(usage: &'static str, rows: &'static [&'static str], about: &'static [&'static str]) -> Line {
    Line { usage, rows, about, at: None }
}

/// A line of the help that is no command: how to type something, or a general name.
const fn note(usage: &'static str, about: &'static [&'static str]) -> Line {
    Line { usage, rows: &[], about, at: None }
}

const GAP: Line = Line { usage: "", rows: &[], about: &[], at: None };

/// Above the first heading.
const INTRO: &[&str] = &[
    "sp COMMAND …   (the same as softpresenter COMMAND …; add --json for the reply as JSON)",
    "sp             what is on screen; starts SoftPresenter first if it isn't running",
];
/// Under the last part, after a blank line.
const OUTRO: &[&str] = &[
    "Names can be typed in part (\"amazing\" finds \"Amazing Grace\"); a name that fits several",
    "things lists them instead of guessing. Numbers are as the lists show them, from 1. A thing can",
    "also be named by its id, as the JSON replies give it, or by # and its start (\"#3f2a\", put in",
    "quotes in a shell). Items of a playlist, slides and media bin items to remove, delete, move or",
    "duplicate can be several at once: 1,3,5, 2-4 or several #IDs, found before anything changes.",
    "",
    "A change sent with --if-rev KIND:ID=REV (KIND song, playlist, theme, screen or layout; a",
    "playlist by its name) is done only while that thing is at the revision REV a list gave; else it",
    "is refused as changed (exit 5), and nothing is done.",
    "",
    "sp --dry-run COMMAND only checks a command: the reply says whether it may be sent and whether",
    "what it names is there (refused as the command would be), and nothing is done.",
];

/// The help's parts, each a heading and its lines, in the help's order.
pub const SECTIONS: &[Section] = &[
    Section {
        heading: "What is going on",
        lines: &[
            line("status", &["status"], &["what is on screen, what is next, what is playing"]),
            line(
                "status --wait SECONDS [--since TOKEN]",
                &["status.wait"],
                &[
                    "the same once something changes from TOKEN (status --json gives",
                    "one; without it, from now), or when SECONDS (up to 30) are up",
                ],
            ),
            line(
                "until job N | audio|video playing|paused|stopped|at SECONDS",
                &["until"],
                &[
                    "| screen SCREEN good|starting|off|trouble",
                    "| voxlive|timelychurch|canva|remote connected|disconnected",
                    "[--timeout SECONDS]  answered once it is so, or refused as timeout",
                    "(exit 7) when SECONDS (30 unless said, up to 60) are up",
                ],
            ),
            line(
                "songs | slides SONG | playlists | playlist [NAME] | media | themes | screens",
                &["songs", "slides", "playlists", "playlist", "media", "themes", "screens"],
                &[],
            ),
            line(
                "ready [PLAYLIST]",
                &["ready"],
                &[
                    "Ready for the service?: checks the screens, the sound, the disk and",
                    "the playlist's items, files and words, and says what to fix, or All",
                    "good, and what couldn't be checked. Nothing changes on the screens",
                ],
            ),
            line(
                "timers | messages | props | macros | audio | menu",
                &["timers", "messages", "props", "macros", "audio", "menu"],
                &[],
            ),
            line(
                "slides item N [in PLAYLIST]",
                &["slides.item"],
                &["the slides of a playlist's item N: a song, or a saved Bible passage"],
            ),
            line(
                "slides SONG --full",
                &["slides.full"],
                &["every slide with its objects and looks (as slide SONG N), in one go"],
            ),
            line(
                "playlists --rev | themes --rev",
                &["playlists", "themes"],
                &[
                    "the same, each with its revision, as songs, screens, stage",
                    "layouts and song info give theirs (for --if-rev, below)",
                ],
            ),
        ],
    },
    Section {
        heading: "Running the show",
        lines: &[
            line("next | previous (or back) | first | last", &["next", "previous", "first", "last"], &[]),
            line(
                "next|previous --aim ITEM [--rev REV]",
                &["next.aim", "previous.aim"],
                &[
                    "as if ITEM of the playlist in front were the open item,",
                    "nothing picked (a remote page's); the window's own stay as they are",
                ],
            )
            .at(41),
            line(
                "next|previous [--aim ITEM [--rev REV]] --going-on",
                &["next", "previous", "next.aim", "previous.aim"],
                &["only while a slide is on screen; with none there, nothing starts"],
            ),
            line(
                "go --aim ITEM [SLIDE] [--rev REV]",
                &["go.aim"],
                &[
                    "a slide of that item on screen (its first without",
                    "SLIDE), leaving the window's open item alone; REV refuses it if",
                    "the playlist changed since the page saw it",
                ],
            )
            .at(41),
            line(
                "words hide | words show",
                &["words.hide", "words.show"],
                &[
                    "the words off the slide on screen, its background and media",
                    "kept | back on, or else the slide the last clear took off",
                ],
            ),
            line("show-all", &["show-all"], &["the slide on screen as after its last click: all its steps at once"]),
            line(
                "pick | pick SLIDE | pick next|previous",
                &["pick", "pick.slide", "pick.step"],
                &[
                    "the slide picked to go on screen next | pick",
                    "one of the song shown (a verse in the Bible view) | move it",
                ],
            )
            .at(44),
            line(
                "show-picked",
                &["show-picked"],
                &["what Enter puts on screen: the slide picked, else the open", "item from its first slide"],
            ),
            line("group NAME|LETTER [in SONG]", &["group"], &["a group's first slide on screen (C for the chorus…)"]),
            line("hotkey KEY", &["hotkey"], &["the slide with that hot key on screen"]),
            line(
                "playlist go ITEM [SLIDE] [in PLAYLIST]",
                &["playlist.go"],
                &[
                    "open a playlist item as a click does (and a slide",
                    "on screen, a passage's too; 1 shows a picture or video, or",
                    "plays a media playlist)",
                ],
            )
            .at(43),
            line(
                "continuous on|off",
                &["continuous"],
                &["after a song's last slide, go on to the playlist's next item"],
            ),
            line(
                "video status | video play|pause|restart | video seek SECONDS | video loop on|off | video mute on|off",
                &[
                    "video.status",
                    "video.play",
                    "video.pause",
                    "video.restart",
                    "video.seek",
                    "video.loop",
                    "video.mute",
                ],
                &[],
            ),
            line(
                "video end stop|clear|loop|next | video starts-at|ends-at here|SECONDS|reset",
                &["video.end", "video.starts-at", "video.ends-at"],
                &[],
            ),
            line(
                "video VERB … --layer media|announcements",
                &[
                    "video.status",
                    "video.play",
                    "video.pause",
                    "video.restart",
                    "video.seek",
                    "video.loop",
                    "video.mute",
                    "video.end",
                    "video.starts-at",
                    "video.ends-at",
                ],
                &[
                    "the Announcements layer's video, or the",
                    "media layer's (as without it), for each VERB above: status,",
                    "play, pause, restart, seek, loop, mute, end, starts-at, ends-at",
                ],
            )
            .at(46),
            line(
                "video level [0-100]",
                &["video.level", "video.level-set"],
                &[
                    "every video's level, on either layer: read, or set (as VOLUME",
                    "under the preview and Settings › Sound set it)",
                ],
            ),
            line(
                "media next|previous",
                &["media.next", "media.previous"],
                &["the next or previous picture or video behind the words"],
            ),
            line("media set ITEM scaling=fit|fill|stretch loop=on|off", &["media.set"], &[]),
            line(
                "stage message TEXT | stage message clear",
                &["stage.message", "stage.message-clear"],
                &["words for the stage screens only"],
            )
            .at(48),
            line(
                "stage layouts | stage layout SCREEN LAYOUT",
                &["stage.layouts", "stage.layout"],
                &["the stage layouts; which one a screen shows"],
            )
            .at(48),
            line("stage objects LAYOUT", &["stage.objects"], &["a stage layout's objects, what each shows and where"]),
            line(
                "stage picture LAYOUT main|SCREEN|off",
                &["stage.picture"],
                &["a picture of what an audience screen shows, live"],
            )
            .at(41),
            line(
                "stage frame LAYOUT OBJECT x= y= w= h=",
                &["stage.frame"],
                &["where one of a stage layout's objects sits"],
            )
            .at(41),
            line(
                "stage layout new [NAME] | stage layout duplicate LAYOUT [as NAME]",
                &["stage.layout-new", "stage.layout-duplicate"],
                &["the Stage editor's New (Layout N, as the first built-in one) and", "Duplicate (a copy after it)"],
            ),
            line(
                "stage layout delete LAYOUT",
                &["stage.layout-delete"],
                &["at once, as the editor's Delete; undo puts it back"],
            ),
            line(
                "stage layout rename LAYOUT to NAME | stage layout move LAYOUT up|down|N",
                &["stage.layout-rename", "stage.layout-move"],
                &[],
            ),
            line("test bars|grid|white|off", &["test"], &["a test pattern on the audience screens"]),
            line(
                "test wall [SCREEN]",
                &["test"],
                &[
                    "the wall test picture on every screen or one: its true edge,",
                    "middle, size and rate, for lining up an LED wall",
                ],
            ),
            line("go SONG [SLIDE]", &["go"], &["put a slide on screen (SONG by name or number; SLIDE from 1)"]),
            line("select SONG", &["select"], &["show a song's slides without putting anything on screen"]),
            line("clear [all|slide|media|props|messages|audio|announcements]", &["clear"], &[]),
            // Three commands on one line, each its own.
            line(
                "audience on|off              stage on|off           identify on|off",
                &["audience", "stage", "identify"],
                &[],
            ),
            line("view service|bible|edit|themes", &["view"], &[]),
        ],
    },
    Section {
        heading: "Layers and controls",
        lines: &[
            line(
                "media show ITEM | media add FILE… | media samples | media delete ITEM --yes",
                &["media.show", "media.add", "media.samples", "media.delete"],
                &[],
            ),
            line("media --ids | themes --ids | media-playlist --ids", &["media", "themes"], &["each with its id"])
                .at(54),
            line("media copy ITEM", &["media.copy"], &["its file copied into the library, so it needs no drive"]),
            line("media move ITEM earlier|later | media move ITEM to N", &["media.move", "media.move-to"], &[]),
            line("inputs", &["inputs"], &["the video inputs to add: NDI sources, cameras, capture cards"]),
            line(
                "media input add INPUT",
                &["media.input.add"],
                &["a tile for one, in the media bin (INPUT as inputs lists it)"],
            ),
            line("media input set ITEM to INPUT", &["media.input.set"], &["another input for an input tile"]).at(35),
            line(
                "media input rename ITEM [to NAME]",
                &["media.input.rename"],
                &["its name (left out: its input's own)"],
            )
            .at(39),
            line("media input mute ITEM on|off", &["media.input.mute"], &["whether its sound is heard when it is up"])
                .at(31),
            line("backdrop", &["backdrop"], &["the picture the screens show where they would be black"]),
            line(
                "backdrop set PICTURE-OR-MEDIA-NAME [--fit|--fill] [--keep|--no-keep] | backdrop clear",
                &["backdrop.set", "backdrop.clear"],
                &[],
            ),
            line(
                "media-playlist play NAME | media-playlist stop",
                &["media-playlist", "media-playlist.play", "media-playlist.stop"],
                &[],
            ),
            line("message show NAME | message hide [NAME]", &["message.show", "message.hide"], &[]),
            line("prop show NAME | prop hide NAME", &["prop.show", "prop.hide"], &[]),
            line("timer start|stop|reset NAME", &["timer.start", "timer.stop", "timer.reset"], &[]),
            line(
                "timer new NAME countdown M:SS | to HH:MM [on DAYS] | up [to M:SS]",
                &["timer.new"],
                &[
                    "(30 alone is 30 minutes; DAYS as sunday or sun,wed: on them a",
                    "countdown to a time of day counts by itself, each week)",
                ],
            ),
            line(
                "timer set NAME countdown …|to …|up … | days DAYS|off | overrun on|off | name NEW",
                &["timer.set"],
                &[],
            ),
            line(
                "timer set NAME clear on|off",
                &["timer.set"],
                &[
                    "on: the message or prop that shows the countdown, or its box on a",
                    "slide, leaves the screens after zero",
                ],
            ),
            line("timer rename OLD to NEW", &["timer.rename"], &[]),
            line("timer delete NAME", &["timer.delete"], &[]),
            line("values | value list", &["values", "value.list"], &[]),
            line(
                "value add NAME [kind=text|number|picture|record|list] [decimals=N] [grouping=on|off]
[prefix=…] [suffix=…] [stale=SECONDS|off] [when_stale=keep|hide|text:…]
[pictures=FIELD,…] [every=SECONDS|off]",
                &["value.add"],
                &[],
            ),
            line("value edit NAME key=value…", &["value.edit"], &["the same settings, and name=NEW"]),
            line(
                "value set PATH WORDS…",
                &["value.set"],
                &["PATH: NAME, NAME.FIELD, NAME.2, NAME.current.FIELD (a record or list: JSON)"],
            ),
            line(
                "value set-many JSON",
                &["value.set-many"],
                &["one JSON object, each key a PATH: all of them or none"],
            ),
            line("value clear PATH", &["value.clear"], &[]),
            line("value next|prev NAME | value current NAME N", &["value.next", "value.prev", "value.current"], &[]),
            line("value remove NAME", &["value.remove"], &[]),
            line("sources | source list", &["sources", "source.list"], &[]),
            line(
                "source add NAME fetch|sse|websocket|file ADDRESS [--format json|csv|xml|rss|text] [--every SECONDS]
[--header 'Name: value'] [--secret-header 'Name: value'] [--map FROM=TO]
[--on EVENT] [--into PATH] [--subscribe TEXT] [--paused] | add --json '{…}'",
                &["source.add"],
                &[],
            ),
            line(
                "source edit NAME [options] | source remove NAME | source pause|resume NAME",
                &["source.edit", "source.remove", "source.pause", "source.resume"],
                &[],
            ),
            line(
                "source test NAME | source test NAME KIND ADDRESS [options]",
                &["source.test", "source.test-address"],
                &["(what it gives now; nothing changes)"],
            )
            .at(63),
            line(
                "outputs | output list",
                &["outputs", "output.list"],
                &["where what is on screen is sent as it changes: OSC, a folder of", "text files, webhooks"],
            ),
            line(
                "output add osc HOST:PORT [--keys KEY,…|all] [--rate N] [--events NAME,…|all|none] [--paused]",
                &["output.add-osc"],
                &[],
            ),
            line("output add files FOLDER [--paused]", &["output.add-files"], &["(at the computer only)"]).at(40),
            line(
                "output add webhook URL [--events NAME,…|all] [--paused]",
                &["output.add-webhook"],
                &["(its secret is shown once)"],
            )
            .at(61),
            line(
                "output set ID key=value… | output remove ID | output pause|resume ID",
                &["output.set", "output.remove", "output.pause", "output.resume"],
                &[],
            ),
            line("output test ID", &["output.test"], &["sends one sample now and says what happened"]),
            line(
                "message new NAME [WORDS] | message set NAME text=… leaves=SECONDS|never name=…",
                &["message.new", "message.set"],
                &["look=band|box|lower_third too, as the Messages tab's Look"],
            ),
            line(
                "message delete NAME | message show --text WORDS",
                &["message.delete", "message.show-text"],
                &["(words once, as Quick message)"],
            )
            .at(52),
            line("prop new NAME [PICTURE] | prop delete NAME", &["prop.new", "prop.new-picture", "prop.delete"], &[]),
            line(
                "prop rename NAME to NEW | prop duplicate NAME | prop move NAME up|down|N",
                &["prop.rename", "prop.duplicate", "prop.move"],
                &[],
            ),
            line(
                "prop set NAME name=… clears=SECONDS|on|off picture=ITEM",
                &["prop.set", "prop.set-picture"],
                &[
                    "the Props tab's settings: Clears itself, and a picture from",
                    "the media bin (undo takes a picture back)",
                ],
            ),
            line(
                "prop link PROP OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH | off [WHAT]",
                &["prop.link"],
                &[
                    "what live values change on one of a prop's objects, as slide",
                    "link (a prop on screen shows it at once)",
                ],
            ),
            line(
                "macro new NAME | macro add NAME STEP [then STEP…] | macro remove NAME N | macro delete NAME",
                &["macro.new", "macro.add", "macro.remove", "macro.delete"],
                &[
                    "steps: clear all|slide|media|props|messages|audio|announcements,",
                    "show|hide message NAME, show|hide prop NAME, start|stop|reset timer",
                    "NAME, audience on|off, song SONG, media ITEM, announce SONG|media",
                    "ITEM|media-playlist NAME, canva sync, version NAME [keep]|usual",
                ],
            ),
            line("macro step NAME N STEP", &["macro.step"], &["step N does STEP instead, at the same point"]),
            line("macro move NAME N to M", &["macro.move"], &["step N becomes step M"]),
            line("macro startup NAME on|off", &["macro.startup"], &["run it when SoftPresenter opens, or not"]),
            line("macro run NAME", &["macro.run"], &[]),
            line(
                "announce SONG [--slide N] | announce media ITEM | announce stop",
                &["announce", "announce.media", "announce.stop"],
                &["goes round by itself until announce stop, or a slide goes on screen"],
            ),
            line(
                "announce media-playlist NAME [--from ITEM]",
                &["announce.media-playlist"],
                &["the same of a media playlist, from its first item or the one named"],
            ),
            line(
                "audio play TRACK | audio pause [on|off] | audio stop | audio volume 0-100 | audio mute on|off",
                &["audio.play", "audio.pause", "audio.pause-set", "audio.stop", "audio.volume", "audio.mute"],
                &[],
            ),
            line(
                "audio next|previous | audio shuffle on|off | audio through on|off | audio crossfade SECONDS",
                &["audio.next", "audio.previous", "audio.shuffle", "audio.through", "audio.crossfade"],
                &[],
            ),
            line(
                "audio loop on|off",
                &["audio.loop"],
                &["after the last track, the first again (Play through off: the same one)"],
            ),
            line(
                "audio seek TIME",
                &["audio.seek"],
                &["go to 1:23, 83 (seconds), +15 or -15 in the track playing or paused"],
            ),
            line(
                "audio add FILE… [to PLAYLIST] | audio playlists | audio playlist new NAME | delete NAME",
                &["audio.add", "audio.playlists", "audio.playlist.new", "audio.playlist.delete"],
                &[],
            ),
            line(
                "audio playlist use NAME | audio playlist rename NAME to NEW",
                &["audio.playlist.use", "audio.playlist.rename"],
                &["the playlist the Audio tab shows (where Add puts tracks); its name"],
            ),
            line(
                "audio track move TRACK to N | audio track rename TRACK to NAME | audio track remove TRACK",
                &["audio.track.move", "audio.track.rename", "audio.track.remove"],
                &["a track of the playlist the Audio tab shows (removed: the sound file stays)"],
            ),
            line(
                "media-playlist new NAME | media-playlist add ITEM… to NAME | remove ITEM… from NAME",
                &["media-playlist.new", "media-playlist.add", "media-playlist.remove"],
                &[],
            ),
            line(
                "media-playlist items NAME",
                &["media-playlist.items"],
                &["what is in it, what is off and how long each item is shown"],
            ),
            line(
                "media-playlist off ITEM… in NAME | media-playlist on ITEM… in NAME",
                &["media-playlist.off", "media-playlist.on"],
                &["an item switched off is passed over when the playlist plays"],
            ),
            line(
                "media-playlist seconds NAME N|usual",
                &["media-playlist.seconds"],
                &["how long it shows each picture (usual: 8)"],
            )
            .at(48),
            line(
                "media-playlist item-seconds ITEM… in NAME N|usual",
                &["media-playlist.item-seconds"],
                &["a picture's or video's own time in it"],
            )
            .at(54),
            line(
                "media-playlist announce NAME on|off",
                &["media-playlist.announce"],
                &["whether it always plays on the Announcements layer"],
            ),
            line(
                "media-playlist follow NAME FOLDER|off | media-playlist delete NAME --yes",
                &["media-playlist.follow", "media-playlist.follow-off", "media-playlist.delete"],
                &[],
            ),
            line("voxlive", &["voxlive"], &["whether VoxLive is connected, and how many screens it has"]),
            line("voxlive screens", &["voxlive.screens"], &["the church's VoxLive screens"]),
            line(
                "voxlive connect",
                &["voxlive.connect"],
                &[
                    "connect with an API key read from the standard input",
                    "(paste it, or pipe it in; never as an argument)",
                ],
            ),
            line(
                "voxlive show N|NAME",
                &["voxlive.show"],
                &["that VoxLive screen's captions on screen, in place of a verse"],
            ),
            line(
                "voxlive look N|NAME [setting=value …]",
                &["voxlive.look", "voxlive.look-set"],
                &["a screen's look, or settings of it saved to VoxLive"],
            )
            .at(42),
            line(
                "voxlive refresh | voxlive disconnect --yes",
                &["voxlive.refresh", "voxlive.disconnect"],
                &["find the screens again | forget the key"],
            )
            .at(50),
            line(
                "voxlive retry",
                &["voxlive.retry"],
                &["read the key kept on this computer again, when it couldn't be", "read (the computer may ask first)"],
            ),
            line(
                "canva | canva status",
                &["canva"],
                &[
                    "Canva Sync: signed in or not, the presentation and its divider",
                    "page, a sync under way, the last video made",
                ],
            ),
            line(
                "canva sync [--wait]",
                &["canva.sync"],
                &[
                    "fetch a fresh announcements video from Canva now (a background",
                    "job: add --wait to wait for it, which takes minutes)",
                ],
            ),
            line(
                "canva stop",
                &["canva.stop"],
                &["stop the sign-in or sync under way (the video in the media bin", "stays as it was)"],
            ),
            line(
                "canva connect",
                &["canva.connect"],
                &[
                    "sign in, with the integration's client ID and secret read from",
                    "the standard input on one line (Canva's page opens in the browser)",
                ],
            ),
            line("canva import", &["canva.import"], &["take over the old sync script's sign-in on this computer"]),
            line(
                "canva presentation LINK | canva pages | canva divider N",
                &["canva.presentation", "canva.pages", "canva.divider"],
                &["the presentation, its pages, and", "the divider page (the pages above it go in the video)"],
            )
            .at(63),
            line("canva disconnect --yes", &["canva.disconnect"], &["forget the sign-in on this computer"]),
            line(
                "canva retry",
                &["canva.retry"],
                &[
                    "read the sign-in kept on this computer again, when the computer",
                    "wouldn't let SoftPresenter read it (it may ask first)",
                ],
            ),
            line(
                "timelychurch",
                &["timelychurch"],
                &["whether TimelyChurch is connected, to which church, and when it", "last checked"],
            ),
            line(
                "timelychurch connect",
                &["timelychurch.connect"],
                &[
                    "connect with a pairing code read from the standard input (made in",
                    "TimelyChurch under Worship › Setlists › Devices; never as an argument)",
                ],
            ),
            line(
                "timelychurch check | timelychurch services | timelychurch newer",
                &["timelychurch.check", "timelychurch.services", "timelychurch.newer"],
                &["check for changes now |", "the playlists made from its services | what is waiting"],
            )
            .at(70),
            line(
                "timelychurch use-newer SONG|PLAYLIST | timelychurch keep-mine SONG",
                &["timelychurch.use-newer", "timelychurch.keep-mine"],
                &["take TimelyChurch's newer", "version | keep yours"],
            )
            .at(71),
            line(
                "timelychurch disconnect --yes",
                &["timelychurch.disconnect"],
                &["forget the connection on this computer"],
            )
            .at(35),
            line(
                "mixer | mixer status",
                &["mixer"],
                &[
                    "the sound desk (an Allen & Heath CQ): who holds its one control",
                    "connection, and each channel's mute and level as last read",
                ],
            ),
            line(
                "mixer connect [ADDRESS[:PORT]]",
                &["mixer.connect"],
                &[
                    "hold the desk's control connection, now and at each start (no",
                    "other program can hold it meanwhile); every mute and level is read",
                    "before anything is sent",
                ],
            )
            .at(35),
            line(
                "mixer disconnect --yes",
                &["mixer.disconnect"],
                &["let the desk's connection go, and stay off (its address is kept)"],
            ),
            line(
                "mixer mute STRIP… | mixer unmute STRIP…",
                &["mixer.mute", "mixer.unmute"],
                &[
                    "one channel or several, sent together or not at",
                    "all (a STRIP: 1–16 or ch1, st1, usb, bt, fx1, main, out1, mg1,",
                    "dca1, or a name given with mixer name)",
                ],
            )
            .at(45),
            line("mixer toggle STRIP", &["mixer.toggle"], &["the other way round, for a mute that has been read"]),
            line(
                "mixer level STRIP [main|outN|fxN] DB|up|down|off",
                &["mixer.level"],
                &["a level, never above the ceiling"],
            )
            .at(56),
            line("mixer pan STRIP main|outN left|right|centre|-100..100", &["mixer.pan"], &[]),
            line("mixer softkey N [tap|press|release] | mixer scene N --yes", &["mixer.softkey", "mixer.scene"], &[]),
            line(
                "mixer allow mutes|levels|pan|softkeys|scenes|masters on|off",
                &["mixer.allow"],
                &["what may be sent to the desk", "at all (each is off until turned on)"],
            )
            .at(64),
            line(
                "mixer ceiling [DB]",
                &["mixer.ceiling", "mixer.ceiling-set"],
                &["the highest level ever sent to the desk (0 dB unless set)"],
            ),
            line(
                "mixer automation on|off",
                &["mixer.automation"],
                &["whether rules may mute and unmute by themselves (kept)"],
            ),
            line("mixer follow", &["mixer.follow"], &["the follow rule: which camera opens which mics"]),
            line(
                "mixer follow INPUT unmute CHANNEL… [mute CHANNEL…]",
                &["mixer.follow-set"],
                &["when the switcher's INPUT goes on", "program, unmute these channels and mute those"],
            )
            .at(56),
            line(
                "mixer follow INPUT off | mixer follow clear",
                &["mixer.follow-off", "mixer.follow-clear"],
                &["take a camera's row away | all of them"],
            )
            .at(49),
            line("mixer name STRIP [NAME]", &["mixer.name"], &["a strip's name, as buttons and pages show it"]),
            line(
                "mixer link | mixer link STRIP [off]",
                &["mixer.link", "mixer.link-set"],
                &[
                    "the stereo-linked pairs, set to match the desk",
                    "(it can't be asked): mixer link 7 for ch7+8, out1 for out1+2",
                ],
            )
            .at(41),
            line(
                "atem | atem status",
                &["atem"],
                &[
                    "the video switcher (a Blackmagic ATEM): what is on program and",
                    "preview, its keyers, and whether it streams and records",
                ],
            ),
            line(
                "atem connect ADDRESS",
                &["atem.connect"],
                &["connect to it, now and at each start; it is only read unless a", "kind of action is allowed"],
            ),
            line("atem off | atem on", &["atem.switch"], &["connect to nothing (its address is kept) | connect again"]),
            line("atem disconnect", &["atem.disconnect"], &["disconnect and forget its address"]),
            line("atem check", &["atem.check"], &["whether its video standard and keyer suit our fill and key"]),
            line(
                "atem allow SWITCH…|all | atem forbid SWITCH…|all",
                &["atem.allow", "atem.forbid"],
                &["which kinds of action may be sent"],
            )
            .at(55),
            line("atem keyer [N] fill INPUT key INPUT [straight]", &["atem.keyer"], &["where our fill and key go"])
                .at(56),
            line(
                "atem cut | atem auto [me N]",
                &["atem.cut", "atem.auto"],
                &[
                    "preview to program, at once | with the transition; each",
                    "action is sent only while its kind is allowed",
                ],
            ),
            line(
                "atem program|preview INPUT [me N]",
                &["atem.program", "atem.preview"],
                &["an input on program | on preview, by number or name"],
            )
            .at(39),
            line(
                "atem dsk [N] on|off|auto",
                &["atem.dsk"],
                &["a downstream keyer on or off air | with its transition"],
            ),
            line("atem dsk [N] tie on|off", &["atem.dsk-tie"], &["whether the keyer goes with the next transition"]),
            line("atem dsk [N] fill|key INPUT", &["atem.dsk-sources"], &["where the keyer's fill | key comes from"]),
            line(
                "atem dsk [N] premultiplied on|off",
                &["atem.dsk-premultiplied"],
                &["whether the keyer's key is premultiplied"],
            )
            .at(39),
            line("atem usk [N] on|off [me N]", &["atem.usk"], &["an upstream keyer on or off air"]),
            line(
                "atem macro run NAME|NUMBER | atem macro stop",
                &["atem.macro-run", "atem.macro-stop"],
                &["run one of its macros | stop it"],
            )
            .at(50),
            line(
                "atem label INPUT NAME [short ABCD]",
                &["atem.label"],
                &["an input's name on the switcher, and its short one"],
            )
            .at(40),
            line(
                "atem stream start|stop | atem record start|stop",
                &["atem.stream", "atem.record"],
                &["start or stop streaming | recording"],
            )
            .at(53),
            line(
                "atem audio | atem audio INPUT on|off|afv",
                &["atem.audio", "atem.audio-set"],
                &[
                    "each input's sound in the switcher's mixer | an input's sound",
                    "on, off or following the video (AFV), by number or name",
                ],
            ),
            line(
                "deck | deck list",
                &["deck"],
                &[
                    "the Stream Decks plugged into this computer (those left alone",
                    "too), and every page's keys with what each does",
                ],
            ),
            line("deck page next|previous|NUMBER|NAME", &["deck.page"], &["turn the decks' page"]).at(41),
            line(
                "deck set PAGE KEY LABEL… [--color #RRGGBB] [--on prop NAME|item N] [--do COMMAND… [--then COMMAND…]] [--when-on COMMAND…]",
                &["deck.set"],
                &[
                    "a key's words, its colour, what lights it and what a press does",
                    "(and does while it is lit); the first key set makes the pages",
                    "your own, and a page one past the last is a new page",
                ],
            ),
            line(
                "deck set PAGE KEY LABEL… --picture PICTURE",
                &["deck.set-picture"],
                &["a key with a picture (at the computer only)"],
            )
            .at(48),
            line(
                "deck clear PAGE KEY | deck clear",
                &["deck.clear", "deck.clear-all"],
                &["empty a key | the pages built from the show again"],
            )
            .at(38),
            line("deck brightness PERCENT", &["deck.brightness"], &["how bright the keys are, 0 to 100"]),
            line(
                "deck on [SERIAL] | deck off [SERIAL]",
                &["deck.switch"],
                &[
                    "use a deck | leave it alone, for another program such",
                    "as Companion (kept; the serial may be left out with one deck)",
                ],
            )
            .at(42),
            line("bible REFERENCE [--show]", &["bible"], &["look a passage up (and put its first verse on screen)"]),
            line(
                "bible REFERENCE --show --expect MARK",
                &["bible"],
                &["the same, only while it is read as bible text --json read it"],
            ),
            line(
                "bible REFERENCE --add [to PLAYLIST]",
                &["bible.add"],
                &["look it up and put it in a playlist, with the page's rows", "and options, as Add to does"],
            ),
            line(
                "bible text REFERENCE",
                &["bible.text"],
                &["a passage's verses in the page's translations, leaving the page", "as it is"],
            ),
            line("bible search WORDS", &["bible.search"], &["verses with those words, in the first translation"]),
            line(
                "bible rows [BIBLE…]",
                &["bible.rows", "bible.rows-set"],
                &["the translations shown (KJV RST …), first to last"],
            ),
            line(
                "bible options [verses=on|off break=on|off translation=on|off reference=verse|passage|last|none]",
                &["bible.options", "bible.options-set"],
                &[],
            ),
            line("bible history", &["bible.history"], &["the passages looked up"]),
            line(
                "bible view [page|slides]",
                &["bible.view", "bible.view-set"],
                &["the chapter as a page to read, or the passage's slides"],
            ),
            line(
                "bible books [keypad|lists]",
                &["bible.books", "bible.books-set"],
                &["the books as a keypad, or as lists"],
            ),
            line(
                "bible language [auto|en|ru|uk|de|es] the language the operator reads the page in (never the slides)",
                &["bible.language", "bible.language-set"],
                &[],
            ),
            line(
                "bibles | bible install NAME|FILE | bible remove NAME --yes",
                &["bibles", "bible.install", "bible.install-file", "bible.remove"],
                &[],
            ),
        ],
    },
    Section {
        heading: "Presentations (songs among them), libraries and playlists",
        lines: &[
            note(
                "presentation … | presentations",
                &[
                    "every `song …` command and `songs` by the general name: a song",
                    "is a presentation with words to sing (`song …` works as before)",
                ],
            )
            .at(35),
            line(
                "song new TITLE [FILE.txt]",
                &["song.new", "song.new-file"],
                &["a new presentation, its words from a song text file"],
            ),
            line(
                "song new TITLE --words TEXT",
                &["song.new-words"],
                &["a new presentation, its words given as song text (one word, quoted)"],
            ),
            line("song new TITLE --blank", &["song.new-blank"], &["a new presentation of one blank slide"]),
            line(
                "song new TITLE … [--theme THEME] [--blank --template TEMPLATE] [--playlist PLAYLIST [at N]]",
                &["song.new-into"],
                &[
                    "New Presentation's theme and blank slide's template, and a playlist it goes into",
                    "(at its end, or at N)",
                ],
            ),
            line(
                "song import FILE… | FOLDER…",
                &["song.import"],
                &[
                    "import songs (text, lyric, ChordPro, rich text, Word, .pro,",
                    ".proBundle, OpenLyrics .xml); a folder becomes a library of its name",
                    "--as-written keeps the written layout without pairing languages",
                ],
            ),
            line(
                "song import FILE… [--playlist PLAYLIST [at N]] [--name NAME] [--theme THEME]",
                &["song.import-into"],
                &[
                    "into a playlist too (at its end, or songs at N); slides made from a",
                    "presentation file, a PDF or a folder of pictures take New",
                    "Presentation's name (one file) and theme",
                ],
            ),
            line(
                "songs report [--from DATE] [--to DATE] [--csv]",
                &["songs.report"],
                &["show song use totals for inclusive dates (YYYY-MM-DD)"],
            ),
            line(
                "songs find [--in FOLDER]…",
                &["songs.find"],
                &[
                    "look for songbooks, libraries and song files on this computer",
                    "(Documents, Downloads, Desktop, SoftProjector's folder, and",
                    "each FOLDER), as Settings › Song files does: lists each,",
                    "numbered, with its songs new and already here. Nothing comes in",
                ],
            ),
            line(
                "songs find --import N…|NAME [--library NAME…] [--playlists]",
                &["songs.find-import"],
                &[
                    "bring in the new songs of those numbered (or the one named),",
                    "each into a library of its name; songs already here stay out;",
                    "--library takes only the libraries named, of one with several;",
                    "--playlists brings all their playlists too, as new playlists",
                ],
            ),
            line(
                "songs find --report [N] [--names]",
                &["songs.find-report"],
                &[
                    "what the last import brought, what to look at in it and what",
                    "stayed behind, and why (N: 2 for the one before, 5 at most);",
                    "--names lists the songs too",
                ],
            ),
            line(
                "songs find --undo [N]",
                &["songs.find-undo"],
                &[
                    "take that import back: its songs nobody changed or used since,",
                    "never one on the screens; the others stay and are named, and so",
                    "do pictures and videos. sp redo puts them back",
                ],
            ),
            line("libraries", &["libraries"], &["the libraries, with how many songs each has"]),
            line("library NAME", &["library"], &["list a library's songs"]),
            line("library open NAME | all", &["library.open"], &["show a library's songs, or all songs"]),
            line("song delete SONG --yes", &["song.delete"], &[]),
            line("playlist open NAME", &["playlist.open"], &[]),
            line("playlist add SONG [at N] [to PLAYLIST]", &["playlist.add"], &["(VoxLive names the VoxLive item)"])
                .at(48),
            line(
                "playlist new NAME | playlist rename OLD to NEW | playlist delete NAME",
                &["playlist.new", "playlist.rename", "playlist.delete"],
                &[],
            ),
            line("playlist remove ITEM [from PLAYLIST]", &["playlist.remove"], &["(ITEM by number, title or uid)"])
                .at(48),
            line(
                "playlist move ITEM to N [in PLAYLIST]",
                &["playlist.move"],
                &["(several: 1,3,5 or 2-4, moved together)"],
            )
            .at(48),
            line("playlist move NAME|NUMBER PLACE|up|down", &["playlist.move-in-list"], &[]),
            line("playlist header TEXT [at N] [in PLAYLIST]", &["playlist.header"], &[]),
            line(
                "playlist media ITEM [at N] [in PLAYLIST]",
                &["playlist.media"],
                &["a picture or video from the media bin"],
            )
            .at(48),
            line(
                "playlist media-playlist NAME [at N] [in PLAYLIST]",
                &["playlist.media-playlist"],
                &["a media playlist, to play round"],
            )
            .at(54),
            line(
                "playlist placeholder NAME [at N] [in PLAYLIST]",
                &["playlist.placeholder"],
                &["a place kept for something to come"],
            )
            .at(54),
            line(
                "playlist passage REFERENCE [at N] [in PLAYLIST]",
                &["playlist.passage"],
                &["a Bible passage, as bible --add keeps it,", "leaving the Bible page as it is"],
            )
            .at(54),
            line("playlist fill PLACEHOLDER with SONG | with media ITEM [in PLAYLIST]", &["playlist.fill"], &[]),
            line(
                "library new NAME | library rename OLD to NEW | library delete NAME (songs stay)",
                &["library.new", "library.rename", "library.delete"],
                &[],
            ),
            line("playlist list | library list", &["playlist.list", "library.list"], &[]),
            line("library move NAME|NUMBER PLACE|up|down", &["library.move"], &[]),
            line(
                "library add SONG… to LIBRARY | library remove SONG… from LIBRARY",
                &["library.add", "library.remove"],
                &[],
            ),
            line(
                "library tidy [--apply] [--keep-numbers] [--titles-from FOLDER]",
                &["library.tidy", "library.tidy-apply"],
                &[
                    "put songs' titles and words right,",
                    "as an import does (lists every change; --apply makes them, keeping a",
                    "copy of each file; FOLDER: where they were imported from, to name",
                    "them after their files)",
                ],
            )
            .at(67),
            line(
                "song rename SONG to TITLE | song duplicate SONG [as TITLE] [--playlist P [at N]]",
                &["song.rename", "song.duplicate"],
                &[],
            ),
            line(
                "song theme SONG THEME|main | song transition SONG KIND [DIRECTION] [SECONDS] | none",
                &["song.theme", "song.transition"],
                &[],
            ),
            line("song info SONG [artist=… author=… publisher=… year=… ccli=…]", &["song.info", "song.info-set"], &[]),
            line(
                "song words SONG TEXT",
                &["song.words"],
                &[
                    "Edit Words' Done: the song's words replaced by song text in one word",
                    "(quoted, line breaks and all; 32 KB at most)",
                ],
            ),
            line(
                "song loop SONG on|off",
                &["song.loop"],
                &["Loop to First Slide: Next on its last slide goes back to the first"],
            ),
            line(
                "song steps SONG as-made|at-once",
                &["song.steps"],
                &[
                    "its slides' parts come one click at a time, as made | all of",
                    "a slide is there from the start; what leaves at a click still does",
                ],
            )
            .at(35),
            line(
                "search WORDS [--limit N]",
                &["search"],
                &[
                    "songs with those words in their title or slides; with a limit, the",
                    "N best, as the find box finds them",
                ],
            ),
            line(
                "song arrangements SONG | song arrangement SONG use NAME|none",
                &["song.arrangements", "song.arrangement.use"],
                &[],
            ),
            line(
                "song arrangement SONG set NAME GROUP… | song arrangement SONG delete NAME",
                &["song.arrangement.set", "song.arrangement.delete"],
                &[],
            ),
            line(
                "song arrangement SONG chorus-after",
                &["song.arrangement.chorus-after"],
                &[
                    "sing the chorus after each verse (made or brought up to",
                    "date, and used), as the arrangement menu's Chorus After Each Verse",
                ],
            )
            .at(39),
        ],
    },
    Section {
        heading: "Song catalog (free songs from Worship Leader App, kept apart from the library)",
        lines: &[
            line("catalog", &["catalog"], &["the languages downloaded: songs, sizes, when fetched and checked"]),
            line(
                "catalog search WORDS [--limit N]",
                &["catalog.search"],
                &[
                    "songs of the catalog with those words in their title or",
                    "first lines (not the ones already in the library), with keys",
                ],
            )
            .at(37),
            line("catalog list LANG [FROM [COUNT]]", &["catalog.list"], &["a language's songs in title order"]).at(37),
            line(
                "catalog add KEY [--second LANG]",
                &["catalog.add"],
                &[
                    "put a song in the library (the library Worship Leader App),",
                    "with its version in LANG under its words; KEY may be its start",
                ],
            )
            .at(37),
            line(
                "catalog newer",
                &["catalog.newer"],
                &["songs of the library with a newer version waiting, or dropped"],
            ),
            line(
                "catalog use-newer SONG | catalog keep-mine SONG",
                &["catalog.use-newer", "catalog.keep-mine"],
                &["take the newer version (Undo brings yours", "back), or keep yours and not be offered it again"],
            )
            .at(52),
            line(
                "catalog download LANG | catalog check | catalog remove LANG --yes",
                &["catalog.download", "catalog.check", "catalog.remove"],
                &[
                    "fetch a language (a job: --wait waits), ask the source now",
                    "whether the ones here changed, or take a language off this computer",
                ],
            ),
            line(
                "catalog sizes [LANG…] [--ask]",
                &["catalog.sizes"],
                &["songs, download size and room on disk, per language"],
            )
            .at(37),
        ],
    },
    Section {
        heading: "Free songbooks (shared by churches, downloaded from the page that shares them when installed)",
        lines: &[
            line("songbooks", &["songbooks"], &["every one offered: language, songs, size, installed or not"]),
            line(
                "songbook install NAME",
                &["songbook.install"],
                &[
                    "download one and bring its songs into the library, in a library",
                    "of its own (a job: --wait waits); NAME as songbooks lists it",
                ],
            ),
            line(
                "songbook remove NAME --yes",
                &["songbook.remove"],
                &[
                    "take its songs back out (to the Trash), but those you changed",
                    "and those a playlist or another library uses, which stay as yours",
                ],
            ),
        ],
    },
    Section {
        heading: "Themes",
        lines: &[
            line(
                "themes | theme templates THEME | theme main THEME",
                &["themes", "theme.templates", "theme.main"],
                &[],
            ),
            line(
                "theme duplicate THEME [as NAME] | theme rename THEME to NAME | theme delete THEME --yes",
                &["theme.duplicate", "theme.rename", "theme.delete"],
                &[],
            ),
            line(
                "theme box THEME TEMPLATE BOX key=value…",
                &["theme.box"],
                &["a template box's look (slide style keys) and place", "(x= y= w= h=); quote names with spaces"],
            )
            .at(44),
            line("theme template THEME TEMPLATE for=songs|bible|both|none", &["theme.template"], &[]),
            line(
                "theme template add THEME [after TEMPLATE] [in VERSION] [as NAME]",
                &["theme.template-add"],
                &[
                    "the Theme Editor's Add: a template with the main box of the one",
                    "it follows (the last if none is named), in a version with in",
                ],
            ),
            line(
                "theme template duplicate THEME TEMPLATE [in VERSION] [as NAME|to VERSION]",
                &["theme.template-duplicate", "theme.template-copy-to"],
                &[
                    "a copy after it; to VERSION, a copy of a usual template in that",
                    "version, as the version's Add a Copy Of",
                ],
            ),
            line(
                "theme template delete THEME TEMPLATE [in VERSION]",
                &["theme.template-delete"],
                &[
                    "at once, as the editor's Delete; undo puts it back (a version's",
                    "last template takes the version with it)",
                ],
            ),
            line("theme template rename THEME TEMPLATE [in VERSION] to NAME", &["theme.template-rename"], &[]),
            line("theme template move THEME TEMPLATE [in VERSION] up|down|N", &["theme.template-move"], &[]),
            line(
                "theme link THEME TEMPLATE OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH | off [WHAT]",
                &["theme.link"],
                &[
                    "what live values change on one of a template's own objects (its",
                    "shapes, pictures and text, not the boxes for a slide's words), as",
                    "slide link",
                ],
            ),
            line(
                "version list",
                &["version.list"],
                &[
                    "the theme versions (other templates for a moment in the service,",
                    "such as the offering), the themes that have each, and the one on",
                ],
            ),
            line(
                "version add NAME to THEME [from TEMPLATE…]",
                &["version.add"],
                &[
                    "give a theme a version, starting from copies of its templates",
                    "(its song templates if none are named); the name another theme's",
                    "version has makes it that version, so the screens switch together",
                ],
            ),
            line("version rename OLD NEW | version remove NAME from THEME", &["version.rename", "version.remove"], &[]),
            line(
                "version use NAME [--keep] | version off",
                &["version.use", "version.off"],
                &[
                    "every screen whose theme has it in that version, until the next",
                    "item goes on screen (with --keep, until switched back); off is",
                    "the usual look. With nothing on screen it waits for the next item",
                ],
            ),
            line(
                "version keep on|off",
                &["version.keep"],
                &["the version on stays after the next item, until switched back"],
            ),
            line(
                "playlist item N show-with NAME|usual [--keep] [in PLAYLIST]",
                &["playlist.item-show-with"],
                &["a song or passage of a playlist goes on screen in that version", "(the song itself doesn't change)"],
            ),
            line(
                "song text SONG [FILE]",
                &["song.text", "song.text-file"],
                &[
                    "the song as song text, or its words replaced from a file (its",
                    "slides keep their looks, labels and notes)",
                ],
            ),
            line(
                "song reload [SONG [--now]]",
                &["song.reload", "song.reload-all"],
                &[
                    "read songs again from their files, if changed outside the app",
                    "(all of them, and songs put in the Songs folder, with no SONG);",
                    "one on screen or being edited waits unless --now",
                ],
            ),
            line("song keep SONG", &["song.keep"], &["save SoftPresenter's version over a file changed outside it"]),
            line(
                "song export SONG… [--playlist NAME] --to FILE.sppack [--no-videos] [--without SONG…]",
                &["song.export"],
                &[
                    "a song pack of the songs (and the playlist), with the themes",
                    "they set, their pictures and videos, to open on another computer;",
                    "--without leaves songs out of it, and out of its playlist",
                ],
            ),
            line(
                "song import FILE.sppack [--check|--skip|--replace|--keep-both|--keep-different] [--without SONG…]",
                &["song.import-pack", "job"],
                &[
                    "a song pack's songs; ones already here are skipped unless told",
                    "(--check only says what is new, different and missing here;",
                    "--keep-different keeps both of those that are different;",
                    "--without leaves songs out, by title)",
                    "(a pack with videos goes on in the background: add --wait to",
                    "wait for it, or ask with job N)",
                ],
            ),
            line(
                "song import FILE.pptx [--as slides|pictures]",
                &["song.import-pptx"],
                &[
                    "a presentation as editable slides (read from the file, the usual",
                    "way for .pptx), or as pictures of its slides (exact look; needs an",
                    "app on this computer that opens it)",
                ],
            ),
        ],
    },
    Section {
        heading: "Changing a slide (each change is saved, can be undone, and shows on screen at once)",
        lines: &[
            line(
                "slide SONG N [--json]",
                &["slide"],
                &["the slide's objects: words, place and look (* = the slide's own)"],
            ),
            line("slide item N SLIDE [in PLAYLIST]", &["slide.item"], &["the same for a slide of a playlist's item N"])
                .at(37),
            line(
                "slide text SONG N [OBJECT] WORDS",
                &["slide.text"],
                &[
                    "an object's words (\\n starts a new line); OBJECT is a number,",
                    "name or role, the main text if left out",
                ],
            ),
            line(
                "slide style SONG N|all [OBJECT] key=value…",
                &["slide.style", "slide.style.keys"],
                &[
                    "an object's look: size=90 font=… weight=bold italic=on",
                    "color=#ffffff align=center …; key=reset, or reset alone, for the",
                    "theme's look; `slide style keys` lists them all",
                ],
            ),
            line(
                "slide frame SONG N|all OBJECT x= y= w= h=",
                &["slide.frame"],
                &["where an object sits, in the slide's pixels (reset: the theme's)"],
            ),
            line(
                "slide add SONG [after N] [group NAME] WORDS",
                &["slide.add"],
                &["a new slide (at the end unless after N)"],
            )
            .at(48),
            line(
                "slide add SONG [after N] [group NAME] --blank | --media ITEM",
                &["slide.add-blank", "slide.add-media"],
                &[
                    "a new slide with no words: empty, laid out like the one before it, or showing a",
                    "media bin item (Add to … as a Slide)",
                ],
            ),
            line(
                "slide delete SONG N | slide duplicate SONG N | slide move SONG N to M",
                &["slide.delete", "slide.duplicate", "slide.move"],
                &["N: one slide, or several (1,3,5, 2-4 or #IDs) as one undo step"],
            ),
            line(
                "slide group SONG N NAME",
                &["slide.group"],
                &["slide N starts a group of that name (or renames its group)"],
            ),
            line("slide label SONG N LABEL|none | slide notes SONG N TEXT|none", &["slide.label", "slide.notes"], &[]),
            line(
                "slide enable SONG N | slide disable SONG N",
                &["slide.enable", "slide.disable"],
                &["(a disabled slide is passed over)"],
            )
            .at(49),
            line(
                "slide checked SONG N",
                &["slide.checked"],
                &["take the tag off a slide that came in from a presentation needing a look"],
            ),
            line(
                "slide hotkey SONG N KEY|none | slide transition SONG N KIND [DIRECTION] [SECONDS] | none",
                &["slide.hotkey", "slide.transition"],
                &[],
            ),
            line(
                "slide go-next SONG N SECONDS|none",
                &["slide.go-next"],
                &[
                    "on to the next slide by itself after so long (on the",
                    "Announcements layer, how long the slide is shown)",
                ],
            )
            .at(38),
            line(
                "slide template SONG N TEMPLATE|auto | slide media SONG N MEDIA-ITEM|none",
                &["slide.template", "slide.media"],
                &[],
            ),
            line(
                "slide macro SONG N MACRO|none | slide timer SONG N TIMER|none",
                &["slide.macro", "slide.timer"],
                &[
                    "a macro the slide runs, or a timer it starts, when it goes on",
                    "screen (MACRO off, TIMER off: only that one is taken off)",
                ],
            ),
            line(
                "slide web SONG N URL|off",
                &["slide.web", "slide.web-off"],
                &["a live web page on the slide (a box filling it, behind the", "words, if it has none)"],
            ),
            line(
                "slide link SONG N|all OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH | off [WHAT]",
                &["slide.link"],
                &[
                    "what live values change on an object: a text box's {value.part}",
                    "fields, a picture's picture, how much of a shape is drawn (a",
                    "progress bar: raised / goal), whether it shows at all",
                ],
            ),
            GAP,
            note("Put a song name with spaces in quotes: slide style \"Blessed Assurance\" all size=90", &[]),
        ],
    },
    Section {
        heading: "Objects on a slide, a prop, a template or a stage layout (each change is one step for undo)",
        lines: &[
            line(
                "object list TARGET",
                &["object.list"],
                &[
                    "its objects from the bottom up, each with its number, name,",
                    "kind, box and #ID; TARGET is slide SONG N, prop PROP,",
                    "template THEME TEMPLATE or stage LAYOUT",
                ],
            ),
            line(
                "object info TARGET OBJECT",
                &["object.info"],
                &[
                    "one object and every setting it keeps; OBJECT is its number,",
                    "name, role or #ID (quoted: \"#3f2a\")",
                ],
            ),
            line("object keys", &["object.keys"], &["the settings object set and object add take"]),
            line(
                "object add TARGET KIND [WHAT] [key=value…]",
                &["object.add", "object.add-media", "object.add-web"],
                &[
                    "an object, as the editor's Add menu makes it: text [WORDS],",
                    "shape [SHAPE], media ITEM (from the media bin), web URL (at the",
                    "computer only), ndi [SOURCE], airplay or linked WHAT (Clock…)",
                ],
            ),
            line(
                "object set TARGET OBJECT key=value…",
                &["object.set", "object.set-url"],
                &[
                    "an object's box, words and look, shape, media, web page (url=,",
                    "at the computer only), NDI source and builds, as the inspector",
                    "sets them",
                ],
            ),
            line(
                "object delete TARGET OBJECT | object duplicate TARGET OBJECT",
                &["object.delete", "object.duplicate"],
                &[],
            ),
            line(
                "object order TARGET OBJECT front|forward|backward|bottom|N",
                &["object.order"],
                &[
                    "the editor's Bring to Front, Bring Forward, Send Backward, Send",
                    "to Back, or number N from the bottom",
                ],
            ),
            line("object rename TARGET OBJECT NAME", &["object.rename"], &[]),
            line(
                "object hide TARGET OBJECT [on|off] | object lock TARGET OBJECT [on|off]",
                &["object.hide", "object.lock"],
                &[],
            ),
            line(
                "object builds TARGET",
                &["object.builds"],
                &[
                    "how each object of a slide or a prop comes on and goes off,",
                    "and the order clicks of Next set them going",
                ],
            ),
            line(
                "object build TARGET OBJECT in|out [none|dissolve|fly|zoom] [key=value…]",
                &["object.build"],
                &[
                    "how an object of a slide or a prop comes on or goes off, as the",
                    "Animation tab sets it: side=left|right|top|bottom seconds=0-10",
                    "delay=0-30 start=slide|click paragraphs=on|off",
                ],
            ),
        ],
    },
    Section {
        heading: "Screens and settings",
        lines: &[
            line("screens", &["screens"], &["each screen and what it is doing"]),
            line("displays", &["displays"], &["the displays connected now (names for screen add … on display)"]),
            line("decklink", &["decklink"], &["the DeckLink outputs, their formats and keying (numbered)"]),
            line(
                "screen add audience|stage NAME [on display NAME|window|ndi NAME|decklink NAME|automatic]",
                &["screen.add", "screen.add-ndi"],
                &[],
            ),
            line(
                "screen set SCREEN key=value… name= output=display:NAME|window|ndi:NAME|decklink:NAME|",
                &["screen.set", "screen.set-ndi"],
                &[
                    "automatic|off mode=FORMAT (a DeckLink output's: 1080i59.94…)",
                    "keyer=off|external|internal (a DeckLink card's keyer: keyed,",
                    "see-through and premultiplied unless alpha= says; off, solid)",
                    "kind=audience|stage layers=slides,media,… color=#RRGGBB",
                    "edges=L,T,R,B theme=THEME|main layout=STAGE-LAYOUT",
                    "part=WIDE,HIGH,LEFT,TOP|on|off (only that part of its display,",
                    "in the display's pixels; the rest is black)",
                    "picture=whole|fill keep=top|middle|bottom|left|right (a screen",
                    "of another shape: the whole slide, or filled, and what is kept)",
                    "background=solid|see-through alpha=straight|premultiplied",
                    "key=SCREEN|none (shows that screen's key: white where solid)",
                    "sound=on|off (an NDI screen sends what the app plays; on)",
                    "rate=29.97|30|59.94|60|25|50 (an NDI screen's pictures a second)",
                    "voxlive=on|off (off: nothing in place of VoxLive's captions)",
                    "on=on|off (its switch: off, it keeps where it goes)",
                ],
            ),
            line("screen SCREEN voxlive on|off", &["screen.voxlive"], &["the same, the short way"]).at(31),
            line("screen delete SCREEN --yes", &["screen.delete"], &[]),
            line("settings", &["settings"], &["the choices kept between runs"]),
            line("groups", &["groups"], &["each group's colour, and the letter key that jumps to it"]),
            line(
                "settings set key=value…",
                &["settings.set", "settings.set-language", "settings.set-start-at-login"],
                &[
                    "transition=KIND[:SECONDS] media_transition=… copyright=never|first|",
                    "last|every ccli_licence=TEXT continuous=on|off",
                    "end_mark=on|off (a mark under a song's last slide as sung)",
                    "end_look_mark=star|dash|degree|bullet|dot|small-square|square",
                    "end_look_size=40-160 end_look_colour=words|#RRGGBB",
                    "end_look_place=under|bottom end_look_under=each|last (the main",
                    "theme's end mark look) church_languages=ru,en (top first)",
                    "a transition that moves takes a DIRECTION: from-left, from-right,",
                    "from-top or from-bottom (transition=push:0.6:from-left)",
                    "view=grid|words|table slide_size=small|medium|large columns=2-7",
                    "language=auto|en|es|ru|uk|de (the app's own words)",
                    "interface_size=auto|80|90|100|125|150|175 (how large the windows",
                    "draw everything, in %)",
                    "room_name=NAME (on a screens-only copy's waiting screen)",
                    "keys_on_buttons=on|off (a tag beside each button with its key)",
                    "live_edit=on|off (the Edit view's Live Edit: a change to a slide",
                    "on screen shows there at once; off at every start)",
                    "start_at_login=on|off (the computer opens SoftPresenter when",
                    "someone signs in; at the computer only)",
                ],
            ),
            line("keys", &["keys"], &["every show key and what it does, the key layout and the click"]),
            line(
                "keys set KEY ACTION",
                &["keys.set"],
                &[
                    "what a key does: keys set esc clear_slide, stage_layout NAME",
                    "or run_macro NAME (keys lists the keys and the actions)",
                ],
            ),
            line(
                "keys add KEY | keys remove KEY",
                &["keys.add", "keys.remove"],
                &["a key into the list, doing nothing until set | a key added,", "out of it"],
            )
            .at(36),
            line("keys reset", &["keys.reset"], &["every key back to the layout's, and the keys added out"]),
            line(
                "keys layout standard|alternative",
                &["keys.layout"],
                &["the key layout: every row does what it says"],
            )
            .at(38),
            line("keys click one|double", &["keys.click"], &["what puts a slide on screen with the pointer"]),
            line("ndi status", &["ndi.status"], &["NDI on this computer, as Settings › Integrations says it"]),
            line(
                "view words [SONG]",
                &["view.words"],
                &["Edit Words: a song's words as text to change (view reflow too)"],
            ),
            line("help COMMAND", &["help"], &["the help for one command"]),
        ],
    },
    Section {
        heading: "Undo",
        lines: &[
            line("undo", &["undo"], &["undo the last change to a song, whatever the window shows"]),
            line("redo", &["redo"], &["do it again"]),
        ],
    },
    Section {
        heading: "Everything on the menu bar",
        lines: &[
            line("menu", &["menu"], &["list the menu items"]),
            line("menu ITEM", &["menu.choose"], &["choose one, as a click on it does"]),
        ],
    },
    Section {
        heading: "The window",
        lines: &[line(
            "front",
            &["front"],
            &[
                "bring it to the front, restored if it was minimised, as starting",
                "SoftPresenter again while it runs does (a quiet copy's stays behind)",
            ],
        )],
    },
    Section {
        heading: "Updates (asked only when told to; closed to remote pages and AI assistants)",
        lines: &[
            line("update [status]", &["update"], &["what the last check found, and when"]),
            line(
                "update check",
                &["update.check"],
                &[
                    "ask now whether there is a newer version, and wait for the answer:",
                    "the newest, or the newer version and its download page",
                ],
            ),
            line(
                "update install",
                &["update.install"],
                &[
                    "put the version ready in and start again, as Update and Restart",
                    "does (refused while anything is on the screens)",
                ],
            ),
            line(
                "update agree [on|off]",
                &["update.agree"],
                &[
                    "say yes to the version ready, so it goes in at quit (Update When",
                    "I Quit), or take the yes back (off: Don't Update)",
                ],
            ),
            line("update cancel", &["update.cancel"], &["stop the download under way and delete what came down"]),
            line(
                "update daily on|off",
                &["update.daily"],
                &[
                    "check for a newer version once a day by itself, or only when",
                    "asked (Check once a day; not in a development build)",
                ],
            ),
            line(
                "update copies",
                &["update.copies"],
                &["the copies of the songs and settings made before updates, numbered"],
            ),
            line(
                "update put-back N --yes",
                &["update.put-back"],
                &[
                    "put copy N back and start again; everything as it is now is copied",
                    "first (refused while anything is on the screens)",
                ],
            ),
            line(
                "update go-back --yes",
                &["update.go-back"],
                &[
                    "put the version before this one back in and start again; the songs",
                    "and settings stay (refused while anything is on the screens)",
                ],
            ),
        ],
    },
    Section {
        heading: "Notices (the list under the status button)",
        lines: &[
            line(
                "notices",
                &["notices"],
                &[
                    "the entries: information, trouble and questions, each with its",
                    "number, time and, for a question, the answers it takes",
                ],
            ),
            line(
                "notices answer N ANSWER",
                &[
                    "notices.answer",
                    "notices.answer-mirror",
                    "notices.answer-keychain",
                    "notices.answer-camera",
                    "notices.answer-reports",
                    "notices.answer-agent",
                    "notices.answer-copies",
                ],
                &[
                    "answer question N with one of its answers (outside:reload,",
                    "outside:keep, mirror:allow, mirror:deny, drop:add,",
                    "drop:library, copies:copy, copies:leave), as its button does;",
                    "keychain:try-again is the",
                    "Try Again on the entry about saved sign-ins, camera:settings",
                    "Open Camera Settings, and agent:allow or agent:deny an AI",
                    "assistant's question (at the computer)",
                ],
            ),
            line(
                "notices seen | notices clear",
                &["notices.seen", "notices.clear"],
                &[
                    "mark every entry seen, as closing the list does | Clear All",
                    "(a question stays until it is answered)",
                ],
            )
            .at(31),
        ],
    },
    Section {
        heading: "Anonymous reports (Settings › About)",
        lines: &[
            line("reports", &["reports"], &["whether they are on, and how many have gone this run"]),
            line("reports show", &["reports.show"], &["the next regular report, as it stands now"]),
            line(
                "reports on | reports off",
                &["reports.switch"],
                &["switch them (off stops at once and deletes what was waiting)"],
            ),
            line("reports reset-id", &["reports.reset-id"], &["a new random anonymous id"]),
        ],
    },
    Section {
        heading: "Remote Control (a web page on the church's network that runs the show)",
        lines: &[
            line(
                "remote [status]",
                &["remote"],
                &[
                    "on or off, the address to open, where it listens, the",
                    "certificate's fingerprint, a pairing open, the pages connected",
                    "and the devices remembered (a paired one with its role)",
                ],
            ),
            line("remote on | remote off", &["remote.switch"], &["listen, or stop (every page's connection closes)"]),
            line(
                "remote password",
                &["remote.password"],
                &[
                    "set the password, read from the standard input (unshown when",
                    "typed); every device remembered is forgotten",
                ],
            ),
            line("remote port N", &["remote.port"], &["the port (1024 up; 4316 unless changed)"]),
            line(
                "remote listen this-computer",
                &["remote.listen"],
                &[
                    "listen on this computer only, for a remote that runs on it: no",
                    "other device can connect (kept; the pages connected are closed)",
                ],
            ),
            line(
                "remote listen network",
                &["remote.listen"],
                &["listen on every network this computer is on (as it comes)"],
            ),
            line(
                "remote forget ID|all",
                &["remote.forget"],
                &["forget a device: it signs in again, and its pages close now"],
            ),
            line(
                "remote disconnect N",
                &["remote.disconnect"],
                &[
                    "close page N's connection, using the page number listed under",
                    "Pages connected in sp remote (its device stays remembered)",
                ],
            ),
            line(
                "remote certificate new",
                &["remote.certificate-new"],
                &[
                    "a new certificate with a new key: devices see a new fingerprint,",
                    "and the browser's warning, again",
                ],
            ),
            line(
                "remote pair [--editing]",
                &["remote.pair"],
                &[
                    "a one-time code, for two minutes, a program types in to run the",
                    "show without the password (--editing: and edit, as a page may)",
                ],
            ),
            line(
                "remote pair --read",
                &["remote.pair-read"],
                &["the same, for a program that only reads (an overlay, a dashboard)"],
            ),
            line(
                "remote pair --main",
                &["remote.pair-main"],
                &[
                    "at a SoftPresenter Room box: a one-time code and the key check",
                    "for a main computer to type in sp room attach",
                ],
            ),
            line("remote pair off", &["remote.pair-off"], &["close the pairing open"]),
            line(
                "remote overlays [status]",
                &["remote.overlays"],
                &[
                    "where the overlay pages for a streaming program are, on this",
                    "computer and over Remote Control, and how many read now",
                ],
            ),
            line(
                "remote overlays on | remote overlays off",
                &["remote.overlays-switch"],
                &[
                    "their own listener: plain HTTP on 127.0.0.1 only, for a program",
                    "on this computer, with no password (kept; off unless switched on)",
                ],
            ),
            line(
                "remote overlays port N",
                &["remote.overlays-port"],
                &["the listener's port (1024 up; 4317 unless changed)"],
            ),
            line(
                "remote overlays pair",
                &["remote.overlays-pair"],
                &[
                    "a one-time code, for two minutes, for a browser source on",
                    "another computer to type in its page; it only reads",
                ],
            ),
            line("remote overlays pair off", &["remote.overlays-pair-off"], &["close the overlay's pairing"]),
            line(
                "remote overlays logo FILE",
                &["remote.overlays-logo"],
                &["the corner mark's picture: a PNG, JPEG or WebP of 2 MB at most"],
            ),
            line("remote overlays logo off", &["remote.overlays-logo-off"], &["take the corner mark's picture away"]),
            line(
                "remote overlays custom",
                &["remote.overlays-custom"],
                &["where your own overlay pages go, and those there, with addresses"],
            ),
            line(
                "remote overlays custom example",
                &["remote.overlays-example"],
                &["write an example page there to start from (never over a file)"],
            ),
        ],
    },
    Section {
        heading: "Rooms (SoftPresenter Room boxes this computer drives, slides only for now)",
        lines: &[
            line("room [list]", &["room"], &["each room attached: connected or not, what it last applied"]),
            line(
                "room attach ADDRESS:PORT --code NNNNNN --check XXXX-XXXX-XXXX-XXXX",
                &["room.attach"],
                &[
                    "attach a box once, with the code and key check it shows; it",
                    "follows this computer's screens whenever both are on",
                ],
            ),
            line(
                "room release NAME",
                &["room.release"],
                &[
                    "let go of a room: it keeps its picture and its phone may run it;",
                    "no link is made again, even after a restart, until room take",
                ],
            ),
            line("room take NAME", &["room.take"], &["take control of a room let go: it follows this computer again"]),
            line(
                "room detach NAME",
                &["room.detach"],
                &["let a room go; the box forgets this computer if it is connected"],
            ),
            line(
                "room main [disconnect|connect]",
                &["room.main", "room.main-disconnect", "room.main-connect"],
                &[
                    "at a box: its main computer; the admin disconnects the box from",
                    "it (it stays paired, and is let in no more) or lets it follow again",
                ],
            ),
        ],
    },
    Section {
        heading: "AirPlay (an iPhone, iPad or Mac shows its screen in a box on a slide; unofficial)",
        lines: &[
            line(
                "mirror [status]",
                &["mirror"],
                &["on or off, the name devices see, who is showing a screen, who", "is waiting for an answer"],
            ),
            line("mirror on | mirror off", &["mirror.switch"], &["start receiving, or stop (off until switched on)"]),
            line("mirror name NAME", &["mirror.name"], &["the name devices see"]),
            line("mirror ask on|off", &["mirror.ask"], &["ask before each device is let in (on unless changed)"]),
            line(
                "mirror allow [ID] | mirror deny [ID]",
                &["mirror.allow", "mirror.deny"],
                &["answer a device that is waiting"],
            )
            .at(41),
            line("mirror stop", &["mirror.stop"], &["end the screen being shown now"]),
        ],
    },
    Section {
        heading: "AI assistants (docs/mcp.md; sp answers mcp and agents log itself, without the app)",
        lines: &[
            line("mcp", &["mcp"], &["the MCP server an assistant starts; not for typing"]),
            line(
                "mcp status",
                &["mcp.status"],
                &[
                    "the two switches, and whether each assistant app found here has",
                    "SoftPresenter (Claude Desktop, Claude Code, ChatGPT / Codex,",
                    "Cursor, VS Code / GitHub Copilot, Antigravity, Grok Build)",
                ],
            ),
            line(
                "mcp connect APP [--replace]",
                &["mcp.connect"],
                &[
                    "add SoftPresenter to an app, as the card's Add does: desktop, code,",
                    "chatgpt, cursor, copilot, antigravity or grok (--replace points an",
                    "entry that starts another program at this copy)",
                ],
            ),
            line("mcp disconnect APP", &["mcp.disconnect"], &["take it out again"]),
            line(
                "agents log [--last N] [--json]",
                &["agents.log"],
                &[
                    "what assistants changed, and what they were refused, from",
                    "agent-actions.jsonl in the data folder (the last 20 unless N)",
                ],
            ),
            line(
                "agents [status]",
                &["agents"],
                &["the level, Hold, the assistant sessions now, and whose changes", "the history keeps"],
            ),
            line(
                "agents hold on|off",
                &["agents.hold"],
                &[
                    "refuse assistants' commands that change what people see (go,",
                    "next, clear, an edit to what is up) or delete, or not",
                ],
            ),
            line(
                "agents live-lock on|off",
                &["agents.live-lock"],
                &[
                    "ask in the window before each assistant's change that Hold",
                    "refuses (go, next, clear, delete, an edit to what is up), or not",
                ],
            ),
            line(
                "agents stop",
                &["agents.stop"],
                &["what Stop assistants does: full control ends for every assistant"],
            ),
            line(
                "agents undo SESSION",
                &["agents.undo"],
                &[
                    "take back one session's changes (its id, or the start of it),",
                    "newest first, as far as nobody changed the same things since",
                ],
            ),
        ],
    },
];

/// The help, as `sp help` prints it.
pub fn help() -> String {
    let mut text = String::new();
    let mut say = |line: &str| {
        text.push_str(line);
        text.push('\n');
    };
    for line in INTRO {
        say(line);
    }
    for section in SECTIONS {
        say("");
        say(section.heading);
        for line in section.lines {
            if line.usage.is_empty() {
                say("");
                continue;
            }
            let mut usage = line.usage.lines();
            let first = usage.next().unwrap_or_default();
            let mut about = line.about.iter();
            let at = line.about_at();
            match about.next() {
                Some(words) if at > 0 => {
                    let gap = at.saturating_sub(2 + first.chars().count()).max(1);
                    say(&format!("  {first}{}{words}", " ".repeat(gap)));
                }
                Some(words) => {
                    say(&format!("  {first}"));
                    say(&format!("{}{words}", " ".repeat(ABOUT)));
                }
                None => say(&format!("  {first}")),
            }
            for more in usage.chain(about.copied()) {
                say(&format!("{}{more}", " ".repeat(ABOUT)));
            }
        }
    }
    say("");
    for line in OUTRO {
        say(line);
    }
    text
}

/// The help's lines that stand for a row.
pub fn lines_of(id: &str) -> impl Iterator<Item = &'static Line> + '_ {
    SECTIONS.iter().flat_map(|section| section.lines).filter(move |line| line.rows.contains(&id))
}

/// Every row as data, for `sp help --json`.
pub fn json() -> Value {
    json!({
        "version": 1,
        "commands": CATALOG.iter().map(row).collect::<Vec<_>>(),
    })
}

/// One row as data, as `sp help --json` and an assistant's `describe_command` give it.
pub fn row(spec: &Spec) -> Value {
    let help: Vec<Value> = lines_of(spec.id)
        .map(|line| {
            json!({
                "usage": line.usage.lines().collect::<Vec<_>>().join(" "),
                "about": line.about.join(" "),
            })
        })
        .collect();
    json!({
        "id": spec.id,
        "area": name(spec.area),
        "words": spec.words,
        "params": spec.params.iter().map(typed_param).collect::<Vec<_>>(),
        "access": name(spec.access),
        "reach": name(spec.reach),
        "undo": name(spec.undo),
        "finishes": name(spec.finishes),
        "touches": spec.touches.iter().map(|part| name(*part)).collect::<Vec<_>>(),
        "summary": spec.summary.en,
        "examples": spec.examples,
        "since": spec.since,
        "help": help,
        // What its dry run answers from: its plan (`commands::perform`), or the policy alone.
        "dry_run": if spec.run.is_some() { crate::control::dry::PLAN } else { crate::control::dry::KIND },
    })
}

/// A row's param as data: as [`param`] gives it, and `"after_key": true` where it is typed after
/// its key (`in Sunday`, `--layer media`, `me 2`), as the structured form puts it in the words.
fn typed_param(given: &Param) -> Value {
    let mut value = param(given);
    if super::structured::typed_after_key(given)
        && let Some(fields) = value.as_object_mut()
    {
        fields.insert("after_key".to_owned(), Value::Bool(true));
    }
    value
}

fn param(given: &Param) -> Value {
    match *given {
        Param::Name { key, of } => json!({"type": "name", "key": key, "of": name(of)}),
        // Its number as any place, so a reader of `unit` goes on as before, and that its id does too.
        Param::Number { key, min, max, unit: Unit::Slide } => json!({
            "type": "number",
            "key": key,
            "min": limit(min),
            "max": limit(max),
            "unit": name(Unit::Place),
            "or_id": true,
        }),
        Param::Number { key, min, max, unit } => json!({
            "type": "number",
            "key": key,
            "min": limit(min),
            "max": limit(max),
            "unit": name(unit),
        }),
        Param::Choice { key, values } => json!({"type": "choice", "key": key, "values": values}),
        Param::Settings { keys } => json!({
            "type": "settings",
            "key": "settings",
            "keys": keys.iter().map(|Key { key, value }| json!({"key": key, "value": param(value)})).collect::<Vec<_>>(),
        }),
        Param::File { key, exists } => json!({"type": "file", "key": key, "exists": exists}),
        Param::Secret { key } => json!({"type": "secret", "key": key}),
        Param::Words { key, most } => {
            json!({"type": "words", "key": key, "most": (most != usize::MAX).then_some(most)})
        }
        // The structured form takes a flag by its word, as it is typed.
        Param::Flag { word } => json!({"type": "flag", "key": word, "word": word}),
        Param::Optional(inner) => {
            let mut value = param(inner);
            if let Some(fields) = value.as_object_mut() {
                fields.insert("optional".to_owned(), Value::Bool(true));
            }
            value
        }
        Param::AfterKey(inner) => {
            let mut value = param(inner);
            if let Some(fields) = value.as_object_mut() {
                fields.insert("after_key".to_owned(), Value::Bool(true));
            }
            value
        }
    }
}

/// A number's limit; none where it has none.
fn limit(value: f64) -> Option<f64> {
    (value.is_finite() && value.abs() != f64::MAX).then_some(value)
}

/// A variant's name, in snake case: `NotButtons` is `not_buttons`.
fn name(value: impl std::fmt::Debug) -> String {
    let mut name = String::new();
    for (at, c) in format!("{value:?}").chars().enumerate() {
        if c.is_ascii_uppercase() {
            if at > 0 {
                name.push('_');
            }
            name.push(c.to_ascii_lowercase());
        } else {
            name.push(c);
        }
    }
    name
}

/// `docs/commands.md`: every row, under its part of the window, with its help's words, what it
/// does, who may send it ([`super::policy`], over its examples) and what it changes. A test holds
/// the file to this.
#[cfg(test)]
pub(crate) fn reference() -> String {
    use super::catalog::{Access, Undo};
    let mut text = String::from(REFERENCE_HEAD);
    // The parts of the window in the order the rows first name them, each with its rows.
    let mut areas: Vec<String> = Vec::new();
    for spec in CATALOG {
        let area = format!("{:?}", spec.area);
        if !areas.contains(&area) {
            areas.push(area);
        }
    }
    let cell = |words: &str| words.replace('|', "\\|");
    for area in areas {
        text.push_str(&format!(
            "\n## {area}\n\n| Command | For example | What it does | Who may send it | What it changes |\n|---|---|---|---|---|\n"
        ));
        for spec in CATALOG.iter().filter(|spec| format!("{:?}", spec.area) == area) {
            let changes = match spec.access {
                Access::Read => "Nothing",
                Access::Live => "What is on screen or playing",
                Access::Prepare => "Adds something new",
                Access::Edit => "Something kept",
                Access::Setup => "The screens' setup",
                Access::Remove => "Deletes, or takes out of a list",
                Access::Configure => "A setting",
                Access::Secret => "A key, a password or a sign-in",
                Access::Machine => "The app or the computer",
            };
            let undo = match spec.undo {
                Undo::Undoable => "; undo takes it back",
                Undo::Irreversible => "; nothing takes it back",
                Undo::Nothing => "",
            };
            text.push_str(&format!(
                "| `{}` | `{}` | {} | {} | {changes}{undo} |\n",
                spec.words.join(" "),
                cell(spec.examples.first().copied().unwrap_or_default()),
                cell(spec.summary.en),
                who_may(spec).join(", ")
            ));
        }
    }
    text
}

/// The top of `docs/commands.md`.
#[cfg(test)]
const REFERENCE_HEAD: &str = "# Commands

<!-- Made from the command catalog by a test in `crates/sp-app/src/commands/render.rs`. Don't edit it by
hand: run the tests with PC_UPDATE_GOLDEN=1 to write it again. -->

Every command SoftPresenter takes, from `sp`, the remote page, paired devices and AI assistants, one
row per shape. `sp help` gives the same commands with more on each; [cli.md](cli.md) says how to use
`sp`, and [remote-api.md](remote-api.md) how a page or a program sends them.

Who may send each:

- **Computer**: `sp` on this computer. It may send every command.
- **Control**: a remote page signed in with the password, or a device paired with editing allowed.
- **Admin**: a remote page signed in with the password only, never a paired device or a Stream Deck
  key.
- **Buttons**: a device paired to run the show.
- **Room**: a phone joined to the room by its code.
- **Read**: a program paired to read.
- **Assistants**: an AI assistant through `sp mcp`, only in the shapes its tools send, once Settings ›
  AI assistants lets it in, and after a yes where its tool asks for one. With Full control chosen
  there, it may send many more than this column shows: [mcp.md](mcp.md) says which it never may.

\"Some shapes\" means the role may send some of the command's shapes and not others: a playlist by
its number but not its name, say, or, for a phone away from a Room box, a transition with no direction.
\"At a Room box\" means the role may send it to a SoftPresenter Room box, and nowhere else.
";

/// Who may send a row's command, by its examples: each role its row is open to, marked where only
/// some of its examples are open to it.
#[cfg(test)]
fn who_may(spec: &Spec) -> Vec<String> {
    use super::policy::{Principal, decide, refused_by_room_box, row_open};
    use crate::remote::policy::{Role, Via};
    let examples: Vec<Vec<String>> = spec
        .examples
        .iter()
        .map(|example| {
            let mut args = super::resolve::tests::received(spec, example);
            if spec.params.iter().any(|param| matches!(param, Param::Secret { .. })) {
                args.pop();
            }
            args
        })
        .collect();
    let mut who = vec!["Computer".to_owned()];
    for (role, said) in
        [(Role::Control, "Control"), (Role::Buttons, "Buttons"), (Role::Room, "Room"), (Role::Read, "Read")]
    {
        if !row_open(role, spec) {
            continue;
        }
        let said = if spec.opens.password { "Admin" } else { said };
        let at_a_box = spec.opens.only_at_a_box || (role == Role::Room && spec.opens.room_at_a_box);
        let said = if at_a_box { format!("{said} (at a Room box)") } else { said.to_owned() };
        let elsewhere = |args: &Vec<String>| at_a_box || refused_by_room_box(role, Via::Paired, false, args).is_none();
        let open = examples
            .iter()
            .filter(|args| decide(Principal::Page { role, via: Via::Password }, args).is_ok() && elsewhere(args));
        who.push(if open.count() == examples.len() { said } else { format!("{said} (some shapes)") });
    }
    if examples.iter().any(|args| decide(Principal::Assistant, args).is_ok()) {
        who.push("Assistants".to_owned());
    }
    who
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// `docs/commands.md` is what the rows make (run with PC_UPDATE_GOLDEN=1 to write it again).
    #[test]
    fn the_command_reference_is_made_from_the_rows() {
        let made = reference();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/commands.md");
        if std::env::var_os("PC_UPDATE_GOLDEN").is_some() {
            std::fs::write(path, &made).expect("docs/commands.md written");
        }
        let kept = std::fs::read_to_string(path).unwrap_or_default().replace("\r\n", "\n");
        assert!(kept == made, "docs/commands.md isn't what the rows make: run the tests with PC_UPDATE_GOLDEN=1");
        for spec in CATALOG {
            assert!(made.contains(spec.summary.en.replace('|', "\\|").as_str()), "{}", spec.id);
        }
    }

    #[test]
    fn the_help_is_control_help_to_the_letter() {
        let made = help();
        let kept = crate::control::HELP;
        if made != kept {
            let at = made.lines().zip(kept.lines()).position(|(made, kept)| made != kept);
            let at = at.unwrap_or(made.lines().count().min(kept.lines().count()));
            panic!(
                "line {}: made “{}”, kept “{}”",
                at + 1,
                made.lines().nth(at).unwrap_or_default(),
                kept.lines().nth(at).unwrap_or_default()
            );
        }
    }

    /// Each line names rows that are in the table, once each; each row is on a line; and the rows
    /// come in the help's order, so that the help can be made by going down the table.
    #[test]
    fn every_line_has_its_rows_and_every_row_a_line_in_order() {
        let mut order = Vec::new();
        let mut commands = 0;
        for line in SECTIONS.iter().flat_map(|section| section.lines) {
            let ids: BTreeSet<_> = line.rows.iter().collect();
            assert_eq!(ids.len(), line.rows.len(), "a row twice on “{}”", line.usage);
            commands += usize::from(!line.rows.is_empty());
            for id in line.rows {
                assert!(CATALOG.iter().any(|spec| spec.id == *id), "the help names {id}, which has no row");
                if !order.contains(id) {
                    order.push(*id);
                }
            }
        }
        // 213 command lines at dev.39, 46 the studio work added, 11 for the switcher's actions and
        // `mixer link`, and the window's show moves made commands since, 6 for the outputs, 1 for
        // pairing to read, 6 for the show keys, 5 for the video inputs, 1 for NDI's state, 8 for
        // upkeep (updates, retries, a new certificate), 1 for a song's loop, 6 for making things
        // in one step, 9 for the overlay pages and 9 for the objects of a slide, a prop, a template
        // or a stage layout, 2 for their builds, 5 for a theme's templates, 3 for the stage
        // layouts and 2 for props, 1 for the lists with revisions, 1 for `until`, 1 for `agents
        // log`, 1 for the lists with each thing's id (`media --ids`…) and 3 for live values on a
        // prop's or a template's objects and the switcher's sound (`prop link`, `theme link`,
        // `atem audio`), and 5 for the assistants' own controls (`agents`, `agents
        // hold|live-lock|stop|undo`), and 3 for a room let go, taken again and its box's main
        // computer (`room release|take|main`), and 2 for an import of songs found (`songs find
        // --report|--undo`), and 1 for `ready`, and 1 for the
        // wall test picture, and 3 for the safety copies (`update copies|put-back|go-back`), and 1
        // for a passage shown only as it was looked up (`bible … --expect`), and 1 for a step that
        // only goes on in what is on screen (`next --going-on`), and 1 for a file copied into the
        // library (`media copy`), and 1 for a countdown that clears after zero (`timer set …
        // clear`), and 2 for a media playlist on the Announcements layer (from one of its items, and
        // whether it always plays there), less the one that gives the general names
        // (`presentation …`), which names words, not a shape of its own,
        // and 2 for a slide's steps: all of them shown, and a song's (`show-all`, `song steps`).
        assert_eq!(commands, 368, "the help's command lines");
        let rows: Vec<_> = CATALOG.iter().map(|spec| spec.id).collect();
        assert_eq!(order, rows, "the rows, in the order the help first names them");
    }

    #[test]
    fn json_gives_every_row_with_its_help() {
        let json = json();
        let commands = json["commands"].as_array().expect("commands");
        assert_eq!(commands.len(), CATALOG.len());
        for command in commands {
            let id = command["id"].as_str().expect("an id");
            assert!(!command["help"].as_array().expect("help").is_empty(), "{id} has no help line");
            assert!(!command["examples"].as_array().expect("examples").is_empty(), "{id} has no example");
        }
        let level = commands.iter().find(|command| command["id"] == "mixer.level").expect("mixer.level");
        assert_eq!(level["access"], "live");
        assert_eq!(level["reach"], "admin");
        assert_eq!(level["words"], json!(["mixer", "level"]));
        assert_eq!(level["params"][0], json!({"type": "name", "key": "strip", "of": "strip"}));
        assert_eq!(level["params"][1]["optional"], true);
        assert_eq!(level["help"][0]["usage"], "mixer level STRIP [main|outN|fxN] DB|up|down|off");
        let pair = commands.iter().find(|command| command["id"] == "remote.pair").expect("remote.pair");
        assert_eq!(pair["reach"], "computer");
        assert_eq!(pair["touches"], json!(["redraw"]));
        // A usage the help breaks over three lines is one line here, and a limit that is none is
        // left out.
        let add = commands.iter().find(|command| command["id"] == "value.add").expect("value.add");
        assert!(add["help"][0]["usage"].as_str().is_some_and(|usage| usage.ends_with("[every=SECONDS|off]")));
        assert_eq!(add["help"][0]["about"], "");
        let item = commands.iter().find(|command| command["id"] == "value.current").expect("value.current");
        assert_eq!(item["params"][1]["max"], Value::Null);
        assert_eq!(item["params"][1]["min"], 1.0);
        // A slide that may be named by its id says so, beside the number it always was.
        let go = commands.iter().find(|command| command["id"] == "go").expect("go");
        let slide = &go["params"][1];
        let slide = slide.get("param").unwrap_or(slide);
        assert_eq!((&slide["unit"], &slide["or_id"]), (&json!("place"), &json!(true)), "{go}");
    }

    /// The help's notes are the two lines that aren't commands.
    #[test]
    fn the_notes_are_the_lines_without_rows() {
        let notes: Vec<_> = SECTIONS
            .iter()
            .flat_map(|section| section.lines)
            .filter(|line| line.rows.is_empty() && !line.usage.is_empty())
            .map(|line| line.usage)
            .collect();
        assert_eq!(notes.len(), 2, "{notes:?}");
    }
}
