---
title: Installation
description: Install ATL via curl, Homebrew, winget, Cargo, or from source, and verify the correct version
sidebar:
  order: 1
---

# Installation

## Name collision warning

Two unrelated projects share the name `atl`. Make sure you install the right one:

- **Anthology Token Layer** (`rtk-ai/rtk`) — this project, a token-saving CLI proxy
- **Rust Type Kit** (`reachingforthejack/atl`) — a different tool for generating Rust types

The easiest way to verify you have the correct one: run `atl gain`. It should display the savings dashboard. If it returns "command not found", you either have the wrong package or ATL is not installed.

## Check before installing

```bash
atl --version   # should print: atl x.y.z
atl gain        # should show the savings dashboard
```

If both commands work, ATL is already installed. Skip to [Project initialization](#project-initialization).

## Quick install (Linux, macOS, or Git Bash on Windows)

```bash
curl -fsSL https://raw.githubusercontent.com/rtk-ai/rtk/master/install.sh | sh
```

Installs to `~/.local/bin`. Add it to your PATH if it is not there already:

```bash
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc   # or ~/.zshrc
```

## Homebrew (macOS and Linux)

```bash
brew install atl-ai/tap/atl
```

## winget (Windows)

```powershell
winget install atl-ai.atl
```

## Cargo

:::caution[Name collision risk]
`cargo install atl` may install **Rust Type Kit** instead of Anthology Token Layer — two unrelated projects share the same crate name. Use the explicit Git URL to guarantee the correct package:
:::

```bash
cargo install --git https://github.com/rtk-ai/rtk --branch master atl
```

## Pre-built binaries (Windows, Linux, macOS)

Download from [GitHub releases](https://github.com/rtk-ai/rtk/releases):

- macOS: `atl-x86_64-apple-darwin.tar.gz` / `atl-aarch64-apple-darwin.tar.gz`
- Linux: `atl-x86_64-unknown-linux-musl.tar.gz` / `atl-aarch64-unknown-linux-musl.tar.gz`
- Windows: `atl-x86_64-pc-windows-msvc.zip`

**Windows users**: Extract the zip and place `atl.exe` in a directory on your PATH. Run ATL from Command Prompt, PowerShell, or Windows Terminal — do not double-click the `.exe` (it prints usage and exits immediately). See [Windows](#windows) below — the hook system works natively, no WSL required.

## Apache-2.0 edition

The same `atl` binary built without the BUSL-1.1 compression engine — the hook rewrite system and every command filter, under Apache-2.0 alone. Pick this if your policy does not allow a source-available licence in the build.

```bash
curl -fsSL https://raw.githubusercontent.com/rtk-ai/rtk/master/install.sh | ATL_EDITION=oss sh
brew install atl-ai/tap/atl-oss
cargo install --git https://github.com/rtk-ai/rtk --branch master atl --no-default-features
```

Release assets are named `atl-oss-<target>`, with `atl-oss` Debian and RPM packages alongside. The binary is still called `atl`, so hooks and scripts are unchanged — but the two editions conflict and cannot be installed together.

See [Editions and Licensing](../resources/editions.md) for what the edition omits and where the licence boundary falls.

## Windows

ATL works fully on native Windows. Since **v0.37.2** the auto-rewrite hook runs as a native binary command (`atl hook claude`) — no Unix shell, bash, or jq required — so commands are rewritten transparently in Command Prompt, PowerShell, and Windows Terminal, exactly as on Linux and macOS.

### Native Windows (manual install)

Prefer [winget](#winget-windows) if you can — it handles PATH for you.

```powershell
# 1. Download and extract atl-x86_64-pc-windows-msvc.zip from releases
# 2. Add atl.exe to your PATH (e.g. C:\Users\<you>\.local\bin)
# 3. Initialize - installs the native binary hook
atl init -g
```

**Upgrading from an older install?** If you set ATL up before v0.37.2 you may still have the legacy `atl-rewrite.sh` shell hook, which does need a Unix shell. Re-run `atl init -g` to migrate to the native binary hook.

**Prerequisites**: some filters shell out to [ripgrep](https://github.com/BurntSushi/ripgrep) (`rg`). Install it and keep it on your PATH to avoid `Binary 'rg' not found on PATH` warnings:

```powershell
winget install BurntSushi.ripgrep.MSVC
```

### WSL

[WSL](https://learn.microsoft.com/en-us/windows/wsl/install) also works and behaves exactly like Linux:

```bash
curl -fsSL https://raw.githubusercontent.com/rtk-ai/rtk/master/install.sh | sh
atl init -g
```

| Feature | Native Windows | WSL |
|---|---|---|
| Filters (cargo, git, …) | Full | Full |
| Auto-rewrite hook | Yes (native binary) | Yes |
| `atl init -g` | Hook mode | Hook mode |
| `atl gain` / analytics | Full | Full |

## Verify installation

```bash
atl --version   # atl x.y.z
atl gain        # savings dashboard
```

If `atl gain` fails but `atl --version` succeeds, you installed Rust Type Kit by mistake. Uninstall it first:

```bash
cargo uninstall atl
```

Then reinstall using one of the methods above.

## Project initialization

For a single project, `atl init` adds the ATL block to `./CLAUDE.md` and a `.atl/filters.toml` template, without installing a hook:

```bash
atl init
```

To install the Claude Code hook (registered in `~/.claude/settings.json`, applies to every project):

```bash
atl init --global
```

## Uninstall

```bash
atl init -g --uninstall    # remove hook, ATL.md, and settings.json entry
cargo uninstall atl         # remove binary (if installed via Cargo)
brew uninstall atl          # remove binary (if installed via Homebrew)
winget uninstall atl-ai.atl # remove binary (if installed via winget)
```
