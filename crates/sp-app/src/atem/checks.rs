//! Four checks on what the switcher says, as plain functions: which picture format to send
//! it, whether its keyer is set up for our fill and key, whether our graphics are on air, and
//! whether the sound sent with our fill goes into the program.

use serde::Serialize;

use super::state::{AtemState, MixOption};
use crate::i18n::{t, tf};

/// A picture format, exactly: 23.98 is 24000/1001 and never 24.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct OutputMode {
    pub width: u32,
    pub height: u32,
    /// Pictures a second (fields a second when interlaced), as a fraction.
    pub rate: (u32, u32),
    pub interlaced: bool,
}

impl OutputMode {
    /// The mode as people write it: `1080p23.98`, `1080i50`.
    pub fn name(&self) -> String {
        let scan = if self.interlaced { 'i' } else { 'p' };
        let rate = match self.rate {
            (whole, 1) => whole.to_string(),
            (n, d) => format!("{:.2}", f64::from(n) / f64::from(d)),
        };
        format!("{}{scan}{rate}", self.height)
    }
}

/// The picture format of a video standard, by the switcher's number for it.
pub fn output_mode(standard: u8) -> Option<OutputMode> {
    const NTSC: u32 = 1001;
    let progressive = |width, height, rate| OutputMode { width, height, rate, interlaced: false };
    let interlaced = |width, height, rate| OutputMode { width, height, rate, interlaced: true };
    // The 4K and 8K standards follow one order of rates.
    let large = |width, height, at: u8| {
        let rate = [(24000, NTSC), (24, 1), (25, 1), (30000, NTSC), (50, 1), (60000, NTSC)][usize::from(at)];
        progressive(width, height, rate)
    };
    Some(match standard {
        0 | 2 => interlaced(720, 486, (60000, NTSC)),
        1 | 3 => interlaced(720, 576, (50, 1)),
        4 => progressive(1280, 720, (50, 1)),
        5 => progressive(1280, 720, (60000, NTSC)),
        6 => interlaced(1920, 1080, (50, 1)),
        7 => interlaced(1920, 1080, (60000, NTSC)),
        8 => progressive(1920, 1080, (24000, NTSC)),
        9 => progressive(1920, 1080, (24, 1)),
        10 => progressive(1920, 1080, (25, 1)),
        11 => progressive(1920, 1080, (30000, NTSC)),
        12 => progressive(1920, 1080, (50, 1)),
        13 => progressive(1920, 1080, (60000, NTSC)),
        14..=19 => large(3840, 2160, standard - 14),
        20..=25 => large(7680, 4320, standard - 20),
        26 => progressive(1920, 1080, (30, 1)),
        27 => progressive(1920, 1080, (60, 1)),
        _ => return None,
    })
}

/// How the switcher's video standard is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Standard {
    /// Set by hand on the switcher: it stays.
    Pinned,
    /// Chosen by the first HDMI source plugged in: ours could change it. Pin it.
    Auto,
    /// The switcher didn't say.
    NotSaid,
}

/// Which picture format to send the switcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "format", rename_all = "snake_case")]
pub enum FormatMatch {
    /// The switcher hasn't said its standard yet.
    NotKnown,
    /// A standard this version doesn't know.
    Unknown { standard: u8 },
    /// Send this.
    Use { mode: OutputMode, standard: Standard },
}

pub fn format_match(state: &AtemState) -> FormatMatch {
    let Some(code) = state.video_mode else { return FormatMatch::NotKnown };
    let Some(mode) = output_mode(code) else { return FormatMatch::Unknown { standard: code } };
    let standard = match state.auto_mode {
        Some(auto) if auto.enabled => Standard::Auto,
        Some(_) => Standard::Pinned,
        None => Standard::NotSaid,
    };
    FormatMatch::Use { mode, standard }
}

impl FormatMatch {
    /// Whether an output sending `sent` is in the switcher's format, exactly.
    pub fn agrees_with(&self, sent: &OutputMode) -> bool {
        matches!(self, FormatMatch::Use { mode, .. } if mode == sent)
    }

    /// The warning to show while the switcher chooses its standard by itself.
    pub fn warning(&self) -> Option<String> {
        matches!(self, FormatMatch::Use { standard: Standard::Auto, .. }).then(|| {
            t(
                "integrations.atem.format.auto",
                "The ATEM chooses its video standard from the first HDMI source plugged in, so it can change. Set the standard in ATEM Software Control to keep it.",
            )
            .to_owned()
        })
    }

    pub fn said(&self) -> String {
        match self {
            FormatMatch::NotKnown => {
                t("integrations.atem.format.not_known", "The ATEM hasn't said its video standard yet.").to_owned()
            }
            FormatMatch::Unknown { standard } => tf(
                "integrations.atem.format.unknown",
                "The ATEM is in a video standard this version doesn't know (number {number}).",
                &[("number", &standard.to_string())],
            ),
            FormatMatch::Use { mode, .. } => {
                tf("integrations.atem.format.use", "The ATEM is in {mode}.", &[("mode", &mode.name())])
            }
        }
    }
}

/// How the keyer should be set for our graphics.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct KeyerWanted {
    /// The downstream keyer, counted from 0.
    pub keyer: u8,
    pub fill: u16,
    pub key: u16,
    pub premultiplied: bool,
}

/// One thing wrong with the keyer's setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "problem", rename_all = "snake_case")]
pub enum KeyerProblem {
    /// The switcher has no such keyer (or hasn't said).
    NoKeyer,
    Fill {
        wanted: u16,
        found: u16,
    },
    Key {
        wanted: u16,
        found: u16,
    },
    PremultipliedOff,
    PremultipliedOn,
    /// The key is inverted: the graphics would show where they should be clear.
    Inverted,
}

/// Checks the downstream keyer against what our graphics need: nothing wrong, or exactly what.
pub fn keyer_check(state: &AtemState, wanted: &KeyerWanted) -> Vec<KeyerProblem> {
    let Some(keyer) = state.downstream_keyers.get(&wanted.keyer) else { return vec![KeyerProblem::NoKeyer] };
    let mut problems = Vec::new();
    if keyer.fill != wanted.fill {
        problems.push(KeyerProblem::Fill { wanted: wanted.fill, found: keyer.fill });
    }
    if keyer.key != wanted.key {
        problems.push(KeyerProblem::Key { wanted: wanted.key, found: keyer.key });
    }
    match (wanted.premultiplied, keyer.premultiplied) {
        (true, false) => problems.push(KeyerProblem::PremultipliedOff),
        (false, true) => problems.push(KeyerProblem::PremultipliedOn),
        _ => {}
    }
    if keyer.invert {
        problems.push(KeyerProblem::Inverted);
    }
    problems
}

impl KeyerProblem {
    pub fn said(&self, state: &AtemState, keyer: u8) -> String {
        let number = (u16::from(keyer) + 1).to_string();
        let sources = |wanted: u16, found: u16| (state.input_name(wanted), state.input_name(found));
        match *self {
            KeyerProblem::NoKeyer => {
                tf("integrations.atem.keyer.none", "The ATEM has no downstream keyer {number}.", &[("number", &number)])
            }
            KeyerProblem::Fill { wanted, found } => {
                let (wanted, found) = sources(wanted, found);
                tf(
                    "integrations.atem.keyer.fill",
                    "Downstream keyer {number} takes its fill from {found}, not {wanted}.",
                    &[("number", &number), ("found", &found), ("wanted", &wanted)],
                )
            }
            KeyerProblem::Key { wanted, found } => {
                let (wanted, found) = sources(wanted, found);
                tf(
                    "integrations.atem.keyer.key",
                    "Downstream keyer {number} takes its key from {found}, not {wanted}.",
                    &[("number", &number), ("found", &found), ("wanted", &wanted)],
                )
            }
            KeyerProblem::PremultipliedOff => tf(
                "integrations.atem.keyer.premultiplied_off",
                "Pre Multiplied Key is off on downstream keyer {number}. The graphics need it on.",
                &[("number", &number)],
            ),
            KeyerProblem::PremultipliedOn => tf(
                "integrations.atem.keyer.premultiplied_on",
                "Pre Multiplied Key is on for downstream keyer {number}. The graphics need it off.",
                &[("number", &number)],
            ),
            KeyerProblem::Inverted => tf(
                "integrations.atem.keyer.inverted",
                "Invert Key is on for downstream keyer {number}. The graphics need it off.",
                &[("number", &number)],
            ),
        }
    }
}

/// Where an input is on air, worked out from the keyers themselves (the switcher's own tally
/// may not count a keyer's fill).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct OnAir {
    /// The mix effects whose program it is.
    pub program: Vec<u8>,
    /// The downstream keyers showing it (on air, or fading).
    pub downstream: Vec<u8>,
    /// The upstream keyers showing it, as (mix effect, keyer).
    pub upstream: Vec<(u8, u8)>,
}

impl OnAir {
    pub fn is_on(&self) -> bool {
        !(self.program.is_empty() && self.downstream.is_empty() && self.upstream.is_empty())
    }
}

/// Where `input` is on air: as a program, or as the fill of a keyer that is on.
pub fn on_air(state: &AtemState, input: u16) -> OnAir {
    let mut found = OnAir::default();
    for (&me, mix) in &state.mix_effects {
        if mix.program == Some(input) {
            found.program.push(me);
        }
        found
            .upstream
            .extend(mix.keyers.iter().filter(|(_, key)| key.on_air && key.fill == input).map(|(&k, _)| (me, k)));
    }
    found.downstream.extend(
        state
            .downstream_keyers
            .iter()
            .filter(|(_, key)| (key.on_air || key.in_transition) && key.fill == input)
            .map(|(&keyer, _)| keyer),
    );
    found
}

/// How the sound that comes with our fill is set in the switcher's mixer. The fill is keyed,
/// never put on program, so only On takes the video sound SoftPresenter sends with it into the
/// program: AFV would wait for a cut to the fill that never comes. Off may be meant, where the
/// sound reaches the sound desk another way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FillSound {
    /// Every channel of the fill input is on.
    On,
    /// A channel is off, and none follows the video.
    Off,
    /// A channel follows the video (AFV).
    FollowsVideo,
    /// The switcher hasn't said (no mixer read, or the input has no sound there).
    NotSaid,
}

/// How `fill`'s sound is set, from all its channels (both, when split into mono).
pub fn fill_sound(state: &AtemState, fill: u16) -> FillSound {
    let Some((_, channels)) = state.audio_of(fill) else { return FillSound::NotSaid };
    let mixes: Vec<Option<MixOption>> = channels.iter().map(|channel| channel.mix).collect();
    if mixes.is_empty() || mixes.contains(&None) {
        FillSound::NotSaid
    } else if mixes.contains(&Some(MixOption::Afv)) {
        FillSound::FollowsVideo
    } else if mixes.contains(&Some(MixOption::Off)) {
        FillSound::Off
    } else {
        FillSound::On
    }
}

impl FillSound {
    pub fn said(&self, state: &AtemState, fill: u16) -> String {
        let (input, number) = (state.input_name(fill), fill.to_string());
        let words = [("input", input.as_str()), ("number", number.as_str())];
        match self {
            FillSound::On => tf(
                "integrations.atem.sound.on",
                "The sound of {input} (input {number}) is on in the ATEM\u{2019}s mixer, so the video sound sent with the fill goes into the program.",
                &words,
            ),
            FillSound::Off => tf(
                "integrations.atem.sound.off",
                "The sound of {input} (input {number}) is off in the ATEM\u{2019}s mixer, so the video sound sent with the fill doesn\u{2019}t go into the program.",
                &words,
            ),
            FillSound::FollowsVideo => tf(
                "integrations.atem.sound.afv",
                "The sound of {input} (input {number}) follows the video (AFV) in the ATEM\u{2019}s mixer, so it is heard only while that input is on program. A keyed fill never is: set it to On.",
                &words,
            ),
            FillSound::NotSaid => tf(
                "integrations.atem.sound.not_said",
                "The ATEM hasn\u{2019}t said how the sound of {input} (input {number}) is set.",
                &words,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atem::state::{Audio, AudioChannel, AutoMode, DownstreamKeyer, MixEffect, Mixer, UpstreamKeyer};
    use crate::i18n::{Language, with_language};

    #[test]
    fn the_format_is_exact_so_23_98_is_never_24() {
        let mut state = AtemState::default();
        assert_eq!(format_match(&state), FormatMatch::NotKnown);
        state.video_mode = Some(8);
        let film = OutputMode { width: 1920, height: 1080, rate: (24000, 1001), interlaced: false };
        let whole = OutputMode { rate: (24, 1), ..film };
        let matched = format_match(&state);
        assert_eq!(matched, FormatMatch::Use { mode: film, standard: Standard::NotSaid });
        assert!(matched.agrees_with(&film));
        assert!(!matched.agrees_with(&whole), "24 is not 23.98");
        assert_eq!(film.name(), "1080p23.98");
        state.video_mode = Some(9);
        assert!(format_match(&state).agrees_with(&whole));
        assert!(!format_match(&state).agrees_with(&film));
        assert_eq!(whole.name(), "1080p24");
        state.video_mode = Some(200);
        assert_eq!(format_match(&state), FormatMatch::Unknown { standard: 200 });
    }

    #[test]
    fn every_standard_the_protocol_names_has_its_format() {
        let names: Vec<String> = (0..=27).map(|code| output_mode(code).unwrap().name()).collect();
        assert_eq!(
            names.join(" "),
            "486i59.94 576i50 486i59.94 576i50 720p50 720p59.94 1080i50 1080i59.94 1080p23.98 1080p24 1080p25 \
             1080p29.97 1080p50 1080p59.94 2160p23.98 2160p24 2160p25 2160p29.97 2160p50 2160p59.94 4320p23.98 \
             4320p24 4320p25 4320p29.97 4320p50 4320p59.94 1080p30 1080p60"
        );
        assert!(output_mode(28).is_none());
    }

    #[test]
    fn auto_mode_is_warned_about_and_a_pinned_standard_is_not() {
        let mut state = AtemState { video_mode: Some(13), ..AtemState::default() };
        assert_eq!(format_match(&state).warning(), None, "a switcher that doesn't say isn't warned about");
        state.auto_mode = Some(AutoMode { enabled: true, detected: true });
        assert!(matches!(format_match(&state), FormatMatch::Use { standard: Standard::Auto, .. }));
        let warning = with_language(Language::English, || format_match(&state).warning().unwrap());
        assert!(warning.contains("first HDMI source"));
        state.auto_mode = Some(AutoMode { enabled: false, detected: false });
        assert!(matches!(format_match(&state), FormatMatch::Use { standard: Standard::Pinned, .. }));
        assert_eq!(format_match(&state).warning(), None);
    }

    const WANTED: KeyerWanted = KeyerWanted { keyer: 0, fill: 7, key: 8, premultiplied: true };

    #[test]
    fn the_keyer_check_says_exactly_what_is_wrong() {
        let mut state = AtemState::default();
        assert_eq!(keyer_check(&state, &WANTED), [KeyerProblem::NoKeyer]);
        let good = DownstreamKeyer { fill: 7, key: 8, premultiplied: true, ..DownstreamKeyer::default() };
        state.downstream_keyers.insert(0, good);
        assert_eq!(keyer_check(&state, &WANTED), []);
        state.downstream_keyers.insert(0, DownstreamKeyer { fill: 3010, ..good });
        assert_eq!(keyer_check(&state, &WANTED), [KeyerProblem::Fill { wanted: 7, found: 3010 }]);
        state.downstream_keyers.insert(0, DownstreamKeyer { key: 3011, premultiplied: false, invert: true, ..good });
        assert_eq!(
            keyer_check(&state, &WANTED),
            [KeyerProblem::Key { wanted: 8, found: 3011 }, KeyerProblem::PremultipliedOff, KeyerProblem::Inverted]
        );
        let straight = KeyerWanted { premultiplied: false, ..WANTED };
        state.downstream_keyers.insert(0, good);
        assert_eq!(keyer_check(&state, &straight), [KeyerProblem::PremultipliedOn]);
        assert_eq!(keyer_check(&state, &KeyerWanted { keyer: 1, ..WANTED }), [KeyerProblem::NoKeyer]);
        let said = with_language(Language::English, || KeyerProblem::Fill { wanted: 7, found: 3010 }.said(&state, 0));
        assert_eq!(said, "Downstream keyer 1 takes its fill from 3010, not 7.");
    }

    #[test]
    fn on_air_comes_from_the_keyers_and_the_program() {
        let mut state = AtemState::default();
        state.mix_effects.insert(0, MixEffect { program: Some(1), ..MixEffect::default() });
        let mut keyer = DownstreamKeyer { fill: 7, key: 8, ..DownstreamKeyer::default() };
        state.downstream_keyers.insert(0, keyer);
        assert!(!on_air(&state, 7).is_on(), "set as the fill, but the keyer is off");
        keyer.in_transition = true;
        state.downstream_keyers.insert(0, keyer);
        assert_eq!(on_air(&state, 7).downstream, [0], "fading in counts");
        keyer.in_transition = false;
        keyer.on_air = true;
        state.downstream_keyers.insert(0, keyer);
        assert!(on_air(&state, 7).is_on());
        assert!(!on_air(&state, 8).is_on(), "the key input alone is never the picture");
        assert_eq!(on_air(&state, 1).program, [0]);
        let upstream = UpstreamKeyer { on_air: true, fill: 5, ..UpstreamKeyer::default() };
        state.mix_effects.get_mut(&0).unwrap().keyers.insert(1, upstream);
        assert_eq!(on_air(&state, 5).upstream, [(0, 1)]);
    }

    #[test]
    fn the_fills_sound_is_on_only_when_every_channel_is_on() {
        let mut state = AtemState::default();
        assert_eq!(fill_sound(&state, 7), FillSound::NotSaid);
        let channel = |source: i64, mix: MixOption| AudioChannel {
            source,
            mix: Some(mix),
            offers: MixOption::ALL.to_vec(),
            level: 0,
        };
        let set = |state: &mut AtemState, channels: Vec<AudioChannel>| {
            state.audio = Some(Audio { mixer: Mixer::Fairlight, inputs: [(7, channels)].into() });
        };
        set(&mut state, vec![channel(-65280, MixOption::On)]);
        assert_eq!(fill_sound(&state, 7), FillSound::On);
        assert_eq!(fill_sound(&state, 8), FillSound::NotSaid);
        set(&mut state, vec![channel(-65280, MixOption::Off)]);
        assert_eq!(fill_sound(&state, 7), FillSound::Off);
        set(&mut state, vec![channel(-65280, MixOption::Afv)]);
        assert_eq!(fill_sound(&state, 7), FillSound::FollowsVideo);
        // Split into mono: on only when both are.
        set(&mut state, vec![channel(-256, MixOption::On), channel(-255, MixOption::Off)]);
        assert_eq!(fill_sound(&state, 7), FillSound::Off);
        set(&mut state, vec![channel(-256, MixOption::On), channel(-255, MixOption::On)]);
        assert_eq!(fill_sound(&state, 7), FillSound::On);
        let said = with_language(Language::English, || FillSound::FollowsVideo.said(&state, 7));
        assert_eq!(
            said,
            "The sound of 7 (input 7) follows the video (AFV) in the ATEM\u{2019}s mixer, so it is heard only while that input is on program. A keyed fill never is: set it to On."
        );
    }
}
