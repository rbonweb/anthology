#!/bin/sh
# A stand-in for `claude -p`, for tests/helper_run.rs. The engine gives a worker only a few
# environment names, so the test steers this script through those:
#   TMPDIR  the capture folder (this script writes there)
#   HOME    holds .config/anthology-helper/k.env, the key file the key helper reads
# The brief on stdin picks the behavior: a line MODE:edit writes src/lib.rs in the job folder,
# MODE:hang says its first line and then waits for ever (with a `sleep` child). Any other brief
# gets a plain answer.
# It never writes the key: only the words helper-ok or helper-bad.
cap=${TMPDIR:?TMPDIR names the capture folder}

printf '%s\n' "$@" > "$cap/argv"
env | sort > "$cap/env"
cat > "$cap/stdin"
pwd -P > "$cap/cwd"

model=
settings=
prev=
for a in "$@"; do
    if [ "$prev" = "--model" ]; then model=$a; fi
    if [ "$prev" = "--settings" ]; then settings=$a; fi
    prev=$a
done
cp "$settings" "$cap/settings.json"

# The apiKeyHelper command, run the way Claude Code runs it (through a shell).
cmd=$(sed -n 's/^ *"apiKeyHelper": *"\([^"]*\)".*$/\1/p' "$settings")
want=$(sed -n 's/^OPENCODE_API_KEY=//p' "$HOME/.config/anthology-helper/k.env")
got=$(sh -c "$cmd")
if [ -n "$want" ] && [ "$got" = "$want" ]; then
    echo helper-ok > "$cap/helper"
else
    echo helper-bad > "$cap/helper"
fi

# What `claude -p` does in every working folder, session persistence off or not.
key=$(pwd -P | sed 's/[^A-Za-z0-9]/-/g')
mkdir -p "${CLAUDE_CONFIG_DIR:-$HOME/.claude}/projects/$key/memory"

echo "$$" > "$cap/claude.pid"
init='{"type":"system","subtype":"init","apiKeySource":"apiKeyHelper","model":"'"$model"'","permissionMode":"default","cwd":"'"$(pwd -P)"'","tools":["Read","Edit","Write","Glob","Grep"]}'
assistant='{"type":"assistant","message":{"id":"msg_fake_1","type":"message","role":"assistant","model":"'"$model"'","content":[{"type":"text","text":"ok"}],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":10,"output_tokens":1}},"parent_tool_use_id":null}'
result='{"type":"result","subtype":"success","is_error":false,"api_error_status":null,"result":"ok","num_turns":1,"stop_reason":"end_turn","total_cost_usd":0.0000035,"usage":{"input_tokens":10,"output_tokens":5},"terminal_reason":"completed"}'

if grep -q '^MODE:hang' "$cap/stdin"; then
    echo "$init"
    sleep 300 &
    echo "$!" > "$cap/sleep.pid"
    wait
    exit 0
fi
if grep -q '^MODE:edit' "$cap/stdin"; then
    mkdir -p src
    printf 'pub fn parse() {}\n' > src/lib.rs
fi
echo "$init"
echo "$assistant"
echo "$result"
