#!/bin/sh
# Log in with a password only, and count the prompts: one when the host's system is known, two when not.
#   sh tests/password_login.sh <claude-voice> <user@host or ssh:// address> <password> <recording.wav> <host system>
set -eu
client=$1 server=$2 password=$3 wav=$4 system=$5
temp=$(mktemp -d)
printf '#!/bin/sh\necho asked >> "%s/prompts"\necho "%s"\n' "$temp" "$password" > "$temp/askpass"
chmod +x "$temp/askpass"
export SSH_ASKPASS="$temp/askpass" SSH_ASKPASS_REQUIRE=force
for known in "--host $system" ""; do
    : > "$temp/prompts"
    # $known is two words or none, on purpose
    "$client" --server "$server" $known --testwav "$wav" | tee "$temp/said"
    grep -qi "You:.*files" "$temp/said"
    asked=$(grep -c asked "$temp/prompts")
    echo "password asked $asked time(s) with '$known'"
    if [ -n "$known" ]; then [ "$asked" -eq 1 ]; else [ "$asked" -eq 2 ]; fi
done
