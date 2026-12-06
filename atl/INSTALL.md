# ATL Installation Guide - For AI Coding Assistants

## ⚠️ Name Collision Warning

**There are TWO completely different projects named "atl":**

1. ✅ **Anthology Token Layer** (this project) - LLM token optimizer
   - Repos: `rtk-ai/rtk`
   - Has `atl gain` command showing the savings dashboard

2. ❌ **Rust Type Kit** (reachingforthejack/atl) - DIFFERENT PROJECT
   - Rust codebase query tool and type generator
   - **DO NOT install if you want token optimization**

## Pre-Installation Check (REQUIRED)

**AI assistants should ALWAYS verify if ATL is already installed before attempting installation.**

```bash
# Check if ATL is installed
atl --version

# CRITICAL: Verify it's the Token Killer (not Type Kit)
atl gain    # Should show the savings dashboard, NOT "command not found"

# Check installation path
which atl
```

If `atl gain` works, you have the **correct** ATL installed. **DO NOT reinstall**. Skip to "Project Initialization".

If `atl gain` fails but `atl --version` succeeds, you have the **wrong** ATL (Type Kit). Uninstall and reinstall the correct one (see below).

## Installation (only if ATL not available or wrong ATL installed)

### Step 0: Uninstall Wrong ATL (if needed)

If you accidentally installed Rust Type Kit:

```bash
cargo uninstall atl
```

### Quick Install (Linux/macOS/Git for Windows)

```bash
curl -fsSL https://raw.githubusercontent.com/rtk-ai/rtk/master/install.sh | sh
```

After installation, **verify you have the correct atl**:
```bash
atl gain  # Must show the savings dashboard (not "command not found")
```

### Quick Install (Windows)

```powershell
winget install atl-ai.atl
```

### Alternative: Manual Installation

```bash
# From atl-ai repository (NOT reachingforthejack!)
cargo install --git https://github.com/rtk-ai/rtk atl

# ALWAYS VERIFY after installation
atl gain  # MUST show the savings dashboard, not "command not found"
```

⚠️ **WARNING**: `cargo install atl` from crates.io might install the wrong package (Rust Type Kit). Use the Git URL above and verify with `atl gain`.

## Apache-2.0 edition (open source only, commercial use allowed)

The same `atl` binary built without the BUSL-1.1 compression engine: the hook
rewrite system and every command filter, under Apache-2.0 alone. Pick this if
your policy does not allow a source-available licence in the build.

```bash
curl -fsSL https://raw.githubusercontent.com/rtk-ai/rtk/refs/heads/master/install.sh | ATL_EDITION=oss sh
brew install atl-ai/tap/atl-oss
cargo install --git https://github.com/rtk-ai/rtk atl --no-default-features
```

Release assets are named `atl-oss-<target>`, plus `atl-oss_amd64.deb`,
`atl-oss_arm64.deb`, `atl-oss.x86_64.rpm` and `atl-oss.aarch64.rpm`. It does not include `atl pipeline`, PostToolUse
compression, or delegation tasks.

## Project Initialization

### Which mode to choose?

```
  Do you want ATL active across ALL Claude Code projects?
  │
  ├─ YES → atl init -g              (recommended)
  │         Hook + ATL.md (~10 tokens in context)
  │         Commands auto-rewritten transparently
  │
  ├─ YES, minimal → atl init -g --hook-only
  │         Hook only, nothing added to CLAUDE.md
  │         Zero tokens in context
  │
  └─ NO, single project → atl init
            ATL block in ./CLAUDE.md + .atl/filters.toml template
            No hook, no global effect
```

### Recommended: Global Hook-First Setup

**Best for: All projects, automatic ATL usage**

```bash
atl init -g
# → Registers the native `atl hook claude` PreToolUse hook
# → Creates ~/.claude/ATL.md (short awareness file)
# → Adds @ATL.md reference to ~/.claude/CLAUDE.md
# → Prompts: "Patch settings.json? [y/N]"
# → If yes: patches + creates backup (~/.claude/settings.json.bak)

# Automated alternatives:
atl init -g --auto-patch    # Patch without prompting
atl init -g --no-patch      # Print manual instructions instead

# Verify installation
atl init --show  # Check the hook is registered
```

**Context cost**: the hook adds a short `ATL.md` to your context instead of a full command reference, and rewrites commands transparently at no per-command context cost.

**What is settings.json?**
Claude Code's hook registry. ATL adds a PreToolUse hook that rewrites commands transparently. Without this, Claude won't invoke the hook automatically.

```
  Claude Code          settings.json       atl hook claude       ATL binary
       │                    │                     │                    │
       │  "git status"      │                     │                    │
       │ ──────────────────►│                     │                    │
       │                    │  PreToolUse trigger  │                    │
       │                    │ ───────────────────►│                    │
       │                    │                     │  rewrite command   │
       │                    │                     │  → atl git status  │
       │                    │◄────────────────────│                    │
       │                    │  updated command     │                    │
       │                    │                                          │
       │  execute: atl git status                                      │
       │ ─────────────────────────────────────────────────────────────►│
       │                                                               │  filter
       │  "3 modified, 1 untracked ✓"                                  │
       │◄──────────────────────────────────────────────────────────────│
```

**Backup Safety**:
ATL backs up existing settings.json before changes. Restore if needed:
```bash
cp ~/.claude/settings.json.bak ~/.claude/settings.json
```

### Alternative: Local Project Setup

**Best for: Single project without hook**

```bash
cd /path/to/your/project
atl init  # Adds the ATL block to ./CLAUDE.md and a .atl/filters.toml template
```

**Context cost**: instructions loaded only for this project

### Upgrading from Previous Version

#### From old 137-line CLAUDE.md injection (pre-0.22)

```bash
atl init -g  # Automatically migrates to hook-first mode
# → Removes old 137-line block
# → Installs hook + ATL.md
# → Adds @ATL.md reference
```

#### From an `atl-rewrite.sh` shell hook (pre-0.37.2)

Since v0.37.2 the hook is a native binary command (`atl hook claude`) and needs no Unix shell or jq. Older installs used an `atl-rewrite.sh` script in `~/.claude/hooks/`.

```bash
# Migrate to the native binary hook
atl init --global

# Verify the new hook is active
atl init --show
# Should show: [ok] Hook: atl hook claude (native binary command)
```

## Common User Flows

### First-Time User (Recommended)
```bash
# 1. Install ATL
cargo install --git https://github.com/rtk-ai/rtk atl
atl gain  # Verify (must show the savings dashboard)

# 2. Setup with prompts
atl init -g
# → Answer 'y' when prompted to patch settings.json
# → Creates backup automatically

# 3. Restart Claude Code
# 4. Test: git status (should use atl)
```

### CI/CD or Automation
```bash
# Non-interactive setup (no prompts)
atl init -g --auto-patch

# Verify in scripts
atl init --show | grep "Hook:"
```

### Conservative User (Manual Control)
```bash
# Get manual instructions without patching
atl init -g --no-patch

# Review printed JSON snippet
# Manually edit ~/.claude/settings.json
# Restart Claude Code
```

### Temporary Trial
```bash
# Install hook
atl init -g --auto-patch

# Later: remove everything
atl init -g --uninstall

# Restore backup if needed
cp ~/.claude/settings.json.bak ~/.claude/settings.json
```

## Installation Verification

```bash
# Basic test
atl ls .

# Test with git
atl git status

# Test with pnpm
atl pnpm list

# Test with Vitest
atl vitest
```

## Uninstalling

### Complete Removal (Global Installations Only)

```bash
# Complete removal (global installations only)
atl init -g --uninstall

# What gets removed:
#   - Hook: the `atl hook claude` entry (and any legacy ~/.claude/hooks/atl-rewrite.sh)
#   - Context: ~/.claude/ATL.md
#   - Reference: @ATL.md line from ~/.claude/CLAUDE.md
#   - Registration: ATL hook entry from settings.json

# Restart Claude Code after uninstall
```

**For Local Projects**: Manually remove ATL block from `./CLAUDE.md`

### Binary Removal

```bash
# If installed via cargo
cargo uninstall atl

# If installed via package manager
brew uninstall atl          # macOS Homebrew
winget uninstall atl-ai.atl # Windows winget
sudo apt remove atl         # Debian/Ubuntu
sudo dnf remove atl         # Fedora/RHEL
```

### Restore from Backup (if needed)

```bash
cp ~/.claude/settings.json.bak ~/.claude/settings.json
```

## Essential Commands

### Files
```bash
atl ls .              # Compact tree view
atl read file.rs      # Optimized reading
atl grep "pattern" .  # Grouped search results
```

### Git
```bash
atl git status        # Compact status
atl git log -n 10     # Condensed logs
atl git diff          # Optimized diff
atl git add .         # → "ok ✓"
atl git commit -m "msg"  # → "ok ✓ abc1234"
atl git push          # → "ok ✓ main"
```

### Pnpm
```bash
atl pnpm list     # Compact dependency tree
atl pnpm outdated # Available updates
atl pnpm install  # Silent installation
```

### Tests
```bash
atl cargo test      # Filtered Cargo test output
atl go test         # Filtered Go tests (NDJSON)
atl jest            # Filtered Jest output
atl vitest          # Filtered Vitest output
atl playwright test # Filtered Playwright output
atl pytest          # Filtered Python tests
atl rake test       # Filtered Ruby tests
atl rspec           # Filtered RSpec tests
atl test <cmd> [args...]  # Generic test wrapper - failures only
```

### Statistics
```bash
atl gain              # Savings dashboard
atl gain --graph      # With ASCII graph
atl gain --history    # With command history
```

## What ATL Filters

ATL compresses the output of a shell command before your agent reads it. What that looks like in practice:

| Operation | What ATL does to the output |
|-----------|-----------------------------|
| `vitest` / `jest` | Failures only; passing suites collapse to a count |
| `git status` | Compact stat format, grouped by state |
| `pnpm list` | Compact dependency tree |
| `pnpm outdated` | Package, current and target version only |
| `cargo test` | Failures only, with the assertion and location |

ATL reduces **bash output bytes**. That is the part ATL controls — it is not the same as reducing your bill by the same amount, because bash output is only one contributor to input tokens, and input tokens are only part of a bill that also counts output tokens.

See [How ATL Savings Work](docs/guide/resources/savings-explained.md) for the full explanation, including why the token counts ATL reports are estimates.

## Troubleshooting

### ATL command not found after installation
```bash
# Check PATH
echo $PATH | grep -o '[^:]*\.cargo[^:]*'

# Add to PATH if needed (~/.bashrc or ~/.zshrc)
export PATH="$HOME/.cargo/bin:$PATH"

# Reload shell
source ~/.bashrc  # or source ~/.zshrc
```

### ATL command not available (e.g., vitest)
```bash
# Update to the latest release, then check the version
cargo install --git https://github.com/rtk-ai/rtk atl --force
atl --version
```

### Compilation error
```bash
# Update Rust
rustup update stable

# Clean and recompile
cargo clean
cargo build --release
cargo install --path . --force
```

## Support and Contributing

- **Website**: https://www.rtk-ai.app
- **Contact**: contact@rtk-ai.app
- **Troubleshooting**: See [Troubleshooting](docs/guide/resources/troubleshooting.md) for common issues
- **GitHub issues**: https://github.com/rtk-ai/rtk/issues
- **Pull Requests**: https://github.com/rtk-ai/rtk/pulls

⚠️ **If you installed the wrong atl (Type Kit)**, see [Troubleshooting](docs/guide/resources/troubleshooting.md#atl-gain-says-not-a-atl-command)

## AI Assistant Checklist

Before each session:

- [ ] Verify ATL is installed: `atl --version`
- [ ] If not installed → follow "Installation" above
- [ ] If project not initialized → `atl init`
- [ ] Use `atl` for ALL git/pnpm/test/vitest commands
- [ ] Check savings: `atl gain`

**Golden Rule**: AI coding assistants should ALWAYS use `atl` as a proxy for shell commands that generate verbose output (git, pnpm, npm, cargo test, vitest, docker, kubectl).
