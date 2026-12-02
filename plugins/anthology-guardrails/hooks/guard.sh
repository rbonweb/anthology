#!/bin/sh
# guard.sh: the anthology-guardrails PreToolUse shim (design §9.2). It fails closed.
#
# Exactly three paths allow (exit 0): the binary's allow token (exit 0 and stderr exactly
# `anthology-guard:allow:v1` plus one newline), the read-only allowlist when the binary cannot
# run, and, while the binary is missing, a Bash call that is exactly this plugin's installer
# (so a missing binary is never a dead end). Every other path, including anything unexpected,
# ends in a block (exit 2). The pieces live in lib.sh; the decisions stay here, where the test
# counts them.
anth_nl='
'
anth_loaded=
anth_input=
anth_call=
ANTH_MSG=
anth_fallback='Blocked by anthology-guardrails (setup): the guard binary is not installed (the guard shim could not finish), so shell commands, file edits and MCP tools are blocked; run /anthology:setup (or start a new session while online) to install it; if this keeps happening, disable anthology-guardrails with /plugin'
# A hook timeout or an interrupt still blocks, with the fallback message, and takes the stdin
# buffer with it.
# shellcheck disable=SC2329 # invoked by the trap below
anth_signaled() {
    [ -z "$anth_input" ] || rm -f "$anth_input"
    printf '%s\n' "$anth_fallback" >&2
    exit 2
}
trap anth_signaled HUP INT TERM
# So does a lib.sh that ends this shell while it loads (the EXIT trap below). bash runs that trap
# with the load's own redirections still in place (stderr is /dev/null, the hook's stderr is fd
# 3); dash and BusyBox sh have undone them (fd 3 is closed). The message goes to both, so the
# hook's stderr gets it exactly once either way.
# shellcheck disable=SC2329 # invoked by the trap below
anth_load_failed() {
    { printf '%s\n' "$anth_fallback" >&3; } 2>/dev/null
    printf '%s\n' "$anth_fallback" >&2
    exit 2
}
case $0 in
    */*) anth_hooks=${0%/*} ;;
    *) anth_hooks=. ;;
esac
# lib.sh is read once, in this shell (a trial load in a subshell first cost about 3 ms on every
# tool call). One that does not parse or fails as it loads makes `command .` fail, so the block
# below follows; one that ends this shell while it loads (an `exit` in it) runs the EXIT trap,
# which blocks too.
trap anth_load_failed EXIT
if [ -f "$anth_hooks/lib.sh" ]; then
    # shellcheck source=lib.sh
    command . "$anth_hooks/lib.sh" 3>&2 >/dev/null 2>&1 && anth_loaded=1
fi
trap - EXIT
if [ "$anth_loaded" = 1 ] && anth_guard_state "$anth_hooks/.."; then
    if [ "$ANTH_STATE" = hot ]; then
        anth_call=1
    elif anth_guard_buffer; then
        anth_input=$ANTH_BUF
        if anth_readonly "$anth_input"; then
            rm -f "$anth_input"
            exit 0
        fi
        # The one way out while the binary is missing: a Bash call that is exactly this
        # plugin's own installer (anth_fix_call), so the block below is never a dead end.
        anth_fix_cmd "$anth_hooks"
        if [ "$ANTH_STATE" = missing ] && anth_fix_call "$anth_input"; then
            rm -f "$anth_input"
            exit 0
        fi
        anth_guard_offline
        [ "$ANTH_RUN" != 1 ] || anth_call=1
    else
        ANTH_MSG=''
    fi
    if [ "$anth_call" = 1 ]; then
        anth_guard_run "$anth_input"
        if [ "$ANTH_RC" = 0 ] && [ "$ANTH_ERR" = "anthology-guard:allow:v1$anth_nl" ]; then
            [ -z "$anth_input" ] || rm -f "$anth_input"
            exit 0
        fi
        anth_fix_cmd "$anth_hooks"
        anth_guard_settle
    fi
    [ -z "$anth_input" ] || rm -f "$anth_input"
    case ${ANTH_MSG:-} in
        'Blocked by anthology-guardrails ('*)
            printf '%s\n' "$ANTH_MSG" >&2
            exit 2
            ;;
    esac
fi
[ -z "$anth_input" ] || rm -f "$anth_input"
printf '%s\n' 'Blocked by anthology-guardrails (setup): the guard binary is not installed (the guard shim could not finish), so shell commands, file edits and MCP tools are blocked; run /anthology:setup (or start a new session while online) to install it; if this keeps happening, disable anthology-guardrails with /plugin' >&2
exit 2
