//! Defaults, then config.json, then flags.
use serde_json::{Map, Value};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Focus {
    /// Select the tab; focus stays where it is.
    Tab,
    /// Also bring the terminal forward.
    Window,
    Off,
}

#[derive(Debug)]
pub struct Options {
    /// user@host; empty runs everything on this computer
    pub server: String,
    /// what the server runs: "windows", "linux" or "mac"; empty asks it over SSH, one more password prompt
    pub host: String,
    /// press to start and again to send, rather than hold
    pub toggle: bool,
    /// off: words are typed, say "send" to submit
    pub autosend: bool,
    pub talk_key: String,
    pub repeat_key: String,
    pub mute_key: String,
    /// start with reading on
    pub unmuted: bool,
    pub focus: Focus,
    /// speech speed, 1-10
    pub rate: i32,
    pub volume: i32,
    /// testing: send this WAV, print the reply, exit
    pub testwav: Option<PathBuf>,
}

const SETTINGS: [&str; 11] =
    ["server", "host", "mode", "autosend", "talkkey", "repeatkey", "mutekey", "unmuted", "rate", "volume", "focus"];

fn setting_of(flag: &str) -> Option<&'static str> {
    Some(match flag {
        "--server" | "-s" => "server",
        "--host" => "host",
        "--mode" | "-m" => "mode",
        "--autosend" | "-a" => "autosend",
        "--talkkey" | "-tk" => "talkkey",
        "--repeatkey" | "-rk" => "repeatkey",
        "--mutekey" | "-mk" => "mutekey",
        "--unmuted" | "-u" => "unmuted",
        "--rate" | "-r" => "rate",
        "--volume" | "-v" => "volume",
        "--focus" | "-f" => "focus",
        "--testwav" => "testwav",
        _ => return None,
    })
}

pub fn parse(args: &[String], config: &str) -> Result<Options, String> {
    let mut settings: Map<String, Value> =
        serde_json::from_str(config.trim_start_matches('\u{feff}')).map_err(|e| format!("config.json: {e}"))?;
    if let Some(unknown) = settings.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
        return Err(format!("Unknown setting '{unknown}' in config.json. Settings: {}", SETTINGS.join(", ")));
    }
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let name = setting_of(flag).ok_or_else(|| format!("Unknown flag '{flag}'"))?;
        let value = if name == "unmuted" {
            Value::Bool(true)
        } else {
            Value::String(args.next().ok_or_else(|| format!("{flag} needs a value"))?.clone())
        };
        settings.insert(name.to_string(), value);
    }
    let text = |name: &str, default: &str| match settings.get(name) {
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
        None => default.to_string(),
    };
    let one_of = |name: &str, default: &str, allowed: &[&str]| {
        let value = text(name, default);
        let found = allowed.iter().position(|a| *a == value);
        found.ok_or_else(|| format!("--{name} takes {}, not '{value}'", allowed.join(" or ")))
    };
    let number = |name: &str| {
        let value = text(name, "5");
        value.parse().ok().filter(|n| (1..=10).contains(n))
            .ok_or_else(|| format!("--{name} takes a number from 1 to 10, not '{value}'"))
    };
    Ok(Options {
        server: text("server", ""),
        host: ["", "windows", "linux", "mac"][one_of("host", "", &["", "windows", "linux", "mac"])?].into(),
        toggle: one_of("mode", "hold", &["hold", "toggle"])? == 1,
        autosend: one_of("autosend", "on", &["on", "off"])? == 0,
        talk_key: text("talkkey", "~"),
        repeat_key: text("repeatkey", "PageUp"),
        mute_key: text("mutekey", "PageDown"),
        unmuted: settings.get("unmuted") == Some(&Value::Bool(true)),
        focus: [Focus::Tab, Focus::Window, Focus::Off][one_of("focus", "tab", &["tab", "window", "off"])?],
        rate: number("rate")?,
        volume: number("volume")?,
        testwav: settings.get("testwav").and_then(Value::as_str).map(PathBuf::from),
    })
}

/// config.json sits next to the program, or in the folder above it (bin/ inside claude-voice).
pub fn load(args: &[String]) -> Result<Options, String> {
    let program = crate::console::program_dir().ok_or("cannot tell where this program is")?;
    let config = program.ancestors().take(2).map(|dir| dir.join("config.json"))
        .find_map(|path| std::fs::read_to_string(path).ok());
    parse(args, config.as_deref().unwrap_or("{}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn flags_override_config() {
        let options = parse(&args(&["-m", "toggle"]), r#"{"mode": "hold", "talkkey": "F8", "rate": "7"}"#).unwrap();
        assert!(options.toggle && options.talk_key == "F8" && options.rate == 7);
    }

    #[test]
    fn the_host_system_can_be_told() {
        assert_eq!(parse(&[], r#"{"host": "linux"}"#).unwrap().host, "linux");
        assert_eq!(parse(&[], "{}").unwrap().host, "");
        assert!(parse(&args(&["--host", "beos"]), "{}").is_err());
    }

    #[test]
    fn bad_settings_are_refused() {
        for config in [r#"{"mode": "tap"}"#, r#"{"rate": 11}"#, r#"{"volume": "loud"}"#, r#"{"colour": 1}"#] {
            assert!(parse(&[], config).is_err(), "{config}");
        }
        assert!(parse(&args(&["--rate"]), "{}").is_err());
    }
}
