# claudev

Talk to Claude Code and hear it answer while another application has focus, even when Claude Code runs on a different computer.

- **Your words go into the session you type in.** No second chat window.
- **Speech is transcribed on your own computer**, the one running Claude Code. No audio goes to a speech service.
- **One computer or two.** Over SSH, the microphone, keys and voice stay on the computer you are using.

      one computer:   claude-voice  <-->  claudev  -->  Claude Code
      two computers:  claude-voice  <-- ssh -->  claudev  -->  Claude Code

## Install

You need [Claude Code](https://code.claude.com) on the computer where Claude runs. No Python, build tools or admin rights.

Windows (PowerShell):

    irm https://github.com/wantonmeeman/claudev/releases/latest/download/get.ps1 | iex

Linux and macOS:

    curl -fsSL https://github.com/wantonmeeman/claudev/releases/latest/download/get.sh | sh

The installer asks how you will use it:

1. **One computer:** that is all.
2. **Two computers, Claude runs on this one:** it checks the SSH server and shows the address for the other computer.
3. **Two computers, you talk from this one:** give it that address. It saves it and tests the connection.

With two computers, run it on both, the Claude side first. SSH with a password works; you are asked each time `claude-voice` starts. To skip that, set up an [SSH key](https://docs.github.com/en/authentication/connecting-to-github-with-ssh/generating-a-new-ssh-key-and-adding-it-to-the-ssh-agent) and copy it to the other computer.

## Use

1. Run `claudev` instead of `claude`. It takes the same arguments (`claudev --resume`), except `--settings`.
2. Run `claude-voice` in a second terminal, on the computer you talk from. Wait for "Ready".
3. Hold F1, speak, release. Tap F3 to have replies read aloud.

The first start downloads the speech model (648 MB) on the computer running Claude, and shows its progress.

## Platforms

| | Run Claude Code | Talk from |
|---|---|---|
| Windows 10/11 (64-bit Intel or AMD) | yes | yes |
| Linux (Intel/AMD or ARM, glibc 2.35 or newer) | yes | X11 only, not Wayland |
| macOS (Apple chips) | yes | yes |

**How well tested:** Windows is in daily use. Linux and macOS pass automated tests with recorded speech and a stand-in for Claude, but have not been tried with a real microphone and keys. [Reports are welcome.](https://github.com/wantonmeeman/claudev/issues)

Linux also needs `libasound2` (on every computer), and `espeak-ng` where you talk from. On a Mac, allow your terminal under Privacy & Security: Microphone and Input Monitoring.

## Hotkeys (work while a full-screen application has focus)

| Key | Action |
|-----|--------|
| F1 | talk. Default: hold, release to send. With `--mode toggle`: press to start, press again to send |
| F2 | repeat the last thing read |
| F3 | turn reading aloud on and off (starts off) |
| Ctrl+C | quit (in the voice window only) |

On a Mac and many laptops, hold Fn as well to get F1 to F3. To use other keys, see [Options](#options); for example `"talkkey": "~"`.

## Behaviour

- High tone: recording. Low tone: stopped. Taps under 0.3 s are ignored; the limit is 2 minutes.
- Pressing the talk key cuts off speech. Anything that arrives while you talk is read after you release.
- Words are typed into the terminal and submitted, including any half-typed line already there.
- A reply is read when Claude finishes it, not while it is being written.
- Tables are read row by row (first 12). Code over 2 lines is skipped. Links and paths are shortened.
- While reading is off nothing is spoken, including prompts, questions and errors. Only the two tones play.
- Answer permission prompts and questions on the keyboard.
- Voice goes to the terminal you last typed in or focused. Others announce "terminal 2, name has finished".

## Spoken controls

Hesitation sounds ("um", "uh", "er", "ah", "hmm") are removed from what you say; words such as "maybe", "I think", "yeah" and "like" are kept. "You:" in the voice window is exactly what is sent; "Heard:" shows what was said, with removed sounds highlighted in yellow and text deleted by "correction" in red.

| Say | Result |
|-----|--------|
| "... correction ..." | drops everything said before "correction"; alone, it cancels |
| "stop" or "interrupt" | interrupts Claude |
| "switch to two" or "switch to <name>" | voice moves to that terminal until you type in or click another terminal tab |
| "terminal status" | names the current and open terminals |
| "slash compact" | sends `/compact` |

Each `claudev` gets a number, shown with its name in the tab title. The name is the folder, or your own: `claudev -n build`.

## Options

| Flag | Short | Default | Meaning |
|------|-------|---------|---------|
| `--mode` | `-m` | hold | `hold` or `toggle` |
| `--autosend` | `-a` | on | `off` types your words without sending; say "send" or "correction" |
| `--unmuted` | `-u` | | start with reading on |
| `--volume` | `-v` | 5 | speech volume, 1 to 10 (not the tones) |
| `--rate` | `-r` | 5 | speech speed, 1 to 10 |
| `--talkkey` | `-tk` | F1 | a key or combination, e.g. `Ctrl+1`; on Windows also `XButton1` (mouse back) |
| `--repeatkey` | `-rk` | F2 | same form |
| `--mutekey` | `-mk` | F3 | same form |
| `--focus` | `-f` | tab | Windows Terminal only, on "switch to": `tab` selects the tab and keeps focus on your application, `window` also brings it forward, `off` |
| `--server` | `-s` | | `user@host` of the computer running Claude; leave out for this computer |
| `--host` | | | what that computer runs: `windows`, `linux` or `mac`. Saves one connection, and one password prompt |

The application in front receives the hotkeys too, so choose keys it does not use.

## config.json

Put it in the `claude-voice` folder in your home folder to change the defaults. Flags override it. Only include what you want to change.

    {
      "server": "user@host",
      "host": "linux",
      "talkkey": "F1",
      "mode": "hold",
      "autosend": "on",
      "unmuted": false,
      "focus": "tab",
      "rate": 5,
      "volume": 5
    }

## Known limits

- Replies from `claudev attach` are not read: the background session was not started by `claudev`. Use `claudev --resume`.
- The focused window also receives the hotkeys, so whatever F1 to F3 do there (often help and find) happens too.
- "switch to two" is sometimes heard as "switch the terminal too", which goes to Claude. Names are heard more reliably.
- The word "correction" always deletes what came before it, even when you meant it as an ordinary word.
- Switching tabs takes focus from a full-screen application for about 15 ms; some may react. `--focus off` avoids it.
- The programs are not code-signed, so Windows or an antivirus may warn about them.

## Troubleshooting

Run `claude-voice doctor` first (`claude-voice doctor host` on a computer that only runs Claude).

| Problem | Fix |
|---------|-----|
| "No Claude terminal is open" | start Claude with `claudev` |
| Keys do nothing in the full-screen application | it runs as administrator: run `claude-voice` as administrator |
| "No microphone" | set a default recording device |
| "Voice connection lost" or SSH fails | check SSH to the host, then start `claude-voice` again |

## Caution

Spoken words are typed into Claude Code. If you bypass permission prompts, a mis-heard request runs without asking. `--autosend off` lets you check it first.

## Upgrading from 1.x

Close `claudev` and `claude-voice`, then run the installer above on each computer. It removes the old shortcuts and keeps your `config.json`. The default keys changed from `~`, PageUp and PageDown to F1, F2 and F3; to keep the old ones, set `talkkey`, `repeatkey` and `mutekey` there. The `claude-voice.ps1`, `.bat` and Python files from 1.x are no longer used and can be deleted.

## Building from source

Install [Rust](https://rustup.rs) (on Linux also `libasound2-dev`), clone into `claude-voice` in your home folder, then run `build.ps1` or `sh build.sh`. `cargo test` runs the tests.

| File | Job |
|------|-----|
| `src/host.rs` | the `claudev` command: Claude in a pseudo-console |
| `src/bridge.rs`, `src/asr.rs` | speech to text, and the link to the desktop |
| `src/terminals.rs`, `src/hooks.rs` | which terminal you are talking to, and replies from Claude |
| `src/commands.rs`, `src/speech.rs` | what spoken words mean, and turning Markdown into speech |
| `src/client/` | keys, microphone, voice and tabs: `windows.rs` and `unix.rs` |

## License

MIT, see [LICENSE](LICENSE). ONNX Runtime (MIT) is included in the downloads; `models/nemo128.onnx` comes from [onnx-asr](https://github.com/istupakov/onnx-asr) (MIT).
