# claudev

Talk to your Claude Code terminal while another tab has focus, and hear the replies.

Both windows print their version when they start (`claudev 1.1.0`, `claude-voice 1.1.0`); they should match.

## Requirements

- **Host** (runs Claude Code): Windows 10/11, Python 3.12, [Claude Code](https://code.claude.com), OpenSSH Server.
- **Client** (where you play): Windows with the built-in PowerShell and `ssh`, a mic and speakers.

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

## Hotkeys (work while the game has focus)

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
- Voice goes to the terminal you last typed in. Others announce "<folder> has finished".

## Spoken controls

| Say | Result |
|-----|--------|
| "stop" or "interrupt" | interrupts Claude |
| "switch to <folder name>" | voice moves to that terminal until you type in any terminal |
| "which terminal am I on" | names the current and open terminals |
| "command compact" or "slash compact" | sends `/compact` |

"switch to" only switches when the rest is exactly an open terminal's name; anything else goes to Claude.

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
| `--server` | `-s` | from config.json | if the laptop's address changes |

The game receives the hotkeys too, so choose keys it does not use.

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
      "rate": 5,
      "volume": 5
    }

## Troubleshooting

| Problem | Fix |
|---------|-----|
| "No Claude terminal is open" | start Claude with `claudev` |
| Keys do nothing in the game | the game runs as administrator: run the script as administrator |
| "No microphone" | set a default recording device in Windows |
| "Voice connection lost" | check SSH to the laptop, then run the script again |

## Caution

Spoken words are typed into Claude Code. If you bypass permission prompts, a mis-heard request runs without asking.
`--autosend off` lets you check it first. Audio is transcribed on your own host.

Tests (on the host): `.venv\Scripts\python -m unittest test_speech test_voice`

## License

MIT, see [LICENSE](LICENSE).
