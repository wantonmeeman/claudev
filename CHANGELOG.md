# Changes

## 2.0.0

Rewritten in Rust. No Python, PowerShell script or build tools to install.

- One installer command, with a choice of one computer or two.
- One client program for Windows, Linux and macOS.
- Says when it is downloading the speech model, and checks the download.
- SSH with a password works.
- Default keys are now F1 (talk), F2 (repeat) and F3 (reading on and off).
- Replaces 1.x: run the installer again on each computer.

## 1.5.0

- Use it on one computer, with no SSH.
- Run Claude Code on Linux or macOS, and talk from Linux or macOS with the new `client.py`. macOS is not yet tried on a Mac.
- Either desktop client works with either kind of host.
- `doctor.py` checks what is missing.
- Faster transcription, and the audio is sent before the second beep.
- The client says when the host has a newer version, and how to update.
- Python 3.11 or newer is required (3.10 never worked with the speech library).
- "switch to terminal <name>" finds the named terminal.
