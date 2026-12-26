//! `claude-voice doctor [host|client]`: check what claudev needs and say how to fix what is missing.
use crate::{console, hooks, models};
use std::sync::mpsc::channel;
use std::time::Duration;

/// Claude reports its replies over HTTP to this computer; proxies and firewalls can get in the way.
fn hooks_reach_us() -> bool {
    let (sender, received) = channel();
    let Ok(port) = hooks::start_server("check", move |message| drop(sender.send(message))) else { return false };
    let agent: ureq::Agent = ureq::Agent::config_builder().proxy(None)
        .timeout_global(Some(Duration::from_secs(2))).build().into();
    agent.post(format!("http://127.0.0.1:{port}/")).header("Authorization", "Bearer check")
        .send(r#"{"hook_event_name": "Stop"}"#).is_ok()
        && received.recv_timeout(Duration::from_secs(2)).is_ok()
}

#[cfg(windows)]
fn microphones() -> u32 {
    // SAFETY: a count, without arguments
    unsafe { windows_sys::Win32::Media::Audio::waveInGetNumDevs() }
}

#[cfg(not(windows))]
fn microphones() -> u32 {
    use cpal::traits::HostTrait;
    u32::from(cpal::default_host().default_input_device().is_some())
}

type Check = (bool, &'static str, &'static str);

fn checks() -> [(&'static str, &'static str, Vec<Check>); 2] {
    let claude = console::on_path(if cfg!(windows) { "claude.exe" } else { "claude" }).is_some()
        || std::env::home_dir().is_some_and(|home| {
            home.join(".local/bin").join(if cfg!(windows) { "claude.exe" } else { "claude" }).exists()
        });
    let host = vec![
        (claude, "Claude Code", "install it from https://code.claude.com"),
        (models::runtime().is_ok(), "ONNX Runtime", "run the installer"),
        (hooks_reach_us(), "replies can reach claudev", "allow connections to 127.0.0.1"),
    ];
    let download = models::missing() / 1_000_000;
    if download > 0 {
        println!("The speech model ({download} MB) is downloaded on first use.");
    }
    #[allow(unused_mut)]
    let mut talk = vec![(microphones() > 0, "microphone", "set a default recording device")];
    #[cfg(target_os = "linux")]
    talk.push((console::on_path("espeak-ng").or_else(|| console::on_path("espeak")).is_some(),
               "a voice", "install espeak-ng"));
    [("host", "To run Claude here", host), ("client", "To talk from here", talk)]
}

/// With no role, succeed if this computer can do either job: a server needs no microphone.
pub fn run(roles: &[String]) -> bool {
    let mut ready = Vec::new();
    for (role, title, group) in checks() {
        if !roles.is_empty() && !roles.iter().any(|r| r == role) {
            continue;
        }
        println!("{title}");
        for (passed, name, fix) in &group {
            if *passed {
                println!("  ok      {name}");
            } else {
                println!("  MISSING {name}: {fix}");
            }
        }
        ready.push(group.iter().all(|check| check.0));
    }
    if roles.is_empty() { ready.contains(&true) } else { !ready.is_empty() && !ready.contains(&false) }
}
