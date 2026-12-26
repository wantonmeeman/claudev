//! Keys, microphone and voice on Linux (X11) and macOS. Terminal tabs are not switched here.
use super::options::Focus;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::process::{Child, Command};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// --- keys -----------------------------------------------------------------------------------

/// A key or combination by name, lower case: the modifiers, then the key itself.
fn parts(text: &str) -> (Vec<String>, String) {
    let mut parts: Vec<String> = text.split(['+', '-']).map(|p| p.trim().to_lowercase()).collect();
    let key = parts.pop().unwrap_or_default();
    (parts, key)
}

#[cfg(target_os = "linux")]
mod keys {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::ConnectionExt;
    use x11rb::rust_connection::RustConnection;

    /// X11 names keys by "keysym"; a character's is its code.
    fn keysyms(name: &str) -> Option<Vec<u32>> {
        let function = name.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=20).contains(n));
        Some(match name {
            "ctrl" | "control" => vec![0xffe3, 0xffe4], // left and right
            "shift" => vec![0xffe1, 0xffe2],
            "alt" => vec![0xffe9, 0xffea],
            "~" | "`" => vec![0x60],
            "pageup" => vec![0xff55],
            "pagedown" => vec![0xff56],
            "home" => vec![0xff50],
            "end" => vec![0xff57],
            "insert" => vec![0xff63],
            "delete" => vec![0xffff],
            "space" => vec![0x20],
            "tab" => vec![0xff09],
            "enter" => vec![0xff0d],
            "escape" | "esc" => vec![0xff1b],
            "backspace" => vec![0xff08],
            "left" => vec![0xff51],
            "up" => vec![0xff52],
            "right" => vec![0xff53],
            "down" => vec![0xff54],
            "capslock" => vec![0xffe5],
            "pause" => vec![0xff13],
            "printscreen" => vec![0xff61],
            "rcontrolkey" => vec![0xffe4],
            "lcontrolkey" => vec![0xffe3],
            _ => match function {
                Some(n) => vec![0xffbd + n],
                None => {
                    let mut chars = name.chars();
                    match (chars.next(), chars.next()) {
                        (Some(c), None) if c.is_ascii_graphic() => vec![c as u32],
                        _ => return None,
                    }
                }
            },
        })
    }

    pub struct Keys {
        display: RustConnection,
        /// per binding: the key, then each modifier; each as the keycodes that count
        bindings: [Vec<Vec<u8>>; 3],
    }

    impl Keys {
        pub fn new(names: [&String; 3]) -> Result<Self, String> {
            let (display, _) = x11rb::connect(None)
                .map_err(|e| format!("Hotkeys need an X11 session (Wayland does not let programs see keys): {e}"))?;
            let (first, last) = (display.setup().min_keycode, display.setup().max_keycode);
            let map = display.get_keyboard_mapping(first, last - first + 1).map_err(|e| e.to_string())?
                .reply().map_err(|e| e.to_string())?;
            let codes = |name: &str, text: &str| -> Result<Vec<u8>, String> {
                let wanted = keysyms(name).ok_or_else(|| format!("Bad key '{text}'"))?;
                let codes: Vec<u8> = map.keysyms.chunks(map.keysyms_per_keycode as usize).zip(first..=last)
                    .filter(|(syms, _)| syms.iter().any(|s| wanted.contains(s))).map(|(_, code)| code).collect();
                if codes.is_empty() { Err(format!("No key '{text}' on this keyboard")) } else { Ok(codes) }
            };
            let binding = |text: &String| -> Result<Vec<Vec<u8>>, String> {
                let (modifiers, key) = super::parts(text);
                std::iter::once(&key).chain(&modifiers).map(|name| codes(name, text)).collect()
            };
            Ok(Self { bindings: [binding(names[0])?, binding(names[1])?, binding(names[2])?], display })
        }

        pub fn down(&mut self) -> [bool; 3] {
            let Some(held) = self.display.query_keymap().ok().and_then(|c| c.reply().ok()) else {
                return [false; 3];
            };
            let is_down = |code: &u8| held.keys[*code as usize / 8] & (1 << (code % 8)) != 0;
            std::array::from_fn(|i| self.bindings[i].iter().all(|any| any.iter().any(is_down)))
        }
    }
}

#[cfg(target_os = "macos")]
mod keys {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
        fn CGPreflightListenEventAccess() -> bool;
        fn CGRequestListenEventAccess() -> bool;
    }

    /// macOS virtual key codes, for a US keyboard.
    fn codes(name: &str) -> Option<Vec<u16>> {
        const LETTERS: &str = "asdfhgzxcv\u{0}bqweryt123465=97-80]ou[ip\u{0}lj'k;\\,/nm.";
        const FUNCTION: [u16; 20] =
            [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90];
        let function = name.strip_prefix('f').and_then(|n| n.parse::<usize>().ok()).filter(|n| (1..=20).contains(n));
        Some(vec![match name {
            "ctrl" | "control" => return Some(vec![59, 62]),
            "shift" => return Some(vec![56, 60]),
            "alt" => return Some(vec![58, 61]),
            "cmd" => return Some(vec![55, 54]),
            "~" | "`" => 50,
            "pageup" => 116,
            "pagedown" => 121,
            "home" => 115,
            "end" => 119,
            "delete" => 117,
            "space" => 49,
            "tab" => 48,
            "enter" => 36,
            "escape" | "esc" => 53,
            "backspace" => 51,
            "left" => 123,
            "right" => 124,
            "down" => 125,
            "up" => 126,
            "capslock" => 57,
            "rcontrolkey" => 62,
            "lcontrolkey" => 59,
            _ => match function {
                Some(n) => FUNCTION[n - 1],
                None if name.len() == 1 && name != "\u{0}" => LETTERS.chars().position(|c| name.starts_with(c))? as u16,
                None => return None,
            },
        }])
    }

    pub struct Keys([Vec<Vec<u16>>; 3]);

    impl Keys {
        pub fn new(names: [&String; 3]) -> Result<Self, String> {
            let binding = |text: &String| -> Result<Vec<Vec<u16>>, String> {
                let (modifiers, key) = super::parts(text);
                std::iter::once(&key).chain(&modifiers)
                    .map(|name| codes(name).ok_or_else(|| format!("Bad key '{text}'"))).collect()
            };
            let keys = Self([binding(names[0])?, binding(names[1])?, binding(names[2])?]);
            // SAFETY: plain system calls without arguments
            if unsafe { !CGPreflightListenEventAccess() && !CGRequestListenEventAccess() } {
                println!("Allow your terminal under Privacy & Security > Input Monitoring, then start this again.");
            }
            Ok(keys)
        }

        pub fn down(&mut self) -> [bool; 3] {
            // SAFETY: reads the state of one key (0: the whole login session)
            let is_down = |code: &u16| unsafe { CGEventSourceKeyState(0, *code) };
            std::array::from_fn(|i| self.0[i].iter().all(|any| any.iter().any(is_down)))
        }
    }
}

pub use keys::Keys;

// --- voice ----------------------------------------------------------------------------------

/// Reads text aloud with the system's voice, one piece after another.
struct Speaker {
    queue: Sender<(u64, String)>,
    /// (how often hushed, the program speaking now)
    now: Arc<Mutex<(u64, Option<Child>)>>,
}

impl Speaker {
    fn new(rate: i32, volume: i32) -> Self {
        let mac = cfg!(target_os = "macos");
        let program = if mac {
            Some("say")
        } else {
            ["espeak-ng", "espeak"].into_iter().find(|p| crate::console::on_path(p).is_some())
        };
        if program.is_none() {
            println!("No voice found: install espeak-ng to hear replies.");
        }
        let (queue, waiting) = channel::<(u64, String)>();
        let now = Arc::new(Mutex::new((0, None::<Child>)));
        let shared = Arc::clone(&now);
        std::thread::spawn(move || {
            for (asked, text) in waiting {
                let Some(program) = program else { continue };
                let mut command = Command::new(program);
                if mac {
                    command.args(["-r", &(100 + rate * 20).to_string(), "--"])
                        .arg(format!("[[volm {}]] {text}", f64::from(volume) / 10.0));
                } else {
                    command.args(["-s", &(100 + rate * 15).to_string(), "-a", &(volume * 20).to_string(), "--", &text]);
                }
                {
                    let mut now = shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if now.0 != asked {
                        continue; // hushed since it was queued
                    }
                    now.1 = command.spawn().ok();
                }
                loop {
                    std::thread::sleep(Duration::from_millis(50));
                    let mut now = shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if now.1.as_mut().is_none_or(|child| !matches!(child.try_wait(), Ok(None))) {
                        break;
                    }
                }
            }
        });
        Self { queue, now }
    }
}

// --- microphone and beeps -------------------------------------------------------------------

const LONGEST: usize = 120 * 16_000; // samples: two minutes

struct Recording {
    stream: cpal::Stream,
    heard: Arc<Mutex<Vec<f32>>>,
    rate: u32,
}

/// Record in whatever format the device likes; it is made into 16 kHz mono afterwards.
fn record() -> Result<Recording, String> {
    let none = |e: &dyn std::fmt::Display| format!("No microphone: {e}");
    let device = cpal::default_host().default_input_device().ok_or("No microphone")?;
    let config = device.default_input_config().map_err(|e| none(&e))?;
    let (channels, rate) = (config.channels() as usize, config.sample_rate());
    let heard = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&heard);
    let keep = move |samples: &mut dyn Iterator<Item = f32>| {
        let mut heard = sink.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if heard.len() < LONGEST * rate as usize / 16_000 {
            heard.extend(samples.step_by(channels)); // the first channel
        }
    };
    let failed = |error: cpal::Error| println!("Microphone: {error}");
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => device.build_input_stream(
            config.config(), move |data: &[f32], _: &_| keep(&mut data.iter().copied()), failed, None),
        cpal::SampleFormat::I16 => device.build_input_stream(
            config.config(), move |data: &[i16], _: &_| keep(&mut data.iter().map(|&s| f32::from(s) / 32768.0)),
            failed, None),
        other => return Err(format!("No microphone: unsupported sample format {other}")),
    }.map_err(|e| none(&e))?;
    stream.play().map_err(|e| none(&e))?;
    Ok(Recording { stream, heard, rate })
}

/// 16 kHz 16-bit samples from audio at any rate, by drawing straight lines between samples.
fn resample(audio: &[f32], rate: u32) -> Vec<u8> {
    let length = audio.len() as u64 * 16_000 / u64::from(rate.max(1));
    (0..length).flat_map(|i| {
        let at = i as f64 * f64::from(rate) / 16_000.0;
        let (left, part) = (at as usize, (at.fract()) as f32);
        let a = audio[left.min(audio.len() - 1)];
        let b = audio[(left + 1).min(audio.len() - 1)];
        (((a + (b - a) * part).clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()
    }).collect()
}

fn tone(pitch: u32) -> Option<()> {
    let device = cpal::default_host().default_output_device()?;
    let config = device.default_output_config().ok()?;
    if config.sample_format() != cpal::SampleFormat::F32 {
        return None;
    }
    let (channels, rate) = (config.channels() as usize, config.sample_rate() as f32);
    let mut at = 0u32;
    let stream = device.build_output_stream(config.config(), move |out: &mut [f32], _: &_| {
        for frame in out.chunks_mut(channels) {
            let sound = at < (rate * 0.09) as u32;
            let value = 0.18 * (std::f32::consts::TAU * pitch as f32 * at as f32 / rate).sin();
            frame.fill(if sound { value } else { 0.0 });
            at += 1;
        }
    }, |_| {}, None).ok()?;
    stream.play().ok()?;
    std::thread::sleep(Duration::from_millis(120));
    Some(())
}

pub struct Desktop {
    speaker: Speaker,
    recording: Option<Recording>,
}

impl Desktop {
    pub fn new(rate: i32, volume: i32, _focus: Focus) -> Result<Self, String> {
        Ok(Self { speaker: Speaker::new(rate, volume), recording: None })
    }

    pub fn prepare(&mut self) {}
}

impl super::Desktop for Desktop {
    fn speak(&mut self, text: &str) {
        let asked = self.speaker.now.lock().unwrap_or_else(std::sync::PoisonError::into_inner).0;
        let _ = self.speaker.queue.send((asked, text.to_string()));
    }

    fn hush(&mut self) {
        let mut now = self.speaker.now.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        now.0 += 1;
        if let Some(mut child) = now.1.take() {
            let _ = child.kill().and_then(|()| child.wait().map(drop));
        }
    }

    fn start_recording(&mut self) -> Result<(), String> {
        self.recording = Some(record()?);
        Ok(())
    }

    fn stop_recording(&mut self) -> Vec<u8> {
        let Some(recording) = self.recording.take() else { return Vec::new() };
        drop(recording.stream);
        let heard = recording.heard.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        resample(&heard, recording.rate)
    }

    fn beep(&mut self, pitch: u32) {
        tone(pitch);
    }

    fn select_tab(&mut self, _title: &str, _focus: Focus) {}
}
