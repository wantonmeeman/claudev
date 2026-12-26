# claudev

Talk to Claude Code and hear its replies while another application has focus, even when Claude Code is running on a different computer.

- **Your words go into the session you type in.** No second chat window.
- **Speech stays on your computers.** Transcription runs on the machine that runs Claude Code.
- **One computer or two.** Over SSH, the microphone, keys and voice stay on the PC you are using.

    one computer:   claude-voice  <-->  claudev  -->  Claude Code
    two computers:  claude-voice  <-- ssh -->  claudev  -->  Claude Code

## Platforms

| | Run Claude Code (`claudev`) | Talk from (`claude-voice`) |
|---|---|---|
| Windows 10/11 | yes | yes |
| Linux | yes | X11 only, not Wayland. Not yet tried with a real microphone |
| macOS | not yet tried on a Mac | not yet tried on a Mac |

Any client in the table can talk to any host. Switching terminal tabs by voice is Windows only.

## Quick start: one computer

You need Python 3.11 or newer, git and [Claude Code](https://code.claude.com).

Windows (PowerShell):

    cd $HOME
    git clone https://github.com/wantonmeeman/claudev.git claude-voice
    powershell -ExecutionPolicy Bypass -File .\claude-voice\install.ps1

Linux and macOS:

    cd ~
    git clone https://github.com/wantonmeeman/claudev.git claude-voice
    sh claude-voice/install.sh

The installer adds two commands:

1. Run `claudev` in a terminal instead of `claude`. It takes the same arguments (`claudev --resume`), except `--settings`.
2. Run `claude-voice` in a second terminal. Wait for "Ready"; the first run downloads the speech model.
3. Hold `~`, speak, release. Tap PageDown to have replies read aloud.

Keep the folder named `claude-voice` in your home folder: two-computer use expects it there.

## Two computers

On the **host** (runs Claude Code), set up an SSH server and install as above (on Linux or macOS, `sh claude-voice/install.sh host`).

On the **client** (where you work), you need `ssh` with key-based login to the host.

- **Windows client:** copy one script, nothing to install.

        mkdir $HOME\claude-voice
        cd $HOME\claude-voice
        scp user@host:claude-voice/claude-voice.ps1 .
        Set-Content config.json '{ "server": "user@host" }'
        powershell -ExecutionPolicy Bypass -File .\claude-voice.ps1

- **Linux or macOS client:** clone as above, run `sh claude-voice/install.sh client`, then `claude-voice --server user@host`.

Both ends print their version when they start. If the host is ahead, the client says so and shows the command that updates it.

## Hotkeys (work while a full-screen application has focus)

| Key | Action |
|-----|--------|
| ~ | talk. Default: hold, release to send. With `--mode toggle`: press to start, press again to send |
| PageUp | repeat the last thing read |
| PageDown | turn reading aloud on and off (starts off) |
| Ctrl+C | quit (in the voice window only) |

## Behaviour

- High beep: recording. Low beep: stopped. Taps under 0.3 s are ignored; the limit is 2 minutes.
- Pressing ~ cuts off speech. Anything that arrives while you talk is read after you release.
- Words are typed into the terminal and submitted, including any half-typed line already there.
- A reply is read when Claude finishes it, not while it is being written.
- Tables are read row by row (first 12). Code over 2 lines is skipped. Links and paths are shortened.
- Toggling says "Reading on" or "Reading off". While off, nothing else is spoken, repeat included, including prompts, questions and errors. Only the two recording beeps play.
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

Each `claudev` gets a number, shown with its name in the tab title. The name is the folder, or your own:
`claudev -n build`. "switch to" only switches on an open number or name; anything else goes to Claude.

## Options

On Linux and macOS, `--focus` does nothing and keys can't be mouse buttons.

| Flag | Short | Default | Meaning |
|------|-------|---------|---------|
| `--mode` | `-m` | hold | `hold` or `toggle` |
| `--autosend` | `-a` | on | `off` types your words without sending; say "send" or "correction" |
| `--unmuted` | `-u` | | start with reading on |
| `--volume` | `-v` | 5 | speech volume, 1 to 10 (not the beeps) |
| `--rate` | `-r` | 5 | speech speed, 1 to 10 |
| `--talkkey` | `-tk` | ~ | a key or combination, e.g. `Ctrl+1`, `XButton1` (mouse back) |
| `--repeatkey` | `-rk` | PageUp | same form |
| `--mutekey` | `-mk` | PageDown | same form |
| `--focus` | `-f` | tab | on "switch to": `tab` selects the Windows Terminal tab and keeps focus on your application, `window` also brings it forward, `off` |
| `--server` | `-s` | from config.json | if the host's address changes |

The application in front receives the hotkeys too, so choose keys it does not use.

## config.json

Put it next to `claude-voice.ps1` to change the defaults. Flags override it, and updating the script leaves it alone.
Only include what you want to change.

    {
      "server": "user@host",
      "talkkey": "~",
      "repeatkey": "PageUp",
      "mutekey": "PageDown",
      "mode": "hold",
      "autosend": "on",
      "unmuted": false,
      "focus": "tab",
      "rate": 5,
      "volume": 5
    }

## Known limits

- Replies from `claudev attach` are not read: the background session was not started by `claudev`. Use `claudev --resume`.
- The focused window also receives the hotkeys, so `~` types a backtick if your terminal has focus.
- "switch to two" is sometimes heard as "switch the terminal too", which goes to Claude. Names are heard more reliably.
- The word "correction" always deletes what came before it, even when you meant it as an ordinary word.
- Switching tabs takes focus from a full-screen application for about 15 ms; some may react. `--focus off` avoids it.
- An application in exclusive fullscreen may flicker or minimise on a tab switch; borderless is safer.

## Troubleshooting

Run the check first: `.venv\Scripts\python doctor.py` on Windows, `.venv/bin/python doctor.py` elsewhere. Add `host` or `client` to check one side.

| Problem | Fix |
|---------|-----|
| "No Claude terminal is open" | start Claude with `claudev` |
| Keys do nothing in the full-screen application | it runs as administrator: run the script as administrator |
| "No microphone" | set a default recording device |
| "Voice connection lost" | check SSH to the host, then start the voice client again |

## Caution

Spoken words are typed into Claude Code. If you bypass permission prompts, a mis-heard request runs without asking.
`--autosend off` lets you check it first. Audio is transcribed on your own host.

## Code layout

| File | Job |
|------|-----|
| `claude-voice.ps1` | Windows desktop: hotkeys, microphone, voice, tab switching |
| `client.py` | Linux and macOS desktop: hotkeys, microphone, voice |
| `doctor.py` | checks what is needed and missing |
| `bridge.py` | host: speech-to-text and the link to the desktop |
| `commands.py` | what spoken words mean |
| `terminals.py` | which terminal you are talking to |
| `speech.py` | turns Markdown into something worth hearing |
| `term.py` | the `claudev` command: Claude in a pseudo-console |
| `hooks.py`, `titles.py` | replies from Claude, and the tab title |

Tests: `.venv\Scripts\python -m unittest discover -s tests -t .` (`.venv/bin/python` on Linux and macOS)

## License

MIT, see [LICENSE](LICENSE).
