#!/bin/sh
# Host setup on Linux and macOS: virtual environment, dependencies, and the `claudev` command.
set -e
here=$(cd "$(dirname "$0")" && pwd)
python3 -c 'import sys; sys.exit(sys.version_info < (3, 11))' || { echo "Python 3.11 or newer is required" >&2; exit 1; }
python3 -m venv "$here/.venv" || { echo "Could not create the environment. On Debian or Ubuntu: sudo apt install python3-venv" >&2; exit 1; }
"$here/.venv/bin/python" -m pip install -r "$here/requirements.txt"
mkdir -p "$HOME/.local/bin"
printf '#!/bin/sh\nexec "%s/.venv/bin/python" "%s/term.py" "$@"\n' "$here" "$here" > "$HOME/.local/bin/claudev"
chmod +x "$HOME/.local/bin/claudev"
case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) echo "Add $HOME/.local/bin to your PATH to use claudev." ;; esac
echo "Done. Start Claude with: claudev"
