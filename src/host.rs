//! `claudev`: the normal Claude CLI, plus a local door so the voice bridge can type into it.
//!
//! Claude runs in a pseudo-console. Your keystrokes and its output pass straight through, so it
//! behaves like plain `claude`. All arguments are handed to Claude; `-n NAME` also names the terminal.
use crate::terminals::{connect, gone, home, now, private_dir, registered, run_dir};
use crate::titles::Titles;
use crate::{VERSION, console, hooks};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const ICON: &str = "\u{2733}"; // the mark Claude Code puts in its own tab title

/// What types into Claude. Locked, so a spoken prompt cannot interleave with typing.
type Keys = Arc<Mutex<Box<dyn Write + Send>>>;
type Subscribers = Arc<Mutex<Vec<TcpStream>>>;

fn write(keys: &Keys, text: &str) -> std::io::Result<()> {
    let mut keys = keys.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    keys.write_all(text.as_bytes())?;
    keys.flush()
}

/// No control characters: spoken text must not be able to send escape sequences.
pub fn clean(text: &str) -> String {
    text.chars().filter(|&c| c == '\n' || c >= ' ' && !('\x7f'..='\u{9f}').contains(&c))
        .collect::<String>().trim().to_string()
}

/// The name given with Claude's own -n / --name, which also names the terminal.
pub fn session_name(args: &[String]) -> String {
    for (position, arg) in args.iter().enumerate() {
        let name = if arg == "-n" || arg == "--name" {
            args.get(position + 1).map_or("", String::as_str)
        } else if let Some(name) = arg.strip_prefix("--name=") {
            name
        } else {
            continue;
        };
        return clean(name).replace('\n', " ");
    }
    String::new()
}

/// The lowest number no open terminal is using.
fn free_number(run: &Path) -> u64 {
    let mut used = Vec::new();
    for (path, info) in registered(run) {
        match info["port"].as_u64().map(connect) {
            Some(Ok(_)) => used.extend(info["number"].as_u64()),
            Some(Err(error)) if gone(&error) => {
                let _ = std::fs::remove_file(path); // left behind by a killed terminal
            }
            _ => {}
        }
    }
    (1..).find(|number| !used.contains(number)).expect("some number is free")
}

struct Registry {
    path: PathBuf,
    info: Value,
}

impl Registry {
    fn save(&self) {
        let temp = self.path.with_extension("tmp");
        if std::fs::write(&temp, self.info.to_string()).is_ok() {
            let _ = std::fs::rename(&temp, &self.path);
        }
    }

    /// The bridge sends voice to the terminal that was typed in or focused most recently.
    fn typed(&mut self, at_once: bool) {
        if at_once || now() - self.info["typed"].as_f64().unwrap_or(0.0) > 1.0 {
            self.info["typed"] = json!(now());
            self.save();
        }
    }
}

fn type_prompt(keys: &Keys, text: &str, submit: bool) -> std::io::Result<()> {
    let text = clean(text);
    if text.is_empty() {
        return Ok(());
    }
    let mut keys = keys.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // slash commands are typed; everything else is pasted so newlines don't submit early
    let typed = if text.starts_with('/') { text } else { format!("\x1b[200~{text}\x1b[201~") };
    keys.write_all(typed.as_bytes())?;
    keys.flush()?;
    if submit {
        std::thread::sleep(Duration::from_millis(200));
        keys.write_all(b"\r")?;
        keys.flush()?;
    }
    Ok(())
}

/// One connection from a bridge.
fn serve(connection: TcpStream, token: &str, keys: &Keys, subscribers: &Subscribers) {
    let Ok(reader) = connection.try_clone() else { return };
    for line in BufReader::new(reader).lines() {
        let Ok(line) = line else { break };
        let Ok(message) = serde_json::from_str::<Value>(&line) else { break };
        if !hooks::same(message["token"].as_str().unwrap_or_default(), token) {
            return;
        }
        let done = match message["op"].as_str().unwrap_or_default() {
            "subscribe" => connection.try_clone()
                .map(|c| subscribers.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(c)),
            "type" => type_prompt(keys, message["text"].as_str().unwrap_or_default(),
                                  message["submit"].as_bool().unwrap_or(true)),
            "submit" => write(keys, "\r"),
            "clear" => write(keys, "\x15"), // Ctrl+U clears the line
            "interrupt" => write(keys, "\x1b"),
            _ => Ok(()),
        };
        if done.is_err() {
            break;
        }
    }
}

/// Pass your typing to Claude, and note that this is the terminal you are using.
fn forward_keys(keys: &Keys, registry: &Mutex<Registry>) {
    console::read_keys(|data| {
        if write(keys, data).is_err() {
            return false; // Claude has exited
        }
        let mut registry = registry.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if data.contains("\x1b[I") {
            registry.typed(true); // this tab just got focus
        } else if !data.starts_with('\x1b') {
            registry.typed(false); // other reports from the terminal are not you
        }
        true
    });
}

/// Turn the pseudo-console's bytes into text, keeping a character cut in half for the next read.
pub fn decode(held: &mut Vec<u8>, more: &[u8]) -> String {
    held.extend_from_slice(more);
    let mut out = String::new();
    loop {
        match std::str::from_utf8(held) {
            Ok(text) => {
                out += text;
                held.clear();
                return out;
            }
            Err(error) => {
                let good = error.valid_up_to();
                out += std::str::from_utf8(&held[..good]).expect("checked");
                let Some(bad) = error.error_len() else {
                    held.drain(..good);
                    return out;
                };
                out.push('\u{fffd}');
                held.drain(..good + bad);
            }
        }
    }
}

fn print(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
}

fn claude() -> PathBuf {
    let name = if cfg!(windows) { "claude.exe" } else { "claude" };
    console::on_path(name).unwrap_or_else(|| home().join(".local/bin").join(name))
}

/// Run Claude, and return its exit code.
pub fn run(args: Vec<String>) -> Result<i32, Box<dyn std::error::Error>> {
    let run = run_dir();
    private_dir(&run)?;
    let name = session_name(&args);
    let number = free_number(&run);
    let cwd = std::env::current_dir()?;
    let folder = cwd.file_name().map_or_else(|| "home".into(), |n| n.to_string_lossy().into_owned());
    let label = if name.is_empty() { folder } else { name.clone() };
    let title = format!("\x1b]0;{ICON} {number}, {label}\x07");
    println!("claudev {VERSION}: terminal {number}, {label}");

    let mut random = [0u8; 16];
    getrandom::fill(&mut random)?;
    let token: String = random.iter().map(|b| format!("{b:02x}")).collect();

    let server = TcpListener::bind("127.0.0.1:0")?;
    let subscribers = Subscribers::default();
    let broadcast = {
        let subscribers = Arc::clone(&subscribers);
        move |message: Value| {
            let line = format!("{message}\n");
            subscribers.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
                .retain_mut(|socket| socket.write_all(line.as_bytes()).is_ok());
        }
    };
    let settings = run.join(format!("hooks-{}.json", std::process::id()));
    hooks::write_settings(&settings, hooks::start_server(&token, broadcast)?, &token)?;

    let attached = args.first().is_some_and(|a| a == "attach");
    if attached {
        println!("Voice can type here, but replies will NOT be read: the background session you are attaching to \
                  was not started by claudev.\nFor spoken replies, end it (/stop) and use: claudev --resume");
        std::thread::sleep(Duration::from_secs(4));
    }

    let size = |(columns, rows): (u16, u16)| PtySize { rows, cols: columns, pixel_width: 0, pixel_height: 0 };
    let first = console::size();
    let pair = native_pty_system().openpty(size(first))?;
    let mut command = CommandBuilder::new(claude());
    command.arg("--settings");
    command.arg(&settings);
    command.args(&args);
    command.cwd(&cwd);
    for name in ["CLAUDECODE", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_SESSION_ID",
                 "CLAUDE_CODE_MESSAGING_SOCKET", "CLAUDE_CODE_MESSAGING_TOKEN"] {
        command.env_remove(name);
    }
    command.env("CLAUDE_CODE_DISABLE_TERMINAL_TITLE", "1"); // the tab title is ours

    let restore = console::raw()?; // undone when this goes out of scope
    let mut child = pair.slave.spawn_command(command)?;
    drop(pair.slave);
    let mut output = pair.master.try_clone_reader()?;
    let keys: Keys = Arc::new(Mutex::new(pair.master.take_writer()?));

    let registry = Arc::new(Mutex::new(Registry {
        path: run.join(format!("{}.term", std::process::id())),
        info: json!({"port": server.local_addr()?.port(), "token": token, "cwd": cwd, "typed": now(),
                     "number": number, "name": name, "icon": ICON, "attached": attached}),
    }));
    let path = {
        let registry = registry.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        registry.save();
        registry.path.clone()
    };
    print(&format!("{title}\x1b[?1004h")); // ask the terminal to report focus

    {
        let (keys, token, subscribers) = (Arc::clone(&keys), token.clone(), Arc::clone(&subscribers));
        std::thread::spawn(move || {
            for connection in server.incoming().filter_map(Result::ok) {
                let (keys, token, subscribers) = (Arc::clone(&keys), token.clone(), Arc::clone(&subscribers));
                std::thread::spawn(move || serve(connection, &token, &keys, &subscribers));
            }
        });
    }
    {
        let (keys, registry) = (Arc::clone(&keys), Arc::clone(&registry));
        std::thread::spawn(move || forward_keys(&keys, &registry));
    }
    let printer = std::thread::spawn(move || {
        let mut titles = Titles::new(title);
        let (mut buffer, mut held) = (vec![0u8; 65536], Vec::new());
        while let Ok(read @ 1..) = output.read(&mut buffer) {
            print(&titles.filter(&decode(&mut held, &buffer[..read])));
        }
    });

    let mut last = first;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        std::thread::sleep(Duration::from_millis(100));
        let current = console::size();
        if current != last && pair.master.resize(size(current)).is_ok() {
            last = current;
        }
    };
    // Windows keeps the output open after Claude exits; closing the pseudo-console ends it
    drop(pair.master);
    for _ in 0..20 {
        if printer.is_finished() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(settings);
    print("\x1b[?1004l");
    drop(restore);
    Ok(status.exit_code() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_characters_are_removed() {
        assert_eq!(clean("hi\x1b[201~\r\x03 there"), "hi[201~ there");
    }

    #[test]
    fn name_flag() {
        let args = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        for list in [&["--resume", "-n", "build"][..], &["--name", "build"], &["--name=build"]] {
            assert_eq!(session_name(&args(list)), "build");
        }
        assert_eq!(session_name(&args(&["--resume", "-n"])), "");
    }

    #[test]
    fn characters_cut_in_half_wait_for_the_rest() {
        let (mut held, bytes) = (Vec::new(), "a✳b".as_bytes());
        assert_eq!(decode(&mut held, &bytes[..2]), "a");
        assert_eq!(decode(&mut held, &bytes[2..]), "✳b");
        assert_eq!(decode(&mut held, b"x\xffy"), "x\u{fffd}y");
    }
}
