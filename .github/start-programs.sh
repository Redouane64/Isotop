#!/usr/bin/env bash
# Usage: start-programs.sh FOLDER
# Fails unless the editor, game and server in FOLDER start here, and need nothing
# that a clean Windows, Linux or macOS lacks.
set -euo pipefail
programs=$(cd "$1" && pwd)
work=$(mktemp -d)
cd "$work"
export ISOTOPE_LOG_FOLDER=logs

# Runners have many extra libraries, so starting there proves too little.
check_libraries() {
  local program=$programs/$1 found extra
  if [ "$RUNNER_OS" = Windows ]; then program+=.exe; fi
  case $RUNNER_OS in
    Linux)
      found=$(objdump -p "$program" | awk '$1 == "NEEDED" { print $2 }')
      # Every desktop has ALSA, but a server does not.
      local sound=
      if [ "$1" = isotope-game ]; then sound='|asound'; fi
      extra=$(grep -vE "^(lib(c|m|dl|pthread|rt|gcc_s$sound)|ld-linux-x86-64)\.so\.[0-9]+$" <<<"$found" || true)
      # Ubuntu 22.04 has 2.35.
      local glibc
      glibc=$(objdump -T "$program" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -1)
      if [ "$(printf '%s\n' "$glibc" 2.35 | sort -V | tail -1)" != 2.35 ]; then extra+=" glibc $glibc"; fi
      ;;
    macOS)
      found=$(otool -L "$program" | tail -n +2 | awk '{ print $1 }')
      extra=$(grep -vE '^(/usr/lib/|/System/Library/)' <<<"$found" || true)
      ;;
    Windows)
      found=$(objdump -p "$program" | awk '/DLL Name:/ { print $3 }')
      extra=$(grep -iE '^(vcruntime|msvcp|libgcc|libstdc|libwinpthread)' <<<"$found" || true)
      ;;
  esac
  echo "$1 links:" $found
  if [ -z "$found" ] || [ -n "$extra" ]; then
    echo "::error::$1 needs more than a clean system has: $extra"
    exit 1
  fi
}

# start NAME TEXT COMMAND...: passes once COMMAND logs TEXT, then stops it.
start() {
  local name=$1 text=$2 pid
  shift 2
  "$@" 2>"$name.log" &
  pid=$!
  for _ in $(seq 60); do
    if grep -q "$text" "$name.log" || ! kill -0 "$pid" 2>/dev/null; then break; fi
    sleep 0.5
  done
  sleep 1
  local running=yes
  kill "$pid" 2>/dev/null || running=no
  wait "$pid" || true
  cat "$name.log"
  if [ $running = no ] || ! grep -q "$text" "$name.log" || ls logs/*crash* 2>/dev/null; then
    echo "::error::$name did not start: expected \"$text\", then to keep running"
    exit 1
  fi
}

# contains_mcp NAME: whether coding agents can connect to it.
contains_mcp() {
  local program=$programs/$1
  if [ "$RUNNER_OS" = Windows ]; then program+=.exe; fi
  grep -q io.modelcontextprotocol "$program"
}

check_libraries isotope-server
check_libraries isotope-game
check_libraries isotope-editor
if ! contains_mcp isotope-editor || contains_mcp isotope-game || contains_mcp isotope-server; then
  echo "::error::the connection for coding agents belongs in the editor, and only there"
  exit 1
fi
"$programs/isotope-editor" create-project --folder my-game --author "Ada Lovelace"
"$programs/isotope-editor" screenshot --folder my-game --output start.png --renderer soft
test -s start.png
start isotope-server "listening port=" "$programs/isotope-server" --listen 127.0.0.1:0

cat >my-game/scripts/greeter.luau <<'END'
entity_type("greeter", "Says hello when the game starts")

function tick(self)
	log(`hello from {name(self)}`)
	remove(self)
end
END
echo "entity greeter name ada" >>my-game/maps/start.map
compiled=$("$programs/isotope-editor" compile-map --folder my-game --json)
echo "$compiled"
# The editor warns about a script that it can't read, and so about its entity.
if ! grep -q '"warnings": *\[\]' <<<"$compiled"; then
  echo "::error::isotope-editor did not accept the script"
  exit 1
fi
start isotope-server "hello from ada" "$programs/isotope-server" --project my-game --listen 127.0.0.1:0

# exported FOLDER NAME: the program in it.
exported() {
  case $RUNNER_OS in
    Windows) echo "$1/$2.exe" ;;
    macOS) echo "$1/$2.app/Contents/MacOS/$2" ;;
    *) echo "$1/$2" ;;
  esac
}
"$programs/isotope-editor" export-game --folder my-game --output exported
"$programs/isotope-editor" export-game --folder my-game --output exported-server --server
mv my-game moved
licenses=$("$(exported exported my-game)" --licenses)
if ! grep -q "Ada Lovelace" <<<"$licenses"; then
  echo "::error::the exported game does not know who made it"
  exit 1
fi
start exported-server "hello from ada" "$(exported exported-server "my-game server")" --listen 127.0.0.1:0
if [ "$RUNNER_OS" != Windows ]; then
  start exported-game "map ready to draw" "$(exported exported my-game)"
fi
mv moved my-game

if [ "$RUNNER_OS" = Windows ]; then
  # Without a graphics driver, as here, Windows offers only OpenGL 1.1. The programs
  # can open their window and ask for more, but not draw.
  asks_for_opengl() {
    local name=$1
    shift
    timeout 30 "$programs/$name" "$@" 2>"$name.log" || true
    cat "$name.log"
    if ! grep -q "needs OpenGL 3.1 .* found 1.1" "$name.log" || ls logs/*crash* 2>/dev/null; then
      echo "::error::$name did not get as far as asking for OpenGL"
      exit 1
    fi
  }
  asks_for_opengl isotope-game
  asks_for_opengl isotope-editor --edit my-game
else
  start isotope-game "map ready to draw" "$programs/isotope-game"
  start isotope-game "hello from ada" "$programs/isotope-game" --project my-game
  # Its console has only warnings unless it is told otherwise.
  ISOTOPE_LOG=info start isotope-editor "map ready to draw" "$programs/isotope-editor" --edit my-game
  ISOTOPE_LOG=info start isotope-editor "map ready to draw" "$programs/isotope-editor" play-map --folder my-game
fi
if [ "$RUNNER_OS" = macOS ]; then
  # Command+Q, the Dock and logging out all end a program the way this does,
  # and the server should hear of it at once.
  "$programs/isotope-server" --listen 127.0.0.1:27020 2>server.log &
  server=$!
  "$programs/isotope-game" --connect 127.0.0.1:27020 2>game.log &
  game=$!
  for _ in $(seq 60); do
    if grep -q "map ready to draw" game.log; then break; fi
    sleep 0.5
  done
  osascript -l JavaScript -e "ObjC.import('AppKit'); \$.NSRunningApplication.runningApplicationWithProcessIdentifier($game).terminate"
  sleep 2
  kill "$game" "$server" 2>/dev/null || true
  cat game.log server.log
  if ! grep -q 'left.*reason="left"' server.log; then
    echo "::error::isotope-game did not leave the server when it was asked to quit"
    exit 1
  fi
fi
