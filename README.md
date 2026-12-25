# claudev

Talk to your Claude Code terminal while another tab has focus, and hear the replies.

    your PC: claude-voice.ps1  <-- ssh -->  host: bridge.py  <-->  claudev (term.py)  -->  Claude Code
              keys, mic, voice                  speech-to-text       your normal terminal

Both windows print their version when they start (`claudev 1.4.0`, `claude-voice 1.4.0`); they should match.

## Requirements

- **Host** (runs Claude Code): Windows 10/11, Python 3.10 or newer, [Claude Code](https://code.claude.com), OpenSSH Server.
- **Client** (where you work): Windows with the built-in PowerShell and `ssh`, a mic and speakers. Tab switching needs Windows Terminal.

Both can be the same PC only if it can SSH to itself.

## Host setup

Clone into a folder called `claude-voice` in your home folder (the client expects that path):

    cd $HOME
    git clone https://github.com/wantonmeeman/claudev.git claude-voice
    powershell -ExecutionPolicy Bypass -File .\claude-voice\install.ps1

The speech model (NVIDIA Parakeet, run locally) downloads the first time the voice client connects.

## Client setup

    mkdir $HOME\claude-voice
    cd $HOME\claude-voice
    scp user@host:claude-voice/claude-voice.ps1 .
    Set-Content config.json '{ "server": "user@host" }'
    Set-Content claude-voice.bat -Encoding Ascii -Value @(
      '@echo off'
      'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0claude-voice.ps1" %*'
      'pause'
    )

## Starting it each time

1. SSH into the host and run `claudev` instead of `claude`. It takes the same arguments (`claudev --resume`), except `--settings`.
2. On the client, double-click `claude-voice.bat`.
3. Wait for "Ready". Reading aloud starts off; tap PageDown to turn it on.

To pass flags, add them before `%*` in the `.bat`, for example `-m toggle -v 7`.
To start with Windows, put a shortcut to the `.bat` in `shell:startup`.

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
| "which terminal am I on" | names the current and open terminals |
| "slash compact" | sends `/compact` |

Each `claudev` gets a number, shown with its name in the tab title. The name is the folder, or your own:
`claudev -n build`. "switch to" only switches on an open number or name; anything else goes to Claude.

## Options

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
| `--server` | `-s` | from config.json | if the laptop's address changes |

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

| Problem | Fix |
|---------|-----|
| "No Claude terminal is open" | start Claude with `claudev` |
| Keys do nothing in the full-screen application | it runs as administrator: run the script as administrator |
| "No microphone" | set a default recording device in Windows |
| "Voice connection lost" | check SSH to the laptop, then run the script again |

## Caution

Spoken words are typed into Claude Code. If you bypass permission prompts, a mis-heard request runs without asking.
`--autosend off` lets you check it first. Audio is transcribed on your own host.

## Code layout

| File | Job |
|------|-----|
| `claude-voice.ps1` | desktop: hotkeys, microphone, voice, tab switching |
| `bridge.py` | host: speech-to-text and the link to the desktop |
| `commands.py` | what spoken words mean |
| `terminals.py` | which terminal you are talking to |
| `speech.py` | turns Markdown into something worth hearing |
| `term.py` | the `claudev` command: Claude in a pseudo-console |
| `hooks.py`, `titles.py` | replies from Claude, and the tab title |

Tests (on the host): `.venv\Scripts\python -m unittest discover -s tests -t .`

## License

MIT, see [LICENSE](LICENSE).
