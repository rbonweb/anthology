#!/bin/sh
# subagent-start.sh: the anthology SubagentStart hook. It hands the hook input (stdin) to
# `anthology hook subagent-start`, which answers with the project rules of an approved repo as one
# JSON object (additionalContext for the agent that starts), or with nothing. This script prints
# that object only when the binary exits 0 and the output starts with `{`. Every other outcome
# prints nothing and exits 0, so a subagent always starts: a missing, old, broken or crashing
# binary and a lib.sh that does not load never hold it up. It never installs the binary (session
# start does), so a missing binary costs no download here.
trap 'exit 0' HUP INT TERM
case $0 in
    */*) anth_hooks=${0%/*} ;;
    *) anth_hooks=. ;;
esac
# lib.sh is read once, in this shell. One that does not parse or fails as it loads is silent;
# so is one that ends this shell while it loads (the EXIT trap turns its status into 0).
trap 'exit 0' EXIT
# shellcheck source=lib.sh
if [ ! -f "$anth_hooks/lib.sh" ] || ! command . "$anth_hooks/lib.sh" >/dev/null 2>&1; then
    exit 0
fi
trap - EXIT
anth_paths "$anth_hooks/.."
if ! anth_resolve "$anth_hooks/.." || ! anth_installed; then
    exit 0
fi
# The binary reads stdin itself and gets the caller's PATH (it runs git); this shell keeps the
# safe one (lib.sh anth_user_path). Its exit code follows a sentinel.
anth_out=$(anth_user_path; "$ANTH_BIN" hook subagent-start 2>/dev/null; printf 'x%s' "$?")
anth_rc=${anth_out##*x}
anth_out=${anth_out%x*}
# Digits only: a late writer after the sentinel must not decide the outcome.
anth_only "$anth_rc" 0123456789 || exit 0
[ "$anth_rc" = 0 ] || exit 0
while :; do
    case $anth_out in
        *"$ANTH_NL") anth_out=${anth_out%"$ANTH_NL"} ;;
        *) break ;;
    esac
done
case $anth_out in
    '{'*) printf '%s\n' "$anth_out" ;;
esac
exit 0
