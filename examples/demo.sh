#!/bin/sh
# Self-contained demo: a throwaway repo, a live `lobby up`, one member, one task, one worker
# (`--exec` stand-in for Hermes), one gate merge. Proves the whole loop in ~5 seconds with no
# model call. Run from anywhere: `sh examples/demo.sh`.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
bin=${LOBBY_BIN:-}
if [ -z "$bin" ]; then
  if command -v lobby >/dev/null 2>&1; then bin=$(command -v lobby)
  elif [ -x "$here/target/release/lobby" ]; then bin="$here/target/release/lobby"
  else echo "build first: cargo build --release --locked" >&2; exit 1
  fi
fi

d=$(mktemp -d)
trap 'kill "$pid" 2>/dev/null || true; rm -rf "$d"' EXIT
port=$(shuf -i 20000-40000 -n 1)

git init -q --bare -b main "$d/origin.git"
git init -q -b main "$d/seed"
printf 'seed\n' > "$d/seed/README.md"
git -C "$d/seed" add README.md
git -C "$d/seed" -c user.name=demo -c user.email=demo@localhost commit -qm seed
git -C "$d/seed" remote add origin "$d/origin.git"
git -C "$d/seed" push -q origin main
git clone -q -b main "$d/origin.git" "$d/checkout"

LOBBY_HOME="$d/home" "$bin" up --repo "$d/checkout" --port "$port" --state "$d/state" \
  --verify "test -f README.md" --goal "demo: add hello.txt" --lease 30 > "$d/up.log" 2>&1 &
pid=$!
i=0; while [ $i -lt 50 ]; do
  curl -fsS "http://127.0.0.1:$port/api/state" >/dev/null 2>&1 && break
  i=$((i + 1)); sleep 0.1
done

base="http://127.0.0.1:$port"
token=$(curl -fsS -X POST "$base/api/join" -H 'Content-Type: application/json' \
  -d '{"name":"demo"}' | sed -n 's/.*"token":"\([^"]*\)".*/\1/p')
echo "joined as demo"
"$bin" task --lobby "$base" --token "$token" --title "add hello" --spec "write hello.txt" \
  --touches hello.txt --accept "test -f hello.txt"
"$bin" work --lobby "$base" --token "$token" --bot demo-1 --once --dir "$d/w1" \
  --exec 'echo hello > hello.txt'

i=0; state=""
while [ $i -lt 100 ]; do
  state=$("$bin" status --lobby "$base" | sed -n 's/^  #1 *\([a-z]*\).*/\1/p')
  [ "$state" = "merged" ] && break
  i=$((i + 1)); sleep 0.1
done
"$bin" status --lobby "$base"
[ "$state" = "merged" ] || { echo "demo failed: task state=$state" >&2; cat "$d/up.log" >&2; exit 1; }
[ -f "$d/checkout/hello.txt" ] || { echo "demo failed: hello.txt not on main" >&2; exit 1; }
echo "demo ok: lobby #1 merged into main ($(git -C "$d/checkout" log --oneline -1))"
