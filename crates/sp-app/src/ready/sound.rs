//! The output the computer sends sound to: whether there is one, and whether it is muted. Only
//! asked of the system; nothing is opened, played or changed.

/// How the computer's sound output stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sound {
    /// There is one, and it says that it isn't muted and is turned up.
    On {
        output: Option<String>,
    },
    None,
    Muted {
        output: Option<String>,
    },
    /// Turned all the way down.
    Down {
        output: Option<String>,
    },
    /// Under a tenth: hardly heard.
    Low {
        output: Option<String>,
        percent: u64,
    },
    /// There is one, which keeps its level to itself, as a display over HDMI or a sound card
    /// with a knob of its own may.
    Untold {
        output: Option<String>,
    },
    /// The computer didn't say, and why.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Unknown(String),
}

/// Under this much of its level an output, the music or the videos are hardly heard.
pub const HARDLY: f32 = 0.1;

/// What an output with this mute and level is. Only one that tells its level is known to be on.
fn sound_of(output: Option<String>, muted: Option<bool>, level: Option<f32>) -> Sound {
    match level {
        _ if muted == Some(true) => Sound::Muted { output },
        None => Sound::Untold { output },
        Some(level) if level <= 0.0 => Sound::Down { output },
        Some(level) if level < HARDLY => {
            Sound::Low { output, percent: (f64::from(level) * 100.0).round().max(1.0) as u64 }
        }
        Some(_) => Sound::On { output },
    }
}

#[cfg(target_os = "macos")]
pub fn look() -> Sound {
    match sp_video::output_level() {
        Some(output) => sound_of(output.name, output.muted, output.volume),
        None => Sound::None,
    }
}

/// What Windows calls the output it sends sound to, from the sound library the music plays with.
/// Nothing is opened.
#[cfg(windows)]
fn name() -> Option<String> {
    use rodio::cpal::traits::{DeviceTrait, HostTrait};
    rodio::cpal::default_host().default_output_device()?.name().ok().filter(|name| !name.trim().is_empty())
}

#[cfg(windows)]
pub fn look() -> Sound {
    match sp_winapi::speakers() {
        Ok(Some((muted, level))) => sound_of(name(), Some(muted), Some(level)),
        Ok(None) => Sound::None,
        Err(why) => Sound::Unknown(why),
    }
}

/// Asked of the desktop's sound server with its own program, as an app's sound goes through it.
#[cfg(not(any(target_os = "macos", windows)))]
pub fn look() -> Sound {
    let ask = |args: &[&str]| -> Result<String, String> {
        let output = std::process::Command::new("pactl")
            .args(args)
            .env("LC_ALL", "C")
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|error| format!("pactl: {error}"))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            Err(format!("pactl: {}", String::from_utf8_lossy(&output.stderr).trim()))
        }
    };
    let said = ask(&["get-default-sink"]).and_then(|sink| {
        Ok((sink, ask(&["get-sink-mute", "@DEFAULT_SINK@"])?, ask(&["get-sink-volume", "@DEFAULT_SINK@"])?))
    });
    match said {
        Ok((sink, mute, volume)) => {
            let sinks = ask(&["list", "sinks"]).unwrap_or_default();
            sound_said(&sink, &mute, &volume, called(&sinks, sink.trim()))
        }
        Err(why) => Sound::Unknown(why),
    }
}

/// What people call the output `sink`, in `pactl list sinks`.
#[cfg(any(test, not(any(target_os = "macos", windows))))]
fn called(sinks: &str, sink: &str) -> Option<String> {
    let mut lines = sinks.lines().map(str::trim);
    lines.find(|line| line.strip_prefix("Name: ") == Some(sink))?;
    let words =
        lines.take_while(|line| !line.starts_with("Name: ")).find_map(|line| line.strip_prefix("Description: "));
    words.map(str::to_owned).filter(|words| !words.is_empty() && words != "(null)")
}

/// What `pactl` said of the usual output, read.
#[cfg(any(test, not(any(target_os = "macos", windows))))]
fn sound_said(sink: &str, mute: &str, volume: &str, name: Option<String>) -> Sound {
    // The stand-in the sound server makes when the computer has no output.
    if matches!(sink.trim(), "" | "auto_null") {
        return Sound::None;
    }
    let level =
        volume.split_whitespace().filter_map(|word| word.strip_suffix('%')?.parse::<f32>().ok()).reduce(f32::max);
    sound_of(name, Some(mute.trim().eq_ignore_ascii_case("mute: yes")), level)
}

/// Opens the computer's own page of its sound, for a person to turn it up on: Apple's by the name
/// its settings have long answered to, Microsoft's as it documents it, and on Linux the settings
/// of whichever desktop is there.
pub fn open_settings() -> std::io::Result<()> {
    if cfg!(target_os = "macos") {
        return crate::canva::open_page("x-apple.systempreferences:com.apple.preference.sound");
    }
    if cfg!(windows) {
        return crate::canva::open_page("ms-settings:sound");
    }
    let desktops =
        [("gnome-control-center", "sound"), ("systemsettings", "kcm_pulseaudio"), ("cinnamon-settings", "sound")];
    let mut opened = Err(std::io::ErrorKind::NotFound.into());
    for (program, page) in desktops {
        opened = std::process::Command::new(program).arg(page).spawn().map(|_| ());
        if opened.is_ok() {
            break;
        }
    }
    opened
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_output_that_tells_its_level_is_on() {
        let output = || Some("Speakers".to_owned());
        let said = |muted, level| sound_of(output(), muted, level);
        assert_eq!(said(Some(true), Some(0.5)), Sound::Muted { output: output() });
        assert_eq!(said(Some(true), None), Sound::Muted { output: output() });
        assert_eq!(said(Some(false), Some(0.0)), Sound::Down { output: output() });
        assert_eq!(said(Some(false), Some(0.01)), Sound::Low { output: output(), percent: 1 });
        assert_eq!(said(Some(false), Some(0.4)), Sound::On { output: output() });
        assert_eq!(said(None, Some(0.4)), Sound::On { output: output() });
        // A display over HDMI, which tells the computer nothing, or only that it isn't muted.
        assert_eq!(said(None, None), Sound::Untold { output: output() });
        assert_eq!(said(Some(false), None), Sound::Untold { output: output() });
    }

    #[test]
    fn what_the_linux_sound_server_says_is_read() {
        let said = |sink, mute, volume| sound_said(sink, mute, volume, None);
        let loud = "Volume: front-left: 26214 /  40% / -23.88 dB,   front-right: 0 /   0% / -inf dB\n";
        assert_eq!(said("alsa_output.hdmi\n", "Mute: no\n", loud), Sound::On { output: None });
        assert_eq!(said("alsa_output.hdmi\n", "Mute: yes\n", loud), Sound::Muted { output: None });
        let down = "Volume: front-left: 0 /   0% / -inf dB,   front-right: 0 /   0% / -inf dB\n";
        assert_eq!(said("alsa_output.hdmi\n", "Mute: no\n", down), Sound::Down { output: None });
        assert_eq!(said("auto_null\n", "Mute: no\n", loud), Sound::None);
        let sinks =
            "Sink #1\n\tName: other\n\tDescription: Other\nSink #2\n\tName: alsa_output.hdmi\n\tDescription: Hall TV\n";
        assert_eq!(called(sinks, "alsa_output.hdmi").as_deref(), Some("Hall TV"));
        assert_eq!(called(sinks, "gone"), None);
    }

    /// Asking changes nothing: asked twice, it says the same.
    #[test]
    fn this_computer_is_asked_without_changing_it() {
        assert_eq!(look(), look());
    }
}
