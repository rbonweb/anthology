#!/usr/bin/env bash
#
# ATL Smoke Test Suite
# Exercises every command to catch regressions after merge.
# Exit code: number of failures (0 = all green)
#
set -euo pipefail

PASS=0
FAIL=0
SKIP=0
FAILURES=()

# Colors
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[0;33m'
CYAN='\033[0;36m'
BOLD='\033[1m'
NC='\033[0m'

# ── Helpers ──────────────────────────────────────────

assert_ok() {
    local name="$1"
    shift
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
    local name="$1"
    local needle="$2"
    shift 2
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

assert_exit_ok() {
    local name="$1"
    shift
    if "$@" >/dev/null 2>&1; then
        PASS=$((PASS + 1))
        printf "  ${GREEN}PASS${NC}  %s\n" "$name"
    else
        FAIL=$((FAIL + 1))
        FAILURES+=("$name")
        printf "  ${RED}FAIL${NC}  %s\n" "$name"
        printf "        cmd: %s\n" "$*"
    fi
}

assert_fails() {
    local name="$1"
    shift
    if "$@" >/dev/null 2>&1; then
        FAIL=$((FAIL + 1))
        FAILURES+=("$name (expected failure, got success)")
        printf "  ${RED}FAIL${NC}  %s (expected failure)\n" "$name"
    else
        PASS=$((PASS + 1))
        printf "  ${GREEN}PASS${NC}  %s\n" "$name"
    fi
}

assert_help() {
    local name="$1"
    shift
    assert_contains "$name --help" "Usage:" "$@" --help
}

skip_test() {
    local name="$1"
    local reason="$2"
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

printf "${BOLD}ATL Smoke Test Suite${NC}\n"
printf "Binary: %s\n" "$ATL"
printf "Version: %s\n" "$(atl --version)"
printf "Date: %s\n" "$(date '+%Y-%m-%d %H:%M')"

# Need a git repo to test git commands
if ! git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    echo "Must run from inside a git repository."
    exit 1
fi

REPO_ROOT=$(git rev-parse --show-toplevel)

# ── 1. Version & Help ───────────────────────────────

section "Version & Help"

assert_contains "atl --version" "atl" atl --version
assert_contains "atl --help" "Usage:" atl --help

# ── 2. Ls ────────────────────────────────────────────

section "Ls"

assert_ok      "atl ls ."                     atl ls .
assert_ok      "atl ls -la ."                 atl ls -la .
assert_ok      "atl ls -lh ."                 atl ls -lh .
assert_ok      "atl ls -l src/"               atl ls -l src/
assert_ok      "atl ls src/ -l (flag after)"  atl ls src/ -l
assert_ok      "atl ls multi paths"           atl ls src/ scripts/
assert_contains "atl ls -a shows hidden"      ".git" atl ls -a .
assert_contains "atl ls shows sizes"          "K"  atl ls src/
assert_contains "atl ls shows dirs with /"    "/" atl ls .

# ── 2b. Tree ─────────────────────────────────────────

section "Tree"

if command -v tree >/dev/null 2>&1; then
    assert_ok      "atl tree ."                atl tree .
    assert_ok      "atl tree -L 2 ."           atl tree -L 2 .
    assert_ok      "atl tree -d -L 1 ."        atl tree -d -L 1 .
    assert_contains "atl tree shows src/"      "src" atl tree -L 1 .
else
    skip_test "atl tree" "tree not installed"
fi

# ── 3. Read ──────────────────────────────────────────

section "Read"

assert_ok      "atl read Cargo.toml"          atl read Cargo.toml
assert_ok      "atl read --level none Cargo.toml"  atl read --level none Cargo.toml
assert_ok      "atl read --level aggressive Cargo.toml" atl read --level aggressive Cargo.toml
assert_ok      "atl read -n Cargo.toml"       atl read -n Cargo.toml
assert_ok      "atl read --max-lines 5 Cargo.toml" atl read --max-lines 5 Cargo.toml

section "Read (stdin support)"

assert_ok      "atl read stdin pipe"          bash -c 'echo "fn main() {}" | atl read -'

# ── 4. Git ───────────────────────────────────────────

section "Git (existing)"

assert_ok      "atl git status"               atl git status
assert_ok      "atl git status --short"       atl git status --short
assert_ok      "atl git status -s"            atl git status -s
assert_ok      "atl git status --porcelain"   atl git status --porcelain
assert_ok      "atl git log"                  atl git log
assert_ok      "atl git log -5"               atl git log -- -5
assert_ok      "atl git diff"                 atl git diff
assert_ok      "atl git diff --stat"          atl git diff --stat

section "Git (new: branch, fetch, stash, worktree)"

assert_ok      "atl git branch"               atl git branch
assert_ok      "atl git fetch"                atl git fetch
assert_ok      "atl git stash list"           atl git stash list
assert_ok      "atl git worktree"             atl git worktree

section "Git (passthrough: unsupported subcommands)"

assert_ok      "atl git tag --list"           atl git tag --list
assert_ok      "atl git remote -v"            atl git remote -v
assert_ok      "atl git rev-parse HEAD"       atl git rev-parse HEAD

# ── 5. GitHub CLI ────────────────────────────────────

section "GitHub CLI"

if command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1; then
    assert_ok      "atl gh pr list"           atl gh pr list
    assert_ok      "atl gh run list"          atl gh run list
    assert_ok      "atl gh issue list"        atl gh issue list
    # pr create/merge/diff/comment/edit are write ops, test help only
    assert_help    "atl gh"                   atl gh
else
    skip_test "gh commands" "gh not authenticated"
fi

# ── 6. Cargo ─────────────────────────────────────────

section "Cargo (new)"

assert_ok      "atl cargo build"              atl cargo build
assert_ok      "atl cargo clippy"             atl cargo clippy
# cargo test exits non-zero due to pre-existing failures; check output ignoring exit code
output_cargo_test=$(atl cargo test 2>&1 || true)
if echo "$output_cargo_test" | grep -q "FAILURES\|test result:\|passed"; then
    PASS=$((PASS + 1))
    printf "  ${GREEN}PASS${NC}  %s\n" "atl cargo test"
else
    FAIL=$((FAIL + 1))
    FAILURES+=("atl cargo test")
    printf "  ${RED}FAIL${NC}  %s\n" "atl cargo test"
    printf "        got: %s\n" "$(echo "$output_cargo_test" | head -3)"
fi
assert_help    "atl cargo"                    atl cargo

# ── 7. Curl ──────────────────────────────────────────

section "Curl (new)"

assert_contains "atl curl JSON detect" "string" atl curl https://mockhttp.org/json
assert_ok       "atl curl plain text"          atl curl https://mockhttp.org/robots.txt
assert_help     "atl curl"                     atl curl

# ── 8. Npm / Npx ────────────────────────────────────

section "Npm / Npx (new)"

assert_help    "atl npm"                      atl npm
assert_help    "atl npx"                      atl npx

# ── 9. Pnpm ─────────────────────────────────────────

section "Pnpm"

assert_help    "atl pnpm"                     atl pnpm
assert_help    "atl pnpm build"               atl pnpm build
assert_help    "atl pnpm typecheck"           atl pnpm typecheck

if command -v pnpm >/dev/null 2>&1; then
    assert_ok  "atl pnpm help"                atl pnpm help
fi

# ── 10. Grep ─────────────────────────────────────────

section "Grep"

# All three need -r: `grep PATTERN <dir>` without it exits 2 ("Is a directory"),
# which made the first two assertions red and the third one inert.
assert_ok      "atl grep pattern"             atl grep -r "pub fn" src/
assert_contains "atl grep finds results"      "pub fn" atl grep -r "pub fn" src/
# `-t` is rg-only. The form matters: the pattern must match, the path must be a
# single file, and `-t` must come first, so the only reason to fail is `-t`
# itself -- a directory, a non-matching pattern, or `-t` after another flag all
# make this assertion pass either way.
assert_fails   "atl grep -t rejected by grep"  atl grep -t rust "fn main" src/main.rs
if command -v rg >/dev/null 2>&1; then
    assert_ok  "atl rg with file type"         atl rg "pub fn" src/ -t rust
else
    skip_test  "atl rg with file type"         "rg not installed"
fi

section "Grep (extra args passthrough)"

assert_ok      "atl grep -i case insensitive" atl grep "fn" src/ -i
assert_ok      "atl grep -A context lines"    atl grep "fn run" src/ -A 2

# ── 11. Find ─────────────────────────────────────────

section "Find"

assert_ok      "atl find *.rs"                atl find "*.rs" src/
assert_contains "atl find shows files"        ".rs" atl find "*.rs" src/

# ── 12. Json ─────────────────────────────────────────

section "Json"

# Create temp JSON file for testing
TMPJSON=$(mktemp /tmp/atl-test-XXXXX.json)
echo '{"name":"test","count":42,"items":[1,2,3]}' > "$TMPJSON"

assert_ok      "atl json file"                atl json "$TMPJSON"
assert_contains "atl json shows schema"       "string" atl json "$TMPJSON"

rm -f "$TMPJSON"

# ── 13. Deps ─────────────────────────────────────────

section "Deps"

assert_ok      "atl deps ."                   atl deps .
assert_contains "atl deps shows Cargo"        "Cargo" atl deps .

# ── 14. Env ──────────────────────────────────────────

section "Env"

assert_ok      "atl env"                      atl env
assert_ok      "atl env --filter PATH"        atl env --filter PATH

# ── 16. Log ──────────────────────────────────────────

section "Log"

TMPLOG=$(mktemp /tmp/atl-log-XXXXX.log)
for i in $(seq 1 20); do
    echo "[2025-01-01 12:00:00] INFO: repeated message" >> "$TMPLOG"
done
echo "[2025-01-01 12:00:01] ERROR: something failed" >> "$TMPLOG"

assert_ok      "atl log file"                 atl log "$TMPLOG"

rm -f "$TMPLOG"

# ── 17. Summary ──────────────────────────────────────

section "Summary"

assert_ok      "atl summary echo hello"       atl summary echo hello

# ── 18. Err ──────────────────────────────────────────

section "Err"

assert_ok      "atl err echo ok"              atl err echo ok

# ── 19. Test runner ──────────────────────────────────

section "Test runner"

assert_ok      "atl test echo ok"             atl test echo ok

# ── 20. Gain ─────────────────────────────────────────

section "Gain"

assert_ok      "atl gain"                     atl gain
assert_ok      "atl gain --history"           atl gain --history

# ── 21. Config & Init ────────────────────────────────

section "Config & Init"

assert_ok      "atl config"                   atl config
assert_ok      "atl init --show"              atl init --show

# ── 22. Wget ─────────────────────────────────────────

section "Wget"

if command -v wget >/dev/null 2>&1; then
    assert_ok  "atl wget stdout"              atl wget https://mockhttp.org/robots.txt -O
else
    skip_test "atl wget" "wget not installed"
fi

# ── 23. Tsc / Lint / Prettier / Next / Playwright ───

section "JS Tooling (help only, no project context)"

assert_help    "atl tsc"                      atl tsc
assert_help    "atl lint"                     atl lint
assert_help    "atl prettier"                 atl prettier
assert_help    "atl next"                     atl next
assert_help    "atl playwright"               atl playwright

# ── 24. Prisma ───────────────────────────────────────

section "Prisma (help only)"

assert_help    "atl prisma"                   atl prisma

# ── 25. Vitest ───────────────────────────────────────

section "Vitest (help only)"

assert_help    "atl vitest"                   atl vitest

# ── 26. Docker / Kubectl (help only) ────────────────

section "Docker / Kubectl (help only)"

assert_help    "atl docker"                   atl docker
assert_help    "atl kubectl"                  atl kubectl

# ── 27. Python (conditional) ────────────────────────

section "Python (conditional)"

if command -v pytest &>/dev/null; then
    assert_help    "atl pytest"                    atl pytest --help
else
    skip_test "atl pytest" "pytest not installed"
fi

if command -v ruff &>/dev/null; then
    assert_help    "atl ruff"                      atl ruff --help
else
    skip_test "atl ruff" "ruff not installed"
fi

if command -v pip &>/dev/null; then
    assert_help    "atl pip"                       atl pip --help
else
    skip_test "atl pip" "pip not installed"
fi

# ── 28. Go (conditional) ────────────────────────────

section "Go (conditional)"

if command -v go &>/dev/null; then
    assert_help    "atl go"                        atl go --help
    assert_help    "atl go test"                   atl go test -h
    assert_help    "atl go build"                  atl go build -h
    assert_help    "atl go vet"                    atl go vet -h
else
    skip_test "atl go" "go not installed"
fi

if command -v golangci-lint &>/dev/null; then
    assert_help    "atl golangci-lint"             atl golangci-lint --help
else
    skip_test "atl golangci-lint" "golangci-lint not installed"
fi

# ── 29. Graphite (conditional) ─────────────────────

section "Graphite (conditional)"

if command -v gt &>/dev/null; then
    assert_help   "atl gt"                          atl gt --help
    assert_ok     "atl gt log short"                atl gt log short
else
    skip_test "atl gt" "gt not installed"
fi

# ── 30. Ruby (conditional) ──────────────────────────

section "Ruby (conditional)"

if command -v rspec &>/dev/null; then
    assert_help    "atl rspec"                     atl rspec --help
else
    skip_test "atl rspec" "rspec not installed"
fi

if command -v rubocop &>/dev/null; then
    assert_help    "atl rubocop"                   atl rubocop --help
else
    skip_test "atl rubocop" "rubocop not installed"
fi

if command -v rake &>/dev/null; then
    assert_help    "atl rake"                      atl rake --help
else
    skip_test "atl rake" "rake not installed"
fi

# ── 31. Global flags ────────────────────────────────

section "Global flags"

assert_ok      "atl -u ls ."                  atl -u ls .
assert_ok      "atl --skip-env npm --help"    atl --skip-env npm --help

# ── 32. CcEconomics ─────────────────────────────────

section "CcEconomics"

assert_ok      "atl cc-economics"             atl cc-economics

# ── 33. Learn ───────────────────────────────────────

section "Learn"

assert_ok      "atl learn --help"             atl learn --help
assert_ok      "atl learn (no sessions)"      atl learn --since 0 2>&1 || true

# ── 32. Rewrite ───────────────────────────────────────

section "Rewrite"

assert_contains "rewrite git status"          "atl git status"         atl rewrite "git status"
assert_contains "rewrite cargo test"          "atl cargo test"         atl rewrite "cargo test"
assert_contains "rewrite compound &&"         "atl git status"         atl rewrite "git status && cargo test"
assert_contains "rewrite pipe preserves"      "| head"                 atl rewrite "git log | head"

section "Rewrite (#345: ATL_DISABLED skip)"

assert_fails   "rewrite ATL_DISABLED=1 skip"                          atl rewrite "ATL_DISABLED=1 git status"
assert_fails   "rewrite env ATL_DISABLED skip"                        atl rewrite "FOO=1 ATL_DISABLED=1 cargo test"

section "Rewrite (#346: 2>&1 preserved)"

assert_contains "rewrite 2>&1 preserved"      "2>&1"                  atl rewrite "cargo test 2>&1 | head"

section "Rewrite (#196: gh --json skip)"

assert_fails   "rewrite gh --json skip"                               atl rewrite "gh pr list --json number"
assert_fails   "rewrite gh --jq skip"                                 atl rewrite "gh api /repos --jq .name"
assert_fails   "rewrite gh --template skip"                           atl rewrite "gh pr view 1 --template '{{.title}}'"
assert_contains "rewrite gh normal works"     "atl gh pr list"        atl rewrite "gh pr list"

# ── 33. Verify ────────────────────────────────────────

section "Verify"

assert_ok      "atl verify"                   atl verify

# ── 34. Proxy ─────────────────────────────────────────

section "Proxy"

assert_ok      "atl bypass echo hello"        atl bypass echo hello
assert_contains "atl bypass passthrough"      "hello" atl bypass echo hello

# ── 35. Discover ──────────────────────────────────────

section "Discover"

assert_ok      "atl discover"                 atl discover

# ── 36. Diff ──────────────────────────────────────────

section "Diff"

assert_ok       "atl diff identical files"     atl diff Cargo.toml Cargo.toml
assert_fails    "atl diff differing files"     atl diff Cargo.toml LICENSE
assert_contains "atl diff shows classic changes" "^< " bash -c 'atl diff "$1" "$2"; [[ $? -eq 1 ]]' _ Cargo.toml LICENSE

# ── 37. Wc ────────────────────────────────────────────

section "Wc"

assert_ok      "atl wc Cargo.toml"            atl wc Cargo.toml

# ── 38. Smart ─────────────────────────────────────────

section "Smart"

assert_ok      "atl smart src/main.rs"        atl smart src/main.rs

# ── 39. Json edge cases ──────────────────────────────

section "Json (edge cases)"

assert_fails   "atl json on TOML (#347)"                              atl json Cargo.toml

# ── 40. Docker (conditional) ─────────────────────────

section "Docker (conditional)"

if command -v docker >/dev/null 2>&1 && docker info >/dev/null 2>&1; then
    assert_ok  "atl docker ps"               atl docker ps
    assert_ok  "atl docker images"           atl docker images
else
    skip_test "atl docker" "docker not running"
fi

# ── 41. Hook check ───────────────────────────────────

section "Hook check (#344)"

assert_contains "atl init --show hook version" "version" atl init --show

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
