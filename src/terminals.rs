//! The bridge's view of every running `claudev`, and which one you are talking to.
use crate::commands::{Command, correct, parse_command};
use crate::speech::to_speech;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Sends a message to the desktop.
pub type Emit = Arc<dyn Fn(&str, &str) + Send + Sync>;

pub fn home() -> PathBuf {
    std::env::home_dir().expect("no home folder")
}

/// Each claudev leaves a small file here saying how to reach it. Tests point this somewhere else.
pub fn run_dir() -> PathBuf {
    std::env::var_os("CLAUDEV_RUN").filter(|v| !v.is_empty()).map_or_else(|| home().join(".claude-voice"), PathBuf::from)
}

/// The files in there hold the tokens that let a program type into your terminal: keep them yours.
pub fn private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    } // on Windows your home folder is already private
    Ok(())
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |t| t.as_secs_f64())
}

/// Is the terminal behind this port still there? An error other than "no" counts as unknown.
pub fn connect(port: u64) -> std::io::Result<TcpStream> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port as u16));
    TcpStream::connect_timeout(&address, Duration::from_millis(500))
}

pub fn gone(error: &std::io::Error) -> bool {
    matches!(error.kind(), std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::TimedOut)
}

/// The `*.term` files in `run`, with their contents.
pub fn registered(run: &Path) -> Vec<(PathBuf, Value)> {
    let Ok(entries) = std::fs::read_dir(run) else { return Vec::new() };
    entries.filter_map(Result::ok).map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "term"))
        .filter_map(|path| {
            let info = serde_json::from_str(&std::fs::read_to_string(&path).ok()?).ok()?;
            Some((path, info))
        })
        .collect()
}

struct Link {
    socket: TcpStream,
    info: Value,
    name: String,
}

impl Link {
    fn typed(&self) -> f64 {
        self.info["typed"].as_f64().unwrap_or(0.0)
    }

    fn number(&self) -> Option<u64> {
        self.info["number"].as_u64().filter(|&n| n > 0)
    }

    fn label(&self) -> String {
        match self.number() {
            Some(number) => format!("terminal {number}, {}", self.name),
            None => self.name.clone(),
        }
    }

    fn send(&mut self, mut message: Value) {
        message["token"] = self.info["token"].clone();
        // a terminal that has gone is noticed by its listener
        let _ = self.socket.write_all(format!("{message}\n").as_bytes());
    }
}

fn flat(text: &str) -> String {
    text.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// Which terminal "switch to <spoken>" means: its number or its name.
fn find<'a>(links: impl Iterator<Item = (&'a PathBuf, &'a str, Option<u64>)>, spoken: &str) -> Option<PathBuf> {
    const WORDS: [&str; 10] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
    let wanted = flat(spoken);
    let short = wanted.strip_prefix("terminal").or_else(|| wanted.strip_prefix("number")).unwrap_or(&wanted);
    let number = WORDS.iter().position(|w| *w == short).map(|i| i as u64 + 1).or_else(|| short.parse().ok());
    for (path, name, theirs) in links {
        let name = flat(name);
        if name == wanted || name == short || number.is_some() && theirs == number {
            return Some(path.clone());
        }
    }
    None
}

#[derive(Default)]
struct State {
    links: BTreeMap<PathBuf, Link>,
    /// (file, time pinned) after "switch to"
    pinned: Option<(PathBuf, f64)>,
}

impl State {
    /// The pinned terminal, until you type somewhere else; otherwise the last one typed in.
    fn target(&mut self) -> Option<PathBuf> {
        let newest = self.links.iter().max_by(|a, b| a.1.typed().total_cmp(&b.1.typed()))?;
        let (newest, typed) = (newest.0.clone(), newest.1.typed());
        if let Some((path, since)) = &self.pinned {
            if self.links.contains_key(path) && typed <= *since {
                return Some(path.clone());
            }
            self.pinned = None;
        }
        Some(newest)
    }
}

/// Every running `claudev`.
pub struct Terminals {
    run: PathBuf,
    emit: Emit,
    state: Mutex<State>,
}

impl Terminals {
    pub fn new(run: PathBuf, emit: Emit) -> Arc<Self> {
        Arc::new(Self { run, emit, state: Mutex::default() })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Pick up terminals as they open.
    pub fn scan(self: &Arc<Self>) {
        let mut state = self.state();
        for (path, info) in registered(&self.run) {
            if let Some(link) = state.links.get_mut(&path) {
                link.info = info;
                continue;
            }
            let Some(port) = info["port"].as_u64() else { continue };
            let socket = match connect(port) {
                Ok(socket) => socket,
                Err(error) => {
                    if gone(&error) {
                        let _ = std::fs::remove_file(&path); // left behind by a killed terminal
                    }
                    continue;
                }
            };
            let Ok(reader) = socket.try_clone() else { continue };
            let name = info["name"].as_str().filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| {
                let cwd = info["cwd"].as_str().unwrap_or_default();
                Path::new(cwd).file_name().map_or_else(|| "home".into(), |n| n.to_string_lossy().into_owned())
            });
            let mut link = Link { socket, info, name };
            link.send(json!({"op": "subscribe"}));
            state.links.insert(path.clone(), link);
            let terminals = Arc::clone(self);
            std::thread::spawn(move || terminals.listen(path, reader));
        }
    }

    fn listen(self: Arc<Self>, path: PathBuf, socket: TcpStream) {
        for line in BufReader::new(socket).lines() {
            let Ok(line) = line else { break };
            let Ok(message) = serde_json::from_str::<Value>(&line) else { break };
            self.event(&path, &message);
        }
        self.state().links.remove(&path);
    }

    fn event(self: &Arc<Self>, path: &Path, message: &Value) {
        self.scan(); // fresh "last typed" times
        let (name, current) = {
            let mut state = self.state();
            let Some(name) = state.links.get(path).map(Link::label) else { return };
            (name, state.target())
        };
        let text = to_speech(message["text"].as_str().unwrap_or_default());
        if message["kind"] == "attention" {
            (self.emit)("alert", &format!("{name} needs you. {text}"));
        } else if current.as_deref() != Some(path) {
            (self.emit)("say", &format!("{name} has finished."));
        } else if !text.is_empty() {
            (self.emit)("say", &text);
        }
        (self.emit)("done", "");
    }

    /// Act on one spoken message: a voice control, or words to type into the target terminal.
    pub fn handle(self: &Arc<Self>, heard: &str, autosend: bool) {
        let (text, corrected) = correct(heard);
        let mut command = Some(parse_command(&text));
        // "send" only means something while typed words are waiting to be sent
        let bare = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
        if !autosend && (bare == "send" || bare == "send it") {
            command = None;
        }
        self.scan();
        let mut state = self.state();
        let Some(mut path) = state.target() else {
            (self.emit)("error", "No Claude terminal is open. Start one with claudev.");
            return;
        };
        if corrected && !autosend {
            state.links.get_mut(&path).expect("target exists").send(json!({"op": "clear"}));
        }
        if text.is_empty() {
            return;
        }
        if let Some(Command::Switch(spoken)) = &command {
            let all = state.links.iter().map(|(path, link)| (path, link.name.as_str(), link.number()));
            match find(all, spoken) {
                Some(found) => return self.switch_to(&mut state, found),
                // not a terminal, so it was meant for Claude
                None => command = Some(Command::Prompt(text.trim().to_string())),
            }
        }
        if command == Some(Command::List) {
            let mut names: Vec<String> = state.links.values().map(Link::label).collect();
            names.sort();
            let on = state.links[&path].label();
            (self.emit)("say", &format!("You are on {on}. Open: {}.", names.join("; ")));
            return;
        }
        let link = state.links.get_mut(&mut path).expect("target exists");
        match command {
            Some(Command::Prompt(prompt)) => link.send(json!({"op": "type", "text": prompt, "submit": autosend})),
            Some(Command::Interrupt) => {
                link.send(json!({"op": "interrupt"}));
                (self.emit)("say", "Interrupted.");
            }
            _ => link.send(json!({"op": "submit"})),
        }
    }

    fn switch_to(&self, state: &mut State, path: PathBuf) {
        let link = &state.links[&path];
        if let Some(number) = link.number() {
            // the desktop selects the tab with this title
            let icon = link.info["icon"].as_str().unwrap_or_default();
            (self.emit)("focus", format!("{icon} {number}, {}", link.name).trim());
        }
        let note = if link.info["attached"] == true {
            " Its replies cannot be read: it is attached to a background session."
        } else {
            ""
        };
        (self.emit)("say", &format!("Now on {}.{note}", link.label()));
        state.pinned = Some((path, now()));
    }

    pub fn interrupt(self: &Arc<Self>) {
        let mut state = self.state();
        if let Some(path) = state.target() {
            state.links.get_mut(&path).expect("target exists").send(json!({"op": "interrupt"}));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_or_name() {
        let (a, b) = (PathBuf::from("a"), PathBuf::from("b"));
        let links = [(&a, "home", Some(1)), (&b, "my build", Some(2))];
        for spoken in ["two", "2", "terminal two", "number 2", "My Build", "terminal my build"] {
            assert_eq!(find(links.into_iter(), spoken), Some(b.clone()), "{spoken}");
        }
        for spoken in ["three", "main branch", "terminal"] {
            assert_eq!(find(links.into_iter(), spoken), None, "{spoken}");
        }
    }
}
