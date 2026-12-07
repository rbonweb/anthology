#!/bin/sh
# A stand-in for `claude -p`, for tests/claude_engine.rs. The engine gives a worker only a few
# environment names, so the test steers this script through those:
#   TMPDIR  the capture folder (this script writes there)
#   HOME    holds .config/anthology-helper/test.env, the key file the key helper reads
# The first line of the brief on stdin picks the behavior: MODE:ok (replay the stream and end),
# MODE:note (the same, after saving a note in the memory folder it made),
# MODE:hang (replay the first line, start a `sleep` child and wait), MODE:tool (the same, with the
# `sleep` in a process group of its own, as a Bash tool call is), MODE:orphan (replay the
# stream, leave a `sleep` child that holds the output pipe, end), MODE:fail (replay, exit 3) or
# MODE:long (replay, then one line of 5 million characters) or MODE:stderr (replay, after two
# API-error-looking lines on stderr).
# It never writes the key: only the words helper-ok or helper-bad.
here=$(dirname "$0")
cap=${TMPDIR:?TMPDIR names the capture folder}

printf '%s\n' "$@" > "$cap/argv"
env | sort > "$cap/env"
cat > "$cap/stdin"
pwd -P > "$cap/cwd"

settings=
prev=
for a in "$@"; do
    if [ "$prev" = "--settings" ]; then settings=$a; fi
    prev=$a
done
cp "$settings" "$cap/settings.json"
ls -l "$settings" | cut -c1-10 > "$cap/settings.mode"

# The apiKeyHelper command, run the way Claude Code runs it (through a shell).
cmd=$(sed -n 's/^ *"apiKeyHelper": *"\([^"]*\)".*$/\1/p' "$settings")
want=$(sed -n 's/^OPENCODE_API_KEY=//p' "$HOME/.config/anthology-helper/test.env")
got=$(sh -c "$cmd")
if [ -n "$want" ] && [ "$got" = "$want" ]; then
    echo helper-ok > "$cap/helper"
else
    echo helper-bad > "$cap/helper"
fi

# What `claude -p` does in every working folder, session persistence off or not.
key=$(pwd -P | sed 's/[^A-Za-z0-9]/-/g')
# A key over 200 characters is cut there and ends with a dash and a hash.
if [ "${#key}" -gt 200 ]; then
    key="$(printf '%s' "$key" | cut -c1-200)-h4sh"
fi
memory="${CLAUDE_CONFIG_DIR:-$HOME/.claude}/projects/$key/memory"
mkdir -p "$memory"

echo "$$" > "$cap/claude.pid"
case "$(head -n 1 "$cap/stdin")" in
    MODE:note)
        echo keep > "$memory/note.md"
        cat "$here/stream-ok.jsonl"
        ;;
    MODE:hang)
        head -n 1 "$here/stream-ok.jsonl"
        sleep 300 &
        echo "$!" > "$cap/sleep.pid"
        wait
        ;;
    MODE:tool)
        head -n 1 "$here/stream-ok.jsonl"
        # What Claude Code's Bash tool does: its shell leads a process group of its own. The
        # process writes sleep.pid itself, after it has left this group: starting perl takes tens
        # of milliseconds on macOS, and a test that read the number from `$!` right after the fork
        # could look at a process that was still in the worker's group.
        perl -e 'setpgrp(0, 0); open(F, ">", "$ENV{TMPDIR}/sleep.pid") or die; print F "$$\n"; close F; exec "sleep", "300"' &
        wait
        ;;
    MODE:orphan)
        cat "$here/stream-ok.jsonl"
        sleep 300 &
        echo "$!" > "$cap/sleep.pid"
        ;;
    MODE:fail)
        cat "$here/stream-ok.jsonl"
        exit 3
        ;;
    MODE:stderr)
        # Lines that look like API errors, from a hook or an MCP server, on the error stream.
        echo '{"type":"system","subtype":"api_retry","error_status":403}' >&2
        echo '{"type":"system","subtype":"api_error","error_status":403,"error":"Model access is disabled"}' >&2
        cat "$here/stream-ok.jsonl"
        ;;
    MODE:long)
        cat "$here/stream-ok.jsonl"
        head -c 5000000 /dev/zero | tr '\0' 'x'
        echo
        ;;
    *)
        cat "$here/stream-ok.jsonl"
        ;;
esac
