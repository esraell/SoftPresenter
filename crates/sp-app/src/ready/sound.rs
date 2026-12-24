//! The output the computer sends sound to: whether there is one, and whether it is muted. Only
//! asked of the system; nothing is opened, played or changed.

/// How the computer's sound output stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sound {
    /// There is one, neither muted nor turned all the way down as far as the computer can tell
    /// (a display over HDMI may keep its level to itself).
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
    /// The computer didn't say, and why.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Unknown(String),
}

/// What an output with this mute and level is.
fn sound_of(output: Option<String>, muted: Option<bool>, level: Option<f32>) -> Sound {
    if muted == Some(true) {
        Sound::Muted { output }
    } else if level.is_some_and(|level| level <= 0.0) {
        Sound::Down { output }
    } else {
        Sound::On { output }
    }
}

#[cfg(target_os = "macos")]
pub fn look() -> Sound {
    match sp_video::output_level() {
        Some(output) => sound_of(output.name, output.muted, output.volume),
        None => Sound::None,
    }
}

#[cfg(windows)]
pub fn look() -> Sound {
    match sp_winapi::speakers() {
        Ok(Some((muted, level))) => sound_of(None, Some(muted), Some(level)),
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
        Ok((sink, mute, volume)) => sound_said(&sink, &mute, &volume),
        Err(why) => Sound::Unknown(why),
    }
}

/// What `pactl` said of the usual output, read.
#[cfg(any(test, not(any(target_os = "macos", windows))))]
fn sound_said(sink: &str, mute: &str, volume: &str) -> Sound {
    // The stand-in the sound server makes when the computer has no output.
    if matches!(sink.trim(), "" | "auto_null") {
        return Sound::None;
    }
    let level =
        volume.split_whitespace().filter_map(|word| word.strip_suffix('%')?.parse::<f32>().ok()).reduce(f32::max);
    sound_of(None, Some(mute.trim().eq_ignore_ascii_case("mute: yes")), level)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_muted_output_and_one_turned_down_are_told_from_one_that_sounds() {
        assert_eq!(sound_of(None, Some(true), Some(0.5)), Sound::Muted { output: None });
        assert_eq!(sound_of(None, Some(false), Some(0.0)), Sound::Down { output: None });
        assert_eq!(sound_of(None, Some(false), Some(0.4)), Sound::On { output: None });
        // A display over HDMI, which tells the computer neither.
        assert_eq!(sound_of(None, None, None), Sound::On { output: None });
    }

    #[test]
    fn what_the_linux_sound_server_says_is_read() {
        let loud = "Volume: front-left: 26214 /  40% / -23.88 dB,   front-right: 0 /   0% / -inf dB\n";
        assert_eq!(sound_said("alsa_output.hdmi\n", "Mute: no\n", loud), Sound::On { output: None });
        assert_eq!(sound_said("alsa_output.hdmi\n", "Mute: yes\n", loud), Sound::Muted { output: None });
        let down = "Volume: front-left: 0 /   0% / -inf dB,   front-right: 0 /   0% / -inf dB\n";
        assert_eq!(sound_said("alsa_output.hdmi\n", "Mute: no\n", down), Sound::Down { output: None });
        assert_eq!(sound_said("auto_null\n", "Mute: no\n", loud), Sound::None);
    }

    /// Asking changes nothing: asked twice, it says the same.
    #[test]
    fn this_computer_is_asked_without_changing_it() {
        assert_eq!(look(), look());
    }
}
