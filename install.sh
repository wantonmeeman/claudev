#!/bin/sh
# Linux and macOS setup.
#   sh install.sh          everything on this computer
#   sh install.sh host     only the computer that runs Claude Code
#   sh install.sh client   only the computer you talk to
set -e
here=$(cd "$(dirname "$0")" && pwd)
what=${1:-both}
case $what in both|host|client) ;; *) echo "usage: sh install.sh [host|client]" >&2; exit 2 ;; esac
python3 -c 'import sys; sys.exit(sys.version_info < (3, 11))' || { echo "Python 3.11 or newer is required" >&2; exit 1; }
python3 -m venv "$here/.venv" || { echo "Could not create the environment. On Debian or Ubuntu: sudo apt install python3-venv" >&2; exit 1; }
bin="$HOME/.local/bin"
mkdir -p "$bin"
shortcut() {  # name, script
    printf '#!/bin/sh\nexec "%s/.venv/bin/python" "%s/%s" "$@"\n' "$here" "$here" "$2" > "$bin/$1"
    chmod +x "$bin/$1"
}
if [ "$what" != client ]; then
    "$here/.venv/bin/python" -m pip install -r "$here/requirements.txt"
    shortcut claudev term.py
fi
if [ "$what" != host ]; then
    "$here/.venv/bin/python" -m pip install -r "$here/requirements-client.txt"
    if [ "$(uname)" = Linux ]; then "$here/.venv/bin/python" -m pip install --no-deps "pynput>=1.7,<2"; fi
    shortcut claude-voice client.py
    if [ "$(uname)" = Linux ]; then
        echo "Also needed (Debian or Ubuntu): sudo apt install libportaudio2 espeak-ng"
        echo "Hotkeys need an X11 session; Wayland does not let programs see keys meant for other windows."
    else
        echo "Allow your terminal under Privacy & Security: Microphone, Accessibility and Input Monitoring."
    fi
fi
case ":$PATH:" in *":$bin:"*) ;; *) echo "Add $bin to your PATH." ;; esac
echo "Done."
