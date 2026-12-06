# Copilot Instructions for atl

**atl (Anthology Token Layer)** is a CLI proxy that filters and compresses command outputs before they reach an LLM context. It wraps common tools (`git`, `cargo`, `grep`, `pnpm`, `go`, etc.) and outputs condensed summaries instead of raw output. Percentages measure bash output, not billed tokens; ATL ships no tokenizer (`src/core/tracking.rs` estimates `bytes / 4`).

## Using atl in this session

**Always prefix commands with `atl` when running shell commands** — this reduces token consumption for every operation you perform.

```bash
# Instead of:              Use:
git status                 atl git status
git log -10                atl git log -10
cargo test                 atl cargo test
cargo clippy --all-targets atl cargo clippy --all-targets
grep -r "pattern" src/     atl grep -r "pattern" src/
```

**atl meta-commands** (always use these directly, no prefix needed):
```bash
atl gain              # Show token savings analytics
atl gain --history    # Full command history with per-command savings
atl discover          # Scan session history for missed atl opportunities
atl bypass <cmd>       # Run a command raw (no filtering) but still track it
```

**Verify atl is installed before starting:**
```bash
atl --version   # Should print: atl X.Y.Z
atl gain        # Should show a dashboard (not "command not found")
```

> Name collision: `atl gain` failing means you have `reachingforthejack/atl` (Rust Type Kit) installed instead. Run `which atl` to check.

## Build, Test & Lint

```bash
cargo build                    # Development build
cargo test                     # All tests
cargo test test_name           # Single test
cargo test module::tests::     # Module tests
cargo test -- --nocapture      # With stdout

# Pre-commit gate (must all pass before any PR)
cargo fmt --all --check && cargo clippy --all-targets && cargo test

bash scripts/test-all.sh       # Smoke tests (requires installed binary)
```

PRs target the **`develop`** branch, not `main`. All commits require a DCO sign-off (`git commit -s`).

## Architecture

atl routes CLI commands via a Clap `Commands` enum in `main.rs` to specialized filter modules in `src/cmds/*/`, each executing the underlying command and compressing output. Token savings are tracked in SQLite via `src/core/tracking.rs`.

For full details see [ARCHITECTURE.md](../docs/contributing/ARCHITECTURE.md) and [docs/contributing/TECHNICAL.md](../docs/contributing/TECHNICAL.md). Module responsibilities are documented in each folder's `README.md` and each file's `//!` doc header.

## Key Conventions

- **Error handling**: `anyhow::Result` with `.context("description")?` — no bare `?`, no `unwrap()` in production. Filters must fall back to raw command on error.
- **Regex**: Use `LazyLock<Regex>` for fixed patterns reused across calls; keep runtime-dependent patterns local.
- **Testing**: Unit tests inside modules (`#[cfg(test)] mod tests`). Fixtures in `tests/fixtures/`. Token savings assertions with `count_tokens()`.
- **Exit codes**: Preserve the underlying command's exit code via `std::process::exit(code)`.
- **Performance**: Startup <10ms (no async runtime), binary <5MB stripped.
- **Branch naming**: `fix(scope):`, `feat(scope):`, `chore(scope):` where scope is the affected component.

For the full contribution workflow, design philosophy, and new-filter checklist, see [CONTRIBUTING.md](../CONTRIBUTING.md).
