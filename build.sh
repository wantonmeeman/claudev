#!/bin/sh
# Install the Rust version on Linux or macOS. Uses a released build if there is one for this computer,
# otherwise builds from source (needs https://rustup.rs, and libasound2-dev on Linux).
set -e
here=$(cd "$(dirname "$0")" && pwd)
ort=1.32.0
case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) runtime=linux-x64; library=libonnxruntime.so ;;
    Linux-aarch64) runtime=linux-aarch64; library=libonnxruntime.so ;;
    Darwin-arm64) runtime=osx-arm64; library=libonnxruntime.dylib ;;
    *) echo "No ONNX Runtime build for $(uname -s) $(uname -m)" >&2; exit 1 ;;
esac
mkdir -p "$here/bin" "$HOME/.local/bin"
if [ ! -f "$here/bin/$library" ]; then
    temp=$(mktemp -d)
    curl -fsSL "https://github.com/microsoft/onnxruntime/releases/download/v$ort/onnxruntime-$runtime-$ort.tgz" | tar -xz -C "$temp"
    cp "$temp/onnxruntime-$runtime-$ort/lib/$library" "$here/bin/$library"  # follows the version symlink
    rm -rf "$temp"
fi
(cd "$here" && cargo build --release)
cp "$here/target/release/claudev" "$here/target/release/claude-voice" "$here/bin/"
for name in claudev claude-voice; do ln -sf "$here/bin/$name" "$HOME/.local/bin/$name"; done
case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) echo "Add $HOME/.local/bin to your PATH." ;; esac
echo "Done. Check with: claude-voice doctor"
