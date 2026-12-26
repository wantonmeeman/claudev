//! A stand-in for Claude Code in tests: records what is typed and answers through the Stop hook.
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let settings = &args[args.iter().position(|a| a == "--settings").expect("--settings") + 1];
    let settings: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(settings).unwrap()).unwrap();
    let hook = &settings["hooks"]["Stop"][0]["hooks"][0];
    let heard = std::env::var("HEARD").expect("HEARD");
    let _raw = claudev::console::raw().unwrap();
    println!("ready\r");
    let mut line = String::new();
    claudev::console::read_keys(|data| {
        line += data;
        if line.ends_with('\r') {
            std::fs::OpenOptions::new().create(true).append(true).open(&heard).unwrap()
                .write_all(line.as_bytes()).unwrap();
            line.clear();
            ureq::post(hook["url"].as_str().unwrap())
                .header("Authorization", hook["headers"]["Authorization"].as_str().unwrap())
                .send(r#"{"hook_event_name": "Stop", "last_assistant_message": "I heard **you**."}"#)
                .unwrap();
        }
        true
    });
}
