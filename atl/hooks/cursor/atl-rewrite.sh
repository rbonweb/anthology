#!/usr/bin/env bash
# atl-hook-version: 1
# ATL Cursor Agent hook — rewrites shell commands to use atl for token savings.
# Works with both Cursor editor and cursor-cli (they share ~/.cursor/hooks.json).
# Cursor preToolUse hook format: receives JSON on stdin, returns JSON on stdout.
# Requires: atl >= 0.25.0, jq
#
# This is a thin delegating hook: all rewrite logic lives in `atl rewrite`,
# which is the single source of truth (src/discover/registry.rs).
# To add or change rewrite rules, edit the Rust registry — not this file.

if ! command -v jq &>/dev/null; then
  echo "[atl] WARNING: jq is not installed. Hook cannot rewrite commands. Install jq: https://jqlang.github.io/jq/download/" >&2
  exit 0
fi

if ! command -v atl &>/dev/null; then
  echo "[atl] WARNING: atl is not installed or not in PATH. Hook cannot rewrite commands. Install: https://github.com/rtk-ai/rtk#installation" >&2
  exit 0
fi

# Version guard: atl rewrite was added in 0.25.0.
ATL_VERSION=$(atl --version 2>/dev/null | grep -oE '[0-9]+\.[0-9]+\.[0-9]+' | head -1)
if [ -n "$ATL_VERSION" ]; then
  MAJOR=$(echo "$ATL_VERSION" | cut -d. -f1)
  MINOR=$(echo "$ATL_VERSION" | cut -d. -f2)
  if [ "$MAJOR" -eq 0 ] && [ "$MINOR" -lt 25 ]; then
    echo "[atl] WARNING: atl $ATL_VERSION is too old (need >= 0.25.0). Upgrade: cargo install atl" >&2
    exit 0
  fi
fi

INPUT=$(cat)
CMD=$(echo "$INPUT" | jq -r '.tool_input.command // empty')

if [ -z "$CMD" ]; then
  echo '{}'
  exit 0
fi

# Delegate all rewrite logic to the Rust binary.
# Exit codes: 0 = allow rewrite, 1 = no rewrite (passthrough),
#             2 = deny, 3 = ask.
# Scrub ATL_REWRITE_HOST: that channel relaxes ATL's approval gate, and this
# hook turns exit 0 into an explicit allow, so an inherited value (a shell rc,
# .envrc, or CI env) must not reach it. Only the delegate that sets it may
# rely on it.
REWRITTEN=$(env -u ATL_REWRITE_HOST atl rewrite -- "$CMD" 2>/dev/null)
RC=$?
if [ "$RC" -ne 0 ] && [ "$RC" -ne 3 ]; then
  echo '{}'
  exit 0
fi

# No change — nothing to do.
if [ -z "$REWRITTEN" ] || [ "$CMD" = "$REWRITTEN" ]; then
  echo '{}'
  exit 0
fi

# RC 3 = ask (not enforced by Cursor yet, but future-proof).
PERMISSION="allow"
if [ "$RC" -eq 3 ]; then
  PERMISSION="ask"
fi

jq -n --arg cmd "$REWRITTEN" --arg perm "$PERMISSION" '{
  "continue": true,
  "permission": $perm,
  "updated_input": { "command": $cmd }
}'
