//! claudev: talk to Claude Code from anywhere, and hear it answer.
pub mod asr;
pub mod bridge;
pub mod client;
pub mod commands;
pub mod console;
pub mod doctor;
pub mod hooks;
pub mod host;
pub mod models;
pub mod speech;
pub mod terminals;
pub mod titles;
pub mod wav;

/// Keep in step with `$version` in claude-voice.ps1 and `VERSION` in terminals.py.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A regular expression written once in the code, so compiled once.
macro_rules! re {
    ($pattern:expr) => {{
        static RE: std::sync::LazyLock<fancy_regex::Regex> =
            std::sync::LazyLock::new(|| fancy_regex::Regex::new($pattern).expect("bad pattern"));
        &*RE
    }};
}
pub(crate) use re;
