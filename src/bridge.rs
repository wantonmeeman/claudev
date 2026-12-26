//! Host half of claudev voice. Started by the desktop client, over SSH or directly.
//!
//! stdin,  one JSON object per line: {"type":"audio","wav":<base64>} | {"type":"text","text":..} | {"type":"interrupt"}
//! stdout, one JSON object per line: {"type":"setup"|"ready"|"heard"|"say"|"alert"|"focus"|"done"|"error", "text":..}
use crate::asr::Recognizer;
use crate::commands::{as_sent, heard_parts, remove_fillers};
use crate::terminals::{Terminals, private_dir, run_dir};
use crate::{VERSION, models, wav};
use base64::Engine;
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::sync::Arc;
use std::time::Duration;

fn emit(message: Value) {
    let mut out = std::io::stdout().lock(); // one whole line at a time
    let _ = writeln!(out, "{}", ascii(&message.to_string())).and_then(|()| out.flush());
}

/// Keeps a line safe whatever code page the SSH channel uses.
fn ascii(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    out
}

fn say(kind: &str, text: &str) {
    emit(json!({"type": kind, "text": text}));
}

fn parts(raw: &str) -> Value {
    heard_parts(raw).into_iter().map(|(text, kind)| json!([text, kind])).collect()
}

fn one(line: &str, recognizer: &mut Recognizer, terminals: &Arc<Terminals>) -> Result<(), String> {
    let message: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
    let kind = message["type"].as_str().ok_or("message without a type")?;
    if kind == "interrupt" {
        terminals.interrupt();
        return Ok(());
    }
    let mut raw = message["text"].as_str().unwrap_or_default().to_string();
    let mut text = raw.clone();
    if kind == "audio" {
        let encoded = message["wav"].as_str().ok_or("no audio")?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).map_err(|e| e.to_string())?;
        raw = recognizer.recognize(&wav::samples(&bytes).ok_or("not a WAV file")?)?;
        text = remove_fillers(&raw);
    }
    if text.trim().is_empty() {
        emit(json!({"type": "error", "text": "I didn't catch that.", "parts": parts(&raw)}));
        return Ok(());
    }
    emit(json!({"type": "heard", "text": as_sent(&text), "parts": parts(&raw), "raw": raw}));
    terminals.handle(&text, message["autosend"].as_bool().unwrap_or(true));
    Ok(())
}

/// Serve the desktop until it disconnects.
pub fn run() -> Result<(), String> {
    private_dir(&run_dir()).map_err(|e| e.to_string())?;
    // the desktop shows these; over SSH they are the only sign that something is happening
    let setup = |text: &str| say("setup", text);
    let (model, detector) = models::speech(&setup)?;
    setup("Loading the speech model...");
    let mut recognizer = Recognizer::load(&models::runtime()?, &model, &detector)?;
    let terminals = Terminals::new(run_dir(), Arc::new(say));
    terminals.scan();
    let watcher = Arc::clone(&terminals);
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            watcher.scan();
        }
    });
    emit(json!({"type": "ready", "text": "", "version": VERSION}));
    for line in std::io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        // one bad recording must not end the session; PowerShell may prefix a byte order mark
        if let Err(error) = one(line.trim_start_matches('\u{feff}'), &mut recognizer, &terminals) {
            say("error", &format!("Bridge error: {error}"));
        }
    }
    Ok(())
}
