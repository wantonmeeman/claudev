#!/bin/sh
# claudev installer for Linux and macOS. No Python or build tools needed.
#   curl -fsSL https://github.com/wantonmeeman/claudev/releases/latest/download/get.sh | sh
set -eu
# CLAUDEV_FROM: testing, take the download from a folder instead
from=${CLAUDEV_FROM:-https://github.com/wantonmeeman/claudev/releases/latest/download}
case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) name=claudev-linux-x64.tar.gz ;;
    Linux-aarch64) name=claudev-linux-arm64.tar.gz ;;
    Darwin-arm64) name=claudev-macos-arm64.tar.gz ;;
    *) echo "There is no download for $(uname -s) $(uname -m) yet." >&2; exit 1 ;;
esac
# Which computer is this? Asked here, or set CLAUDEV_SETUP=one|host|desktop (and CLAUDEV_SERVER=user@host).
ask() {  # question; the answer comes from the keyboard even when this script is piped into sh
    printf '%s ' "$1" >&2
    answer=""
    read -r answer </dev/tty || true
    printf '%s' "$answer"
}
setup=${CLAUDEV_SETUP:-}
if [ -z "$setup" ]; then
    if (: </dev/tty) 2>/dev/null; then
        cat >&2 <<'MENU'
How will you use claudev?
  1) One computer: Claude runs here, and I talk to it here
  2) Two computers, and Claude runs on THIS one
  3) Two computers, and I TALK from this one
MENU
        case $(ask "Choose 1, 2 or 3 [1]:") in 2) setup=host ;; 3) setup=desktop ;; *) setup=one ;; esac
    else
        setup=one
    fi
fi
case $setup in one|host|desktop) ;; *) echo "CLAUDEV_SETUP is one, host or desktop" >&2; exit 2 ;; esac
# Over SSH the desktop looks for the program here, so the folder is fixed.
bin="$HOME/claude-voice/bin"
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
echo "Downloading claudev..."
for file in "$name" "$name.sha256"; do
    if [ -n "${CLAUDEV_FROM:-}" ]; then cp "$from/$file" "$temp/"; else curl -fsSL -o "$temp/$file" "$from/$file"; fi
done
if command -v sha256sum >/dev/null; then check="sha256sum"; else check="shasum -a 256"; fi
(cd "$temp" && $check -c "$name.sha256" >/dev/null) || { echo "The download is damaged. Run the installer again." >&2; exit 1; }
mkdir -p "$bin" "$HOME/.local/bin"
tar -xzf "$temp/$name" -C "$bin"
for program in claudev claude-voice; do ln -sf "$bin/$program" "$HOME/.local/bin/$program"; done
echo
if [ "$(uname)" = Linux ] && ldd "$bin/claude-voice" | grep -q "not found"; then
    echo "One system library is missing. Install it first:  sudo apt install libasound2"
    echo "(The program needs it on every computer, including one that only runs Claude.)"
fi
case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) echo "Add this to your shell profile: export PATH=\"\$HOME/.local/bin:\$PATH\"" ;; esac

talking_needs() {
    if [ "$(uname)" = Linux ]; then
        echo "To talk from this computer you also need: sudo apt install espeak-ng   (and an X11 session)"
    else
        echo "To talk from this Mac, allow your terminal under Privacy & Security: Microphone and Input Monitoring."
    fi
}
first="The first start downloads the speech model (about 650 MB) onto the computer running Claude."

case $setup in
one)
    "$bin/claude-voice" doctor || true
    echo
    talking_needs
    echo "Next: run 'claudev' in a terminal, then 'claude-voice' in a second one."
    echo "$first"
    ;;
host)
    "$bin/claude-voice" doctor host || true
    echo
    if [ "$(uname)" = Darwin ]; then
        echo "Turn on SSH: System Settings > General > Sharing > Remote Login."
    elif command -v systemctl >/dev/null && { systemctl is-active -q ssh || systemctl is-active -q sshd; }; then
        echo "The SSH server is running."
    else
        echo "Set up SSH:  sudo apt install openssh-server && sudo systemctl enable --now ssh"
    fi
    echo "Next: run this installer on the computer you talk from, choose 3, and give it this address:"
    echo "    $(whoami)@$(hostname | sed 's/\.local$//').local"
    echo "Then start Claude here with 'claudev'."
    echo "$first"
    ;;
desktop)
    server=${CLAUDEV_SERVER:-}
    [ -n "$server" ] || server=$(ask "Address of the computer running Claude (user@host):")
    case $server in
        ""|*[!A-Za-z0-9@._:-]*) echo "That does not look like user@host. Run the installer again." >&2; exit 1 ;;
    esac
    host=${CLAUDEV_HOST:-}
    if [ -z "$host" ] && (: </dev/tty) 2>/dev/null; then
        case $(ask "What does that computer run? 1) Windows 2) Linux 3) Mac [2]:") in 1) host=windows ;; 3) host=mac ;; *) host=linux ;; esac
    fi
    case ${host:-linux} in windows) remote='.\claude-voice\bin\claude-voice.exe doctor host' ;; linux|mac) remote="claude-voice/bin/claude-voice doctor host" ;; *) echo "CLAUDEV_HOST is windows, linux or mac" >&2; exit 2 ;; esac
    config="$HOME/claude-voice/config.json"
    if [ -f "$config" ]; then
        echo "Keeping your $config. Check that it has:  \"server\": \"$server\", \"host\": \"${host:-linux}\""
    else
        printf '{ "server": "%s", "host": "%s" }\n' "$server" "${host:-linux}" > "$config"
    fi
    echo "Checking SSH to $server..."
    if error=$(ssh -o BatchMode=yes -o ConnectTimeout=10 -o StrictHostKeyChecking=accept-new "$server" exit 2>&1); then
        echo "  ok      SSH works without a password"
        ssh -o BatchMode=yes "$server" "$remote" || echo "  Fix what is MISSING on $server. If claudev is not there yet, run this installer on it and choose 2."
    else
        case $error in
        *"Permission denied"*)
            echo "  ok      $server answers, and wants a password. That works: claude-voice asks for it when it starts."
            echo "  To stop being asked, set up a key once:"
            echo "      ssh-keygen -t ed25519        (press Enter at each question; skip if you have a key)"
            echo "      ssh-copy-id $server"
            if (: </dev/tty) 2>/dev/null; then
                echo "  Checking the other computer (your password is needed once):"
                ssh "$server" "$remote" </dev/tty || echo "  If claudev is not there yet, run this installer on $server and choose 2."
            fi ;;
        *)
            echo "  Could not reach $server: $error"
            echo "  Check the address and that its SSH server is on, then run claude-voice." ;;
        esac
    fi
    echo
    talking_needs
    echo "Next: start 'claudev' on $server, then 'claude-voice' here."
    ;;
esac
