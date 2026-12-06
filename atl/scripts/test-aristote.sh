#!/usr/bin/env bash
#
# ATL Smoke Tests — Aristote Project (Vite + React + TS + ESLint)
# Tests ATL commands in a real JS/TS project context.
# Usage: bash scripts/test-aristote.sh
#
set -euo pipefail

ARISTOTE="/Users/florianbruniaux/Sites/MethodeAristote/aristote-school-boost"

PASS=0
FAIL=0
SKIP=0
FAILURES=()

RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[0;33m'
CYAN='\033[0;36m'
BOLD='\033[1m'
NC='\033[0m'

assert_ok() {
    local name="$1"; shift
    local output
    if output=$("$@" 2>&1); then
        PASS=$((PASS + 1))
        printf "  ${GREEN}PASS${NC}  %s\n" "$name"
    else
        FAIL=$((FAIL + 1))
        FAILURES+=("$name")
        printf "  ${RED}FAIL${NC}  %s\n" "$name"
        printf "        cmd: %s\n" "$*"
        printf "        out: %s\n" "$(echo "$output" | head -3)"
    fi
}

assert_contains() {
    local name="$1"; local needle="$2"; shift 2
    local output
    if output=$("$@" 2>&1) && echo "$output" | grep -q "$needle"; then
        PASS=$((PASS + 1))
        printf "  ${GREEN}PASS${NC}  %s\n" "$name"
    else
        FAIL=$((FAIL + 1))
        FAILURES+=("$name")
        printf "  ${RED}FAIL${NC}  %s\n" "$name"
        printf "        expected: '%s'\n" "$needle"
        printf "        got: %s\n" "$(echo "$output" | head -3)"
    fi
}

# Allow non-zero exit but check output
assert_output() {
    local name="$1"; local needle="$2"; shift 2
    local output
    output=$("$@" 2>&1) || true
    if echo "$output" | grep -q "$needle"; then
        PASS=$((PASS + 1))
        printf "  ${GREEN}PASS${NC}  %s\n" "$name"
    else
        FAIL=$((FAIL + 1))
        FAILURES+=("$name")
        printf "  ${RED}FAIL${NC}  %s\n" "$name"
        printf "        expected: '%s'\n" "$needle"
        printf "        got: %s\n" "$(echo "$output" | head -3)"
    fi
}

skip_test() {
    local name="$1"; local reason="$2"
    SKIP=$((SKIP + 1))
    printf "  ${YELLOW}SKIP${NC}  %s (%s)\n" "$name" "$reason"
}

section() {
    printf "\n${BOLD}${CYAN}── %s ──${NC}\n" "$1"
}

# ── Preamble ─────────────────────────────────────────

ATL=$(command -v atl || echo "")
if [[ -z "$ATL" ]]; then
    echo "atl not found in PATH. Run: cargo install --path ."
    exit 1
fi

if [[ ! -d "$ARISTOTE" ]]; then
    echo "Aristote project not found at $ARISTOTE"
    exit 1
fi

printf "${BOLD}ATL Smoke Tests — Aristote Project${NC}\n"
printf "Binary: %s (%s)\n" "$ATL" "$(atl --version)"
printf "Project: %s\n" "$ARISTOTE"
printf "Date: %s\n\n" "$(date '+%Y-%m-%d %H:%M')"

# ── 1. File exploration ──────────────────────────────

section "Ls & Find"

assert_ok       "atl ls project root"           atl ls "$ARISTOTE"
assert_ok       "atl ls src/"                   atl ls "$ARISTOTE/src"
assert_ok       "atl ls --depth 3"              atl ls --depth 3 "$ARISTOTE/src"
assert_contains "atl ls shows components/"      "components" atl ls "$ARISTOTE/src"
assert_ok       "atl find *.tsx"                atl find "*.tsx" "$ARISTOTE/src"
assert_ok       "atl find *.ts"                 atl find "*.ts" "$ARISTOTE/src"
assert_contains "atl find finds App.tsx"        "App.tsx" atl find "*.tsx" "$ARISTOTE/src"

# ── 2. Read ──────────────────────────────────────────

section "Read"

assert_ok       "atl read tsconfig.json"        atl read "$ARISTOTE/tsconfig.json"
assert_ok       "atl read package.json"         atl read "$ARISTOTE/package.json"
assert_ok       "atl read App.tsx"              atl read "$ARISTOTE/src/App.tsx"
assert_ok       "atl read --level aggressive"   atl read --level aggressive "$ARISTOTE/src/App.tsx"
assert_ok       "atl read --max-lines 10"       atl read --max-lines 10 "$ARISTOTE/src/App.tsx"

# ── 3. Grep ──────────────────────────────────────────

section "Grep"

# `grep PATTERN <dir>` without -r exits 2 ("Is a directory").
assert_ok       "atl grep import"               atl grep -r "import" "$ARISTOTE/src"
assert_contains "atl grep finds components"     "import" atl grep -r "import" "$ARISTOTE/src"

# `-t` is rg-only, so the type filter belongs to the rg engine.
if command -v rg >/dev/null 2>&1; then
    assert_ok   "atl rg with type filter"       atl rg "useState" "$ARISTOTE/src" -t tsx
else
    skip_test   "atl rg with type filter"       "rg not installed"
fi

# ── 4. Git ───────────────────────────────────────────

section "Git (in Aristote repo)"

# atl git doesn't support -C, use git -C via subshell
assert_ok       "atl git status"                bash -c "cd $ARISTOTE && atl git status"
assert_ok       "atl git log"                   bash -c "cd $ARISTOTE && atl git log"
assert_ok       "atl git branch"                bash -c "cd $ARISTOTE && atl git branch"

# ── 5. Deps ──────────────────────────────────────────

section "Deps"

assert_ok       "atl deps"                      atl deps "$ARISTOTE"
assert_contains "atl deps shows package.json"   "package.json" atl deps "$ARISTOTE"

# ── 6. Json ──────────────────────────────────────────

section "Json"

assert_ok       "atl json tsconfig"             atl json "$ARISTOTE/tsconfig.json"
assert_ok       "atl json package.json"         atl json "$ARISTOTE/package.json"

# ── 7. Env ───────────────────────────────────────────

section "Env"

assert_ok       "atl env"                       atl env
assert_ok       "atl env --filter NODE"         atl env --filter NODE

# ── 8. Tsc ───────────────────────────────────────────

section "TypeScript (tsc)"

if command -v npx >/dev/null 2>&1 && [[ -d "$ARISTOTE/node_modules" ]]; then
    assert_output "atl tsc (in aristote)" "error\|✅\|TS" atl tsc --project "$ARISTOTE"
else
    skip_test "atl tsc" "node_modules not installed"
fi

# ── 9. ESLint ────────────────────────────────────────

section "ESLint (lint)"

if command -v npx >/dev/null 2>&1 && [[ -d "$ARISTOTE/node_modules" ]]; then
    assert_output "atl lint (in aristote)" "error\|warning\|✅\|violations\|clean" atl lint --project "$ARISTOTE"
else
    skip_test "atl lint" "node_modules not installed"
fi

# ── 10. Build (Vite) ─────────────────────────────────

section "Build (Vite via atl next)"

if [[ -d "$ARISTOTE/node_modules" ]]; then
    # Aristote uses Vite, not Next — but atl next wraps the build script
    # Test with a timeout since builds can be slow
    skip_test "atl next build" "Vite project, not Next.js — use npm run build directly"
else
    skip_test "atl next build" "node_modules not installed"
fi

# ── 11. Diff ─────────────────────────────────────────

section "Diff"

# Diff two config files that exist in the project
assert_ok       "atl diff tsconfigs"            atl diff "$ARISTOTE/tsconfig.json" "$ARISTOTE/tsconfig.app.json"

# ── 12. Summary & Err ────────────────────────────────

section "Summary & Err"

assert_ok       "atl summary ls"                atl summary ls "$ARISTOTE/src"
assert_ok       "atl err ls"                    atl err ls "$ARISTOTE/src"

# ── 13. Gain ─────────────────────────────────────────

section "Gain (after above commands)"

assert_ok       "atl gain"                      atl gain
assert_ok       "atl gain --history"            atl gain --history

# ══════════════════════════════════════════════════════
# Report
# ══════════════════════════════════════════════════════

printf "\n${BOLD}══════════════════════════════════════${NC}\n"
printf "${BOLD}Results: ${GREEN}%d passed${NC}, ${RED}%d failed${NC}, ${YELLOW}%d skipped${NC}\n" "$PASS" "$FAIL" "$SKIP"

if [[ ${#FAILURES[@]} -gt 0 ]]; then
    printf "\n${RED}Failures:${NC}\n"
    for f in "${FAILURES[@]}"; do
        printf "  - %s\n" "$f"
    done
fi

printf "${BOLD}══════════════════════════════════════${NC}\n"

exit "$FAIL"
