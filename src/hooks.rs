//! Claude Code hooks: how replies, questions and permission prompts reach claudev.
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;

/// The message for the bridge that a hook payload turns into, if any.
pub fn describe(data: &Value) -> Option<Value> {
    let attention = |text: &str| Some(json!({"kind": "attention", "text": text}));
    match data["hook_event_name"].as_str()? {
        "Stop" => Some(json!({"kind": "finished", "text": data["last_assistant_message"].as_str().unwrap_or("")})),
        "Notification" => attention(data["message"].as_str().unwrap_or("")),
        "PreToolUse" if data["tool_name"] == "ExitPlanMode" => attention("A plan is waiting for your approval."),
        "PreToolUse" => {
            let empty = Vec::new();
            let questions = data["tool_input"]["questions"].as_array().unwrap_or(&empty);
            let spoken: Vec<String> = questions.iter().map(|q| {
                let options: Vec<&str> = q["options"].as_array().unwrap_or(&empty).iter()
                    .map(|o| o["label"].as_str().unwrap_or("")).collect();
                format!("{} Options: {}", q["question"].as_str().unwrap_or(""), options.join(", "))
            }).collect();
            attention(&format!("A question is on screen. {}", spoken.join(" ")))
        }
        _ => None,
    }
}

/// Listen on this machine only for hook events carrying `token`. Returns the port.
pub fn start_server(token: &str, on_message: impl Fn(Value) + Send + 'static) -> std::io::Result<u16> {
    let server = tiny_http::Server::http("127.0.0.1:0").map_err(std::io::Error::other)?;
    let port = server.server_addr().to_ip().expect("an IP listener").port();
    let expected = format!("Bearer {token}");
    std::thread::spawn(move || {
        // nothing is printed here: it would land in Claude's screen
        for mut request in server.incoming_requests() {
            let allowed = request.headers().iter()
                .any(|h| h.field.equiv("Authorization") && same(h.value.as_str(), &expected));
            let mut body = String::new();
            let read = request.as_reader().take(16 << 20).read_to_string(&mut body);
            let status = if allowed { 200 } else { 403 };
            let _ = request.respond(tiny_http::Response::empty(status));
            if allowed && read.is_ok()
                && let Some(message) = serde_json::from_str(&body).ok().as_ref().and_then(describe)
            {
                on_message(message);
            }
        }
    });
    Ok(port)
}

/// Compare secrets in constant time.
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |differ, (x, y)| differ | (x ^ y)) == 0
}

/// A settings file that adds the hooks to one Claude launch, leaving your own settings alone.
pub fn write_settings(path: &Path, port: u16, token: &str) -> std::io::Result<()> {
    let hook = json!({"type": "http", "url": format!("http://127.0.0.1:{port}/"), "timeout": 2,
                      "headers": {"Authorization": format!("Bearer {token}")}});
    let settings = json!({"hooks": {
        "Stop": [{"hooks": [hook]}],
        "Notification": [{"matcher": "permission_prompt|elicitation_dialog", "hooks": [hook]}],
        "PreToolUse": [{"matcher": "AskUserQuestion|ExitPlanMode", "hooks": [hook]}],
    }});
    std::fs::write(path, settings.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payloads() {
        assert_eq!(describe(&json!({"hook_event_name": "Stop"})), Some(json!({"kind": "finished", "text": ""})));
        let asked = describe(&json!({"hook_event_name": "PreToolUse", "tool_name": "AskUserQuestion",
            "tool_input": {"questions": [{"question": "Which?", "options": [{"label": "A"}]}]}})).unwrap();
        assert!(asked["text"].as_str().unwrap().contains("Which? Options: A"));
    }
}
