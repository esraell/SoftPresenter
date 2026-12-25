//! Which sound card the sound output plays through on a box with no window system (a
//! SoftPresenter Room box), and a card played by its ALSA name.
//!
//! **Which card.** A Raspberry Pi's two HDMI outputs have a sound card each (`vc4hdmi0` is
//! HDMI-A-1's, `vc4hdmi1` HDMI-A-2's), and ALSA's default is the first card there is: on a
//! Raspberry Pi 4 that is its headphone socket, and with a fill on one HDMI output and its key
//! on the other it may be the key's. So the app says which display the sound follows
//! ([`follow_display`]: a fill's, never a key's), and the output opens that display's own card,
//! where it has one this knows: the sound then goes with the picture, on the same cable, to
//! whatever takes it (a video switcher's input, a TV). With no screen on a display it is ALSA's
//! default; with only keys on displays, none (ALSA's default may be a key's card). What the
//! system's own settings name always wins: ALSA's `ALSA_CARD` or `ALSA_PCM_CARD`, or an ALSA
//! settings file of the computer's or the user's (`/etc/asound.conf`, `~/.asoundrc`); ALSA's
//! default is opened then.
//!
//! **Playing it.** cpal, which plays the sound everywhere else, opens a card only as ALSA's
//! default or through `plughw`, which a Raspberry Pi's HDMI refuses: it takes IEC958
//! subframes only, which ALSA's own settings for the card make from what is played (its
//! `sysdefault`). So on a Room box the card is opened here by its ALSA name ([`Card`]), at
//! 48 kHz: the rate every HDMI sink with sound must take, the only one a video switcher's
//! inputs say they take ("BMD HDMI": 2 channels at 48 kHz), and the mix's, so nothing is
//! converted on the way. cpal's own choice was 44.1 kHz wherever a device takes it, which ALSA
//! then converted to 48 kHz with its plainest converter. It is played from a thread of its own
//! in the shape cpal plays one: a buffer taken a quarter at a time, each quarter's samples
//! taken as it has room (see `Heard`).

#[cfg(any(target_os = "linux", test))]
use std::path::{Path, PathBuf};

/// Where the sound output goes, as the app last said and the system's settings allow.
#[cfg(any(target_os = "linux", test))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Route {
    /// The display the app said the sound follows ("HDMI-A-1").
    pub display: Option<String>,
    /// That display's own sound card ("vc4hdmi0"), where the sound goes out of it.
    pub card: Option<String>,
    /// What in the system's settings names a card instead ("ALSA_CARD=vc4hdmi1").
    pub named: Option<String>,
    /// Only keys are on displays (and nothing names a card): no card is opened, as ALSA's
    /// default may be a key's.
    pub silent: bool,
}

#[cfg(any(target_os = "linux", test))]
impl Route {
    /// The way for the display of `connector`, among the sound cards `cards` (their ALSA ids),
    /// unless the system's settings name one (`named`). With no display, none at all when only
    /// keys are on displays (`only_keys`).
    pub(super) fn for_display(
        connector: Option<&str>,
        only_keys: bool,
        named: Option<String>,
        cards: &[String],
    ) -> Route {
        let card = connector.filter(|_| named.is_none()).and_then(|connector| card_of(connector, cards));
        let silent = connector.is_none() && only_keys && named.is_none();
        Route { display: connector.map(str::to_owned), card, named, silent }
    }

    /// The ALSA device the output opens: the card's own default (made the way ALSA's settings
    /// for the card make it), or ALSA's default; none when silent.
    pub(super) fn device(&self) -> Option<String> {
        match &self.card {
            Some(card) => Some(format!("sysdefault:CARD={card}")),
            None if self.silent => None,
            None => Some("default".to_owned()),
        }
    }

    /// The device in words, for the log.
    #[cfg(target_os = "linux")]
    pub(super) fn device_words(&self) -> String {
        self.device().unwrap_or_else(|| "no card (only keys are on displays)".to_owned())
    }
}

/// The ALSA ids of the sound cards listed in `/proc/asound/cards`, in its order: the word in
/// brackets after each card's number (" 0 [vc4hdmi0       ]: vc4-hdmi - vc4-hdmi-0").
#[cfg(any(target_os = "linux", test))]
pub(super) fn card_ids(cards: &str) -> Vec<String> {
    cards
        .lines()
        .filter_map(|line| {
            let (number, rest) = line.trim_start().split_once(' ')?;
            number.parse::<u32>().ok()?;
            let id = rest.trim_start().strip_prefix('[')?.split(']').next()?.trim();
            (!id.is_empty()).then(|| id.to_owned())
        })
        .collect()
}

/// The sound card of a display's connector, among `cards`: a Raspberry Pi's HDMI-A-1 has
/// `vc4hdmi0`, its HDMI-A-2 `vc4hdmi1`. None for any other connector, or a card not there.
#[cfg(any(target_os = "linux", test))]
pub(super) fn card_of(connector: &str, cards: &[String]) -> Option<String> {
    let number: u32 = connector.strip_prefix("HDMI-A-")?.parse().ok()?;
    let card = format!("vc4hdmi{}", number.checked_sub(1)?);
    cards.contains(&card).then_some(card)
}

/// What in the system's own settings names the sound card, when something does: ALSA's
/// variables (`var`), or an ALSA settings file of the computer's or the user's that is there
/// (`exists`), which may make ALSA's default any card.
#[cfg(any(target_os = "linux", test))]
pub(super) fn named_by(var: impl Fn(&str) -> Option<String>, exists: impl Fn(&Path) -> bool) -> Option<String> {
    for name in ["ALSA_CARD", "ALSA_PCM_CARD"] {
        if let Some(value) = var(name).filter(|value| !value.trim().is_empty()) {
            return Some(format!("{name}={value}"));
        }
    }
    let set = |name: &str| var(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    let home = set("HOME");
    let config = set("XDG_CONFIG_HOME").or_else(|| home.as_ref().map(|home| home.join(".config")));
    [
        Some(PathBuf::from("/etc/asound.conf")),
        home.map(|home| home.join(".asoundrc")),
        config.map(|c| c.join("alsa/asoundrc")),
    ]
    .into_iter()
    .flatten()
    .find(|file| exists(file))
    .map(|file| file.display().to_string())
}

/// Where the sound goes on a box with no window system, for `sp screens` and `status`.
#[cfg(target_os = "linux")]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SoundWay {
    /// The display the sound follows ("HDMI-A-1"), as the app last said: none while no screen
    /// fills a display.
    pub display: Option<String>,
    /// That display's own sound card ("vc4hdmi0"), when the sound goes out of it.
    pub card: Option<String>,
    /// What in the system's settings names the card instead, when something does
    /// ("ALSA_CARD=vc4hdmi1", "/etc/asound.conf").
    pub named_by: Option<String>,
    /// The ALSA device it is opened on ("sysdefault:CARD=vc4hdmi0", or "default"): none while
    /// only keys are on displays, as ALSA's default may be a key's card.
    pub device: Option<String>,
    /// Open now: the device, its rate and its channels. (The output opens when something plays,
    /// and stays open while anything holds it.)
    pub open: Option<(String, u32, u16)>,
}

#[cfg(target_os = "linux")]
pub(super) use linux::{Card, Playing, note_open, route, told};
#[cfg(target_os = "linux")]
pub use linux::{follow_display, sound_way};

#[cfg(target_os = "linux")]
mod linux {
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::Duration;

    use super::super::Broken;
    use super::super::shared::BROKEN_TOLD;
    use super::{Route, SoundWay, card_ids, named_by};

    /// The way the app last said, and what is open.
    struct Routing {
        route: Route,
        /// Counted up each time the device to open changes: an output open on another moves.
        moved: u64,
        /// The app has said at least once which display the sound follows (or none): a box with
        /// no window system, whose card is opened by name.
        told: bool,
        /// The device open now, its rate and its channels.
        open: Option<(String, u32, u16)>,
    }

    static ROUTING: Mutex<Routing> = Mutex::new(Routing {
        route: Route { display: None, card: None, named: None, silent: false },
        moved: 0,
        told: false,
        open: None,
    });

    fn routing() -> std::sync::MutexGuard<'static, Routing> {
        ROUTING.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The sound output follows the display of this connector ("HDMI-A-1") from now on: out of
    /// that display's own sound card, where it has one this knows, unless the system's settings
    /// name a card; `None`, ALSA's default, or no card at all when only keys are on displays
    /// (`only_keys`: a key's display never carries the sound). An output open on another device
    /// moves at once (what plays goes on from where it would have been). Called by the app
    /// whenever what it chooses changes (not on every look: the system's settings and its
    /// cards are read here). Gives where the sound goes now, when that changed.
    pub fn follow_display(connector: Option<&str>, only_keys: bool) -> Option<SoundWay> {
        let named = named_by(|name| std::env::var(name).ok(), Path::exists);
        let cards = card_ids(&std::fs::read_to_string("/proc/asound/cards").unwrap_or_default());
        let route = Route::for_display(connector, only_keys, named, &cards);
        let mut routing = routing();
        let first = !std::mem::replace(&mut routing.told, true);
        if routing.route == route && !first {
            return None;
        }
        if routing.route.device() != route.device() {
            routing.moved += 1;
        }
        routing.route = route;
        drop(routing);
        Some(sound_way())
    }

    /// Where the sound goes now.
    pub fn sound_way() -> SoundWay {
        let routing = routing();
        let route = &routing.route;
        SoundWay {
            display: route.display.clone(),
            card: route.card.clone(),
            named_by: route.named.clone(),
            device: route.device(),
            open: routing.open.clone(),
        }
    }

    /// Whether the app has said which display the sound follows: the card is opened by name.
    pub(in super::super) fn told() -> bool {
        routing().told
    }

    /// The way now, and how many times the device to open has changed.
    pub(in super::super) fn route() -> (Route, u64) {
        let routing = routing();
        (routing.route.clone(), routing.moved)
    }

    /// Says what is open now (none: nothing).
    pub(in super::super) fn note_open(open: Option<(String, u32, u16)>) {
        routing().open = open;
    }

    /// How long the card's thread waits for room at a time: then it looks whether it is to stop.
    const WAIT: Duration = Duration::from_millis(100);

    /// A card that has taken nothing for this many waits in a row while running has stopped (a
    /// display turned off under its sound): it is said to be broken, and opened again.
    const STALLED_WAITS: u32 = 5;

    /// A sound card opened by its ALSA name, ready to play.
    pub(in super::super) struct Card {
        pcm: alsa::PCM,
        pub device: String,
        pub rate: u32,
        pub channels: u16,
        /// Its buffer, and the part of it taken at a time, in frames.
        pub buffer: u32,
        pub period: u32,
    }

    impl Card {
        /// Opens `device` for stereo at `rate`, with a buffer of `buffer` frames taken a quarter
        /// at a time (or as near as the card can), starting once all but a quarter is filled.
        /// The error says the device and the system's reason.
        pub(in super::super) fn open(device: &str, rate: u32, buffer: u32) -> Result<Card, String> {
            use alsa::pcm::{Access, Format, Frames, HwParams};
            let say = |e: alsa::Error| format!("{device}: {e}");
            let pcm = alsa::PCM::new(device, alsa::Direction::Playback, true).map_err(say)?;
            {
                let asked = HwParams::any(&pcm).map_err(say)?;
                asked.set_access(Access::RWInterleaved).map_err(say)?;
                asked.set_format(Format::s32()).map_err(say)?;
                asked.set_channels(2).map_err(say)?;
                asked.set_rate(rate, alsa::ValueOr::Nearest).map_err(say)?;
                asked.set_period_size_near((buffer / 4) as Frames, alsa::ValueOr::Nearest).map_err(say)?;
                asked.set_buffer_size_near(buffer as Frames).map_err(say)?;
                pcm.hw_params(&asked).map_err(say)?;
            }
            let (buffer, period) = pcm.get_params().map_err(say)?;
            let (rate, channels) = {
                let got = pcm.hw_params_current().map_err(say)?;
                (got.get_rate().map_err(say)?, got.get_channels().map_err(say)?)
            };
            if buffer == 0 || period == 0 || period > buffer {
                return Err(format!("{device}: a buffer of {buffer} frames taken {period} at a time"));
            }
            {
                let wanted = pcm.sw_params_current().map_err(say)?;
                wanted.set_avail_min(period as Frames).map_err(say)?;
                wanted.set_start_threshold((buffer - period) as Frames).map_err(say)?;
                pcm.sw_params(&wanted).map_err(say)?;
            }
            let numbers = |value: u64| u32::try_from(value).unwrap_or(u32::MAX);
            Ok(Card {
                pcm,
                device: device.to_owned(),
                rate,
                channels: u16::try_from(channels).unwrap_or(2),
                buffer: numbers(buffer),
                period: numbers(period),
            })
        }

        /// Plays `source` (its channels' samples side by side, at the card's rate and channels)
        /// on a thread of its own until let go. What goes wrong is told in `broken`: an
        /// underrun it went on from once, a card it can't go on with as broken.
        pub(in super::super) fn play<S>(self, mut source: S, broken: Broken) -> Result<Playing, String>
        where
            S: Iterator<Item = f32> + Send + 'static,
        {
            let stop = Arc::new(AtomicBool::new(false));
            let stopping = stop.clone();
            let device = self.device.clone();
            let thread = std::thread::Builder::new()
                .name("sound-card".to_owned())
                .spawn(move || self.run(&mut source, &stopping, &broken))
                .map_err(|problem| format!("{device}: could not start the sound card's thread: {problem}"))?;
            Ok(Playing { stop, thread: Some(thread) })
        }

        fn run(self, source: &mut impl Iterator<Item = f32>, stop: &AtomicBool, broken: &Broken) {
            let tell = |what: String, times: u32| {
                let mut told = broken.lock().unwrap_or_else(PoisonError::into_inner);
                told.first.get_or_insert(what);
                told.times = told.times.saturating_add(times);
            };
            // After an error: true when the card went on from it (an underrun: made ready again),
            // told once; false when it can't, told as broken.
            let went_on = |e: alsa::Error| match self.pcm.try_recover(e, true) {
                Ok(()) => {
                    tell(format!("{}: {e}", self.device), 1);
                    true
                }
                Err(again) => {
                    tell(format!("{}: {again}", self.device), BROKEN_TOLD);
                    false
                }
            };
            let io = match self.pcm.io_i32() {
                Ok(io) => io,
                Err(e) => return tell(format!("{}: {e}", self.device), BROKEN_TOLD),
            };
            let (frames, channels) = (self.period as usize, usize::from(self.channels.max(1)));
            let mut block = vec![0i32; frames * channels];
            let mut waits = 0;
            while !stop.load(Ordering::Relaxed) {
                // A quarter of room first, then its samples: they are heard all but a quarter of
                // the buffer after they are taken (`Heard::of`), as cpal's are.
                let room = match self.pcm.avail_update() {
                    Ok(room) => room,
                    Err(e) if went_on(e) => continue,
                    Err(_) => return,
                };
                if room < frames as alsa::pcm::Frames {
                    match self.pcm.wait(Some(WAIT.as_millis() as u32)) {
                        Ok(true) => waits = 0,
                        Ok(false) if self.pcm.state() == alsa::pcm::State::Running => {
                            waits += 1;
                            if waits >= STALLED_WAITS {
                                let quiet = WAIT.as_millis() * u128::from(waits);
                                return tell(
                                    format!("{}: the card took no sound for {quiet} ms", self.device),
                                    BROKEN_TOLD,
                                );
                            }
                        }
                        Ok(false) => {}
                        Err(e) if went_on(e) => {}
                        Err(_) => return,
                    }
                    continue;
                }
                for sample in &mut block {
                    *sample = whole(source.next().unwrap_or(0.0));
                }
                let mut at = 0;
                while at < frames && !stop.load(Ordering::Relaxed) {
                    match io.writei(&block[at * channels..]) {
                        Ok(written) => at += written,
                        // No room after all (the card is opened not to wait): waited for here.
                        Err(e) if e.errno() == EAGAIN => {
                            let _ = self.pcm.wait(Some(WAIT.as_millis() as u32));
                        }
                        Err(e) if went_on(e) => {}
                        Err(_) => return,
                    }
                }
            }
        }
    }

    /// The system's "try again" error number (Linux's EAGAIN).
    const EAGAIN: i32 = 11;

    /// A sample as the card takes it: 32 bits, full scale at 1.
    fn whole(sample: f32) -> i32 {
        // (`as` saturates: 1.0 gives i32::MAX.)
        (sample.clamp(-1.0, 1.0) * 2_147_483_648.0) as i32
    }

    /// A card playing: let go, its thread ends and the card is closed.
    pub(in super::super) struct Playing {
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl Drop for Playing {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn a_sample_is_made_whole_at_full_scale_without_wrapping() {
            assert_eq!(super::whole(0.0), 0);
            assert_eq!(super::whole(1.0), i32::MAX);
            assert_eq!(super::whole(-1.0), i32::MIN);
            assert_eq!(super::whole(4.0), i32::MAX, "louder than full scale is held there");
            assert_eq!(super::whole(0.5), 1 << 30);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PI5: &str = " 0 [vc4hdmi0       ]: vc4-hdmi - vc4-hdmi-0\n                      vc4-hdmi-0\n 1 [vc4hdmi1       ]: vc4-hdmi - vc4-hdmi-1\n                      vc4-hdmi-1\n";
    const PI4: &str = " 0 [Headphones     ]: bcm2835_headpho - bcm2835 Headphones\n                      bcm2835 Headphones\n 1 [vc4hdmi0       ]: vc4-hdmi - vc4-hdmi-0\n                      vc4-hdmi-0\n 2 [vc4hdmi1       ]: vc4-hdmi - vc4-hdmi-1\n                      vc4-hdmi-1\n";

    #[test]
    fn the_cards_are_read_as_the_system_lists_them() {
        assert_eq!(card_ids(PI5), ["vc4hdmi0", "vc4hdmi1"]);
        assert_eq!(card_ids(PI4), ["Headphones", "vc4hdmi0", "vc4hdmi1"]);
        assert_eq!(card_ids("--- no soundcards ---\n"), Vec::<String>::new());
        assert_eq!(card_ids(""), Vec::<String>::new());
    }

    /// A Raspberry Pi's HDMI-A-1 has vc4hdmi0 and HDMI-A-2 vc4hdmi1, whatever card comes first
    /// (a Pi 4's headphone socket); a connector with no card this knows has none.
    #[test]
    fn each_hdmi_output_has_its_own_card_and_nothing_else_has_one() {
        for cards in [card_ids(PI5), card_ids(PI4)] {
            assert_eq!(card_of("HDMI-A-1", &cards).as_deref(), Some("vc4hdmi0"));
            assert_eq!(card_of("HDMI-A-2", &cards).as_deref(), Some("vc4hdmi1"));
            assert_eq!(card_of("HDMI-A-3", &cards), None, "no third card");
            assert_eq!(card_of("HDMI-A-0", &cards), None);
            assert_eq!(card_of("DSI-1", &cards), None);
            assert_eq!(card_of("Composite-1", &cards), None);
        }
        // Another computer's HDMI (its sound on one card with a device for each output): not known.
        assert_eq!(card_of("HDMI-A-1", &["PCH".to_owned(), "NVidia".to_owned()]), None);
    }

    /// The fill's display's card, unless the system's settings name a card: then ALSA's
    /// default, whatever the display.
    #[test]
    fn the_sound_follows_the_display_unless_the_systems_settings_name_a_card() {
        let cards = card_ids(PI4);
        let fill = Route::for_display(Some("HDMI-A-2"), false, None, &cards);
        assert_eq!(fill.card.as_deref(), Some("vc4hdmi1"));
        assert_eq!(fill.device().as_deref(), Some("sysdefault:CARD=vc4hdmi1"));
        let named = Route::for_display(Some("HDMI-A-2"), false, Some("ALSA_CARD=vc4hdmi0".to_owned()), &cards);
        assert_eq!((named.card.as_deref(), named.device().as_deref()), (None, Some("default")));
        assert_eq!(named.display.as_deref(), Some("HDMI-A-2"), "the display it would follow is still said");
        let none = Route::for_display(None, false, None, &cards);
        assert_eq!(
            (none.display.as_deref(), none.card.as_deref(), none.device().as_deref()),
            (None, None, Some("default"))
        );
        let unknown = Route::for_display(Some("DSI-1"), false, None, &cards);
        assert_eq!(unknown.device().as_deref(), Some("default"));
    }

    /// Only a key on a display (its fill's unplugged): no card, as ALSA's default is the first
    /// card, which may be the key's; unless the system's settings name one.
    #[test]
    fn with_only_a_key_on_a_display_no_card_is_opened() {
        let cards = card_ids(PI5);
        let keys = Route::for_display(None, true, None, &cards);
        assert!(keys.silent);
        assert_eq!(keys.device(), None);
        let named = Route::for_display(None, true, Some("/etc/asound.conf".to_owned()), &cards);
        assert_eq!(named.device().as_deref(), Some("default"), "the system's settings win");
        // A fill there: its card, keys or not.
        assert_eq!(
            Route::for_display(Some("HDMI-A-1"), true, None, &cards).device().as_deref(),
            Some("sysdefault:CARD=vc4hdmi0")
        );
    }

    #[test]
    fn the_systems_settings_name_a_card_by_alsas_variables_or_a_settings_file() {
        // (With `/` where these tests run on Windows too, which joins paths with `\`.)
        fn named_by(var: impl Fn(&str) -> Option<String>, exists: impl Fn(&Path) -> bool) -> Option<String> {
            super::named_by(var, exists).map(|name| name.replace('\\', "/"))
        }
        let none = |_: &Path| false;
        let vars = |set: &'static [(&'static str, &'static str)]| {
            move |name: &str| set.iter().find(|(key, _)| *key == name).map(|(_, value)| (*value).to_owned())
        };
        assert_eq!(named_by(vars(&[("HOME", "/root")]), none), None);
        assert_eq!(named_by(vars(&[("ALSA_CARD", "vc4hdmi1")]), none).as_deref(), Some("ALSA_CARD=vc4hdmi1"));
        assert_eq!(named_by(vars(&[("ALSA_PCM_CARD", "1")]), none).as_deref(), Some("ALSA_PCM_CARD=1"));
        assert_eq!(named_by(vars(&[("ALSA_CARD", " ")]), none), None, "set to nothing names nothing");
        let file = |wanted: &'static str| move |path: &Path| path == Path::new(wanted);
        assert_eq!(named_by(vars(&[]), file("/etc/asound.conf")).as_deref(), Some("/etc/asound.conf"));
        assert_eq!(
            named_by(vars(&[("HOME", "/home/sp")]), file("/home/sp/.asoundrc")).as_deref(),
            Some("/home/sp/.asoundrc")
        );
        assert_eq!(
            named_by(vars(&[("HOME", "/home/sp")]), file("/home/sp/.config/alsa/asoundrc")).as_deref(),
            Some("/home/sp/.config/alsa/asoundrc")
        );
        assert_eq!(
            named_by(vars(&[("HOME", "/home/sp"), ("XDG_CONFIG_HOME", "/cfg")]), file("/cfg/alsa/asoundrc")).as_deref(),
            Some("/cfg/alsa/asoundrc")
        );
    }
}
