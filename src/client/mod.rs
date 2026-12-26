//! Desktop half of claudev voice: hold (or tap) the talk key to speak, and hear Claude's reply.
//! What happens on each key and message is here; keys, mic, voice and tabs are per system.
pub mod options;

#[cfg(windows)]
#[path = "windows.rs"]
mod system;
#[cfg(not(windows))]
#[path = "unix.rs"]
mod system;

use crate::{VERSION, wav};
use base64::Engine;
use options::{Focus, Options};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// What the client needs from the computer it runs on.
pub trait Desktop {
    /// Queue text to be read aloud.
    fn speak(&mut self, text: &str);
    /// Cut off speech, and drop what is queued.
    fn hush(&mut self);
    fn start_recording(&mut self) -> Result<(), String>;
    /// The recording, as 16 kHz mono 16-bit samples.
    fn stop_recording(&mut self) -> Vec<u8>;
    fn beep(&mut self, pitch: u32);
    /// Bring up the terminal tab with this title.
    fn select_tab(&mut self, title: &str, focus: Focus);
}

const RED: &str = "\x1b[97;41m";
const YELLOW: &str = "\x1b[30;103m";
const GREY: &str = "\x1b[90m";
const CYAN: &str = "\x1b[96m";
const MAGENTA: &str = "\x1b[95m";
const WARN: &str = "\x1b[93m";
const END: &str = "\x1b[0m";

/// What was heard, with filler sounds in yellow and text deleted by "correction" in red.
fn show_heard(parts: &Value) {
    let Some(parts) = parts.as_array().filter(|p| !p.is_empty()) else { return };
    print!("{GREY}Heard: {END}");
    for part in parts {
        let text = part[0].as_str().unwrap_or_default();
        match part[1].as_str() {
            Some("deleted") => print!("{RED}{text}{END}"),
            Some("filler") => print!("{YELLOW}[{text}]{END}"),
            _ => print!("{GREY}{text}{END}"),
        }
    }
    println!();
}

/// Is the host's version ahead of ours? A host too old to say is not.
fn newer(theirs: &str, ours: &str) -> bool {
    let numbers = |v: &str| v.split('.').map(|n| n.parse().unwrap_or(0)).collect::<Vec<u32>>();
    !theirs.is_empty() && numbers(theirs) > numbers(ours)
}

pub struct Client<D: Desktop> {
    options: Options,
    desktop: D,
    send: Box<dyn FnMut(Value)>,
    reading: bool,
    recording: bool,
    /// arrived while you were talking
    held: Vec<String>,
    /// typed, not sent yet (--autosend off)
    waiting: Vec<String>,
    last_reply: Vec<String>,
    reply_done: bool,
}

impl<D: Desktop> Client<D> {
    pub fn new(options: Options, desktop: D, send: Box<dyn FnMut(Value)>) -> Self {
        Self { reading: options.unmuted, options, desktop, send, recording: false, held: Vec::new(),
               waiting: Vec::new(), last_reply: Vec::new(), reply_done: true }
    }

    /// With reading off nothing is spoken at all.
    fn say(&mut self, text: &str) {
        if self.reading && self.options.testwav.is_none() && !text.is_empty() {
            self.desktop.speak(text);
        }
    }

    fn send_audio(&mut self, wav: &[u8]) {
        let wav = base64::engine::general_purpose::STANDARD.encode(wav);
        (self.send)(json!({"type": "audio", "autosend": self.options.autosend, "wav": wav}));
    }

    /// The talk key: `down` is whether it is held, `pressed` whether it has just gone down.
    pub fn talk_key(&mut self, down: bool, pressed: bool) {
        if pressed && !self.recording {
            self.desktop.hush(); // don't record our own voice
            // mic first, so words spoken during the beep are not lost
            match self.desktop.start_recording() {
                Ok(()) => {
                    self.recording = true;
                    self.desktop.beep(880);
                    println!("Listening...");
                }
                Err(error) => {
                    println!("{WARN}{error}{END}");
                    self.say("No microphone.");
                }
            }
        } else if self.recording && if self.options.toggle { pressed } else { !down } {
            self.recording = false;
            let pcm = self.desktop.stop_recording();
            // Send before the beep, which takes time. Under ~0.3 s is an accidental tap.
            if pcm.len() > 10_000 {
                self.send_audio(&wav::from_pcm(&pcm));
            }
            self.desktop.beep(520);
            for part in std::mem::take(&mut self.held) {
                self.say(&part);
            }
        }
    }

    pub fn mute_key(&mut self) {
        self.reading = !self.reading;
        self.desktop.hush();
        let state = if self.reading { "Reading on." } else { "Reading off." };
        println!("{state}");
        self.desktop.speak(state); // not say(): "off" must be heard too
    }

    pub fn repeat_key(&mut self) {
        self.desktop.hush();
        for part in self.last_reply.clone() {
            self.say(&part);
        }
    }

    fn update_waiting(&mut self, raw: &str, text: &str) {
        if self.options.autosend {
            return;
        }
        if crate::commands::correct(raw).1 {
            for old in self.waiting.drain(..) {
                println!("{RED}Deleted: {old}{END}");
            }
        }
        let bare = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
        if bare == "send" || bare == "send it" {
            self.waiting.clear();
        } else if !text.trim().is_empty() {
            self.waiting.push(text.to_string());
        }
    }

    /// Handle one message from the bridge. Returns false when a test run is over.
    pub fn receive(&mut self, message: &Value) -> bool {
        let kind = message["type"].as_str().unwrap_or_default();
        let text = message["text"].as_str().unwrap_or_default();
        match kind {
            // first-time download and loading, before "ready"
            "setup" => println!("{text}"),
            "ready" => {
                let how = if self.options.toggle { "Press {} to start, again to send" } else { "Hold {} to talk" };
                println!("Ready. {}, {} to repeat, {} to turn reading on and off. Reading is {}. Ctrl+C quits.",
                         how.replace("{}", &self.options.talk_key), self.options.repeat_key, self.options.mute_key,
                         if self.reading { "on" } else { "off" });
                self.say("Voice ready.");
                let theirs = message["version"].as_str().unwrap_or_default();
                if !self.options.server.is_empty() && newer(theirs, VERSION) {
                    println!("{WARN}The host has a newer version ({theirs}). Update with:{END}\n  {}", update_command());
                }
                if let Some(path) = self.options.testwav.clone() {
                    match std::fs::read(&path) {
                        Ok(bytes) => self.send_audio(&bytes),
                        Err(error) => {
                            println!("Cannot read {}: {error}", path.display());
                            return false;
                        }
                    }
                }
            }
            "heard" => {
                show_heard(&message["parts"]);
                self.update_waiting(message["raw"].as_str().unwrap_or_default(), text);
                println!("{CYAN}You: {}{END}", if text.is_empty() { "(nothing sent)" } else { text });
                if !self.options.autosend {
                    self.say(text); // read back before you send
                }
            }
            "say" | "alert" => {
                if kind == "say" {
                    if self.reply_done {
                        self.last_reply.clear();
                        self.reply_done = false;
                    }
                    self.last_reply.push(text.to_string());
                    println!("Claude: {text}");
                } else {
                    println!("{MAGENTA}{text}{END}");
                }
                if self.recording {
                    self.held.push(text.to_string());
                } else {
                    self.say(text);
                }
            }
            "focus" => self.desktop.select_tab(text, self.options.focus),
            "done" => {
                self.reply_done = true;
                return self.options.testwav.is_none();
            }
            "error" => {
                show_heard(&message["parts"]);
                println!("{WARN}{text}{END}");
                self.say(text);
                return self.options.testwav.is_none();
            }
            _ => {}
        }
        true
    }
}

fn update_command() -> &'static str {
    if cfg!(windows) {
        "irm https://github.com/wantonmeeman/claudev/releases/latest/download/get.ps1 | iex"
    } else {
        "curl -fsSL https://github.com/wantonmeeman/claudev/releases/latest/download/get.sh | sh"
    }
}

/// How to start the bridge on the host: `system` is "linux", "mac", "windows", or what `uname` printed
/// there (nothing on Windows). Paths are relative to the SSH login folder.
fn remote_command(system: &str) -> &'static str {
    if ["linux", "mac", "Linux", "Darwin"].contains(&system.trim()) {
        "claude-voice/bin/claude-voice bridge"
    } else {
        r".\claude-voice\bin\claude-voice.exe bridge"
    }
}

fn start_bridge(server: &str, host: &str) -> Result<Child, String> {
    let mut command = if server.is_empty() {
        let mut command = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
        command.arg("bridge"); // no server: everything on this computer
        command
    } else {
        // ssh asks for a password itself, on the terminal; its errors are left visible too
        println!("Connecting to {server} over SSH. If it asks for a password, type it here.");
        let system = if host.is_empty() {
            let uname = Command::new("ssh").args(["-T", server, "uname"]).stderr(Stdio::piped()).output()
                .map_err(|e| format!("cannot run ssh: {e}"))?;
            if uname.status.code() == Some(255) {
                // 255 is ssh's own failure; a Windows host merely has no uname
                return Err(format!("SSH to {server} failed: {}", String::from_utf8_lossy(&uname.stderr).trim()));
            }
            String::from_utf8_lossy(&uname.stdout).into_owned()
        } else {
            host.to_string()
        };
        let mut command = Command::new("ssh");
        command.args(["-T", "-o", "ServerAliveInterval=15", server, remote_command(&system)]);
        command
    };
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| format!("cannot start the bridge: {e}"))
}

fn stop(mut bridge: Child, input: Option<ChildStdin>) {
    drop(input);
    for _ in 0..50 {
        if matches!(bridge.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = bridge.kill();
}

pub fn run(args: &[String]) -> Result<(), String> {
    let options = options::load(args)?;
    let mut desktop = system::Desktop::new(options.rate, options.volume, options.focus)?;
    // Read the bindings now, so a misspelled key is reported before anything starts.
    let mut keys = match options.testwav {
        Some(_) => None,
        None => Some(system::Keys::new([&options.talk_key, &options.mute_key, &options.repeat_key])?),
    };
    desktop.prepare();
    println!("claude-voice {VERSION}  Connecting...");
    let mut bridge = start_bridge(&options.server, &options.host)?;
    let input = std::sync::Arc::new(std::sync::Mutex::new(bridge.stdin.take()));
    let (lines, received) = mpsc::channel();
    let output = BufReader::new(bridge.stdout.take().expect("piped"));
    std::thread::spawn(move || {
        for line in output.lines().map_while(Result::ok) {
            if lines.send(line).is_err() {
                break;
            }
        }
    });
    let sender = std::sync::Arc::clone(&input);
    let send = Box::new(move |message: Value| {
        if let Some(input) = sender.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
            // a broken connection is noticed by the reader
            let _ = writeln!(input, "{message}").and_then(|()| input.flush());
        }
    });
    let mut client = Client::new(options, desktop, send);
    let mut was = [false; 3];
    let result = loop {
        match received.recv_timeout(Duration::from_millis(20)) {
            Ok(line) => {
                match serde_json::from_str(&line) {
                    Ok(message) if !client.receive(&message) => break Ok(()),
                    Ok(_) => {}
                    Err(_) => println!("{line}"),
                }
                continue; // empty the queue before looking at the keys
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                client.say("Voice connection lost.");
                std::thread::sleep(Duration::from_secs(3));
                break Err("The bridge closed the connection.".to_string());
            }
        }
        if let Some(keys) = &mut keys {
            let down = keys.down();
            client.talk_key(down[0], down[0] && !was[0]);
            if down[1] && !was[1] {
                client.mute_key();
            }
            if down[2] && !was[2] {
                client.repeat_key();
            }
            was = down;
        }
    };
    let input = input.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
    stop(bridge, input);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Fake(Arc<Mutex<Vec<String>>>);

    impl Desktop for Fake {
        fn speak(&mut self, text: &str) {
            self.0.lock().unwrap().push(text.into());
        }
        fn hush(&mut self) {}
        fn start_recording(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn stop_recording(&mut self) -> Vec<u8> {
            vec![0; 20_000]
        }
        fn beep(&mut self, _: u32) {}
        fn select_tab(&mut self, _: &str, _: Focus) {}
    }

    type Log = Arc<Mutex<Vec<String>>>;

    fn client(flags: &[&str]) -> (Client<Fake>, Log, Arc<Mutex<usize>>) {
        let args: Vec<String> = flags.iter().map(|f| f.to_string()).collect();
        let options = options::parse(&args, "{}").unwrap();
        let (fake, sent) = (Fake::default(), Arc::new(Mutex::new(0)));
        let (spoken, count) = (Arc::clone(&fake.0), Arc::clone(&sent));
        (Client::new(options, fake, Box::new(move |_| *count.lock().unwrap() += 1)), spoken, sent)
    }

    #[test]
    fn hold_sends_on_release() {
        let (mut client, _, sent) = client(&[]);
        client.talk_key(true, true);
        client.talk_key(true, false);
        assert_eq!(*sent.lock().unwrap(), 0);
        client.talk_key(false, false);
        assert_eq!(*sent.lock().unwrap(), 1);
    }

    #[test]
    fn toggle_sends_on_the_second_press() {
        let (mut client, _, sent) = client(&["-m", "toggle"]);
        client.talk_key(true, true);
        client.talk_key(false, false);
        assert_eq!(*sent.lock().unwrap(), 0);
        client.talk_key(true, true);
        assert_eq!(*sent.lock().unwrap(), 1);
    }

    #[test]
    fn replies_wait_while_you_talk_and_stay_silent_when_off() {
        let (mut on, spoken, _) = client(&["-u"]);
        on.talk_key(true, true);
        on.receive(&json!({"type": "say", "text": "Done."}));
        assert!(spoken.lock().unwrap().is_empty());
        on.talk_key(false, false);
        assert_eq!(*spoken.lock().unwrap(), ["Done."]);
        let (mut off, spoken, _) = client(&[]);
        off.receive(&json!({"type": "say", "text": "Done."}));
        assert!(spoken.lock().unwrap().is_empty());
    }

    #[test]
    fn newer_hosts_and_remote_paths() {
        assert!(newer("1.10.0", "1.9.0"));
        assert!(!newer("1.9.0", "1.9.0") && !newer("", "1.9.0"));
        assert!(remote_command("Linux\n").starts_with("claude-voice/bin"));
        assert!(remote_command("").contains(".exe") && remote_command("windows").contains(".exe"));
        assert!(remote_command("mac").starts_with("claude-voice/bin"));
    }
}
