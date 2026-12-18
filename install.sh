#!/bin/sh
# Install lobby-multiplayer-rs: the `lobby` binary (Rust -> ~/.local/bin) and its agent skill
# (-> ~/.agents/skills/lobby-multiplayer-rs). Safe to run again; PREFIX overrides ~/.local.
#
# With Rust (cargo) it builds from this checkout. Without cargo, or when the build fails, it
# downloads the prebuilt Linux x86_64 binary of this version from the GitHub release and checks
# it against the release's SHA256SUMS before installing it.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
prefix=${PREFIX:-$HOME/.local}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/Cargo.toml" | head -n 1)

prebuilt() {
  [ "$(uname -s)-$(uname -m)" = Linux-x86_64 ] || {
    echo "no prebuilt binary for $(uname -sm): install Rust (rustup.rs) and run again" >&2
    exit 1
  }
  command -v curl >/dev/null || { echo "missing: curl (or install Rust to build instead)" >&2; exit 1; }
  url="https://github.com/hunterlaidlawwork/lobby-multiplayer-rs/releases/download/v$version"
  dir=$(mktemp -d)
  trap 'rm -rf "$dir"' EXIT
  curl -fsSL -o "$dir/lobby-x86_64-linux" "$url/lobby-v$version-x86_64-linux"
  curl -fsSL -o "$dir/SHA256SUMS.txt" "$url/SHA256SUMS.txt"
  (cd "$dir" && grep ' lobby-v.*-x86_64-linux$' SHA256SUMS.txt | sha256sum -c -) >/dev/null || {
    echo "checksum mismatch: not installing" >&2
    exit 1
  }
  chmod 755 "$dir/lobby-x86_64-linux"
  bin="$dir/lobby-x86_64-linux"
}

if command -v cargo >/dev/null 2>&1; then
  if cargo build --release --locked --manifest-path "$here/Cargo.toml" --bin lobby; then
    bin="$here/target/release/lobby"
    [ -x "$bin" ] || bin="$(cargo metadata --format-version 1 --no-deps --manifest-path "$here/Cargo.toml" \
      | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')/release/lobby"
  elif [ "$(uname -s)-$(uname -m)" = Linux-x86_64 ] && command -v curl >/dev/null; then
    echo "the build failed: using the prebuilt binary of this version instead" >&2
    prebuilt
  else
    exit 1
  fi
else
  prebuilt
fi

mkdir -p "$prefix/bin" "$HOME/.agents/skills"
cp "$bin" "$prefix/bin/lobby"
chmod 755 "$prefix/bin/lobby"
rm -rf "$HOME/.agents/skills/lobby-multiplayer-rs"
cp -R "$here/skills/lobby-multiplayer-rs" "$HOME/.agents/skills/lobby-multiplayer-rs"
echo "installed: $prefix/bin/lobby ($version)"
echo "installed: $HOME/.agents/skills/lobby-multiplayer-rs"
