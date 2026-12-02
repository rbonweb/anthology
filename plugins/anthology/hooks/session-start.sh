#!/bin/sh
# session-start.sh: the anthology SessionStart hook (design §8.7, plan GC-7). It installs the
# pinned binary when needed (one download at most, 20 s), then hands over to
# `anthology hook session-start`. It always exits 0 and prints exactly one JSON line.
case $0 in
    */*) anth_hooks=${0%/*} ;;
    *) anth_hooks=. ;;
esac
anth_incomplete() {
    printf '{"systemMessage":"anthology: session start did not complete (%s); the routing guide may be missing"}\n' "$1"
}
# lib.sh is read once, in this shell. One that does not parse, fails as it loads or ends this
# shell while it loads (the EXIT trap) gives the incomplete line. bash runs that trap with the
# load's redirections still in place (the hook's stdout is fd 3), dash and BusyBox sh with them
# undone (fd 3 closed): the line goes to both, so stdout gets it once either way.
# shellcheck disable=SC2329 # invoked by the trap below
anth_load_failed() {
    { anth_incomplete 'hooks/lib.sh did not load' >&3; } 2>/dev/null
    anth_incomplete 'hooks/lib.sh did not load'
    exit 0
}
trap anth_load_failed EXIT
# shellcheck source=lib.sh
if [ ! -f "$anth_hooks/lib.sh" ] || ! command . "$anth_hooks/lib.sh" 3>&1 >/dev/null 2>&1; then
    exit 0
fi
trap - EXIT
anth_paths "$anth_hooks/.."
# Only now: anth_paths made PATH safe, so `date` cannot be one the opened repository planted.
ANTHOLOGY_HOOK_T0=$(date +%s)
export ANTHOLOGY_HOOK_T0
anth_st=$(anth_bootstrap_main session --plugin anthology --quiet --budget 20 </dev/null 2>/dev/null)
case $anth_st in
    status=present) ANTHOLOGY_BOOTSTRAP_DOWNLOADED=0 ;;
    status=installed) ANTHOLOGY_BOOTSTRAP_DOWNLOADED=1 ;;
    status=failed:?*)
        anth_system_message anthology "${anth_st#status=failed:}"
        exit 0
        ;;
    *)
        anth_incomplete 'the bootstrap gave no status'
        exit 0
        ;;
esac
export ANTHOLOGY_BOOTSTRAP_DOWNLOADED
if ! anth_resolve "$anth_hooks/.." || ! anth_installed; then
    anth_incomplete 'the anthology binary is missing'
    exit 0
fi
# The binary gets the caller's PATH; this shell keeps the safe one (lib.sh anth_user_path).
anth_out=$(anth_user_path; "$ANTH_BIN" hook session-start; printf 'x%s' "$?")
anth_rc=${anth_out##*x}
anth_out=${anth_out%x*}
# Digits only: a late writer after the sentinel must not reach the JSON below.
anth_only "$anth_rc" 0123456789 || anth_rc=unknown
while :; do
    case $anth_out in
        *"$ANTH_NL") anth_out=${anth_out%"$ANTH_NL"} ;;
        *) break ;;
    esac
done
if [ "$anth_rc" = 0 ] && [ -n "$anth_out" ]; then
    printf '%s\n' "$anth_out"
else
    anth_incomplete "exit $anth_rc"
fi
exit 0
