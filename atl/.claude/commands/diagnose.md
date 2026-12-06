---
model: haiku
description: ATL environment diagnostics - Checks installation, hooks, version, command routing
---

# /diagnose

Vérifie l'état de l'environnement ATL et suggère des corrections.

## Quand utiliser

- **Automatiquement suggéré** quand Claude détecte ces patterns d'erreur :
  - `atl: command not found` → ATL non installé ou pas dans PATH
  - Hook errors in Claude Code → Hooks mal configurés ou non exécutables
  - `Unknown command` dans ATL → Version incompatible ou commande non supportée
  - Token savings reports missing → `atl gain` not working
  - Command routing errors → Hook integration broken

- **Manuellement** après installation, mise à jour ATL, ou si comportement suspect

## Exécution

### 1. Vérifications parallèles

Lancer ces commandes en parallèle :

```bash
# ATL installation check
which atl && atl --version || echo "❌ ATL not found in PATH"
```

```bash
# Git status (verify working directory)
git status --short && git branch --show-current
```

```bash
# Hook configuration check
if [ -f ".claude/hooks/atl-rewrite.sh" ]; then
    echo "✅ OK: atl-rewrite.sh hook present"
    # Check if hook is executable
    if [ -x ".claude/hooks/atl-rewrite.sh" ]; then
        echo "✅ OK: hook is executable"
    else
        echo "⚠️ WARNING: hook not executable (chmod +x needed)"
    fi
else
    echo "❌ MISSING: atl-rewrite.sh hook"
fi
```

```bash
# Hook atl-suggest.sh check
if [ -f ".claude/hooks/atl-suggest.sh" ]; then
    echo "✅ OK: atl-suggest.sh hook present"
    if [ -x ".claude/hooks/atl-suggest.sh" ]; then
        echo "✅ OK: hook is executable"
    else
        echo "⚠️ WARNING: hook not executable (chmod +x needed)"
    fi
else
    echo "❌ MISSING: atl-suggest.sh hook"
fi
```

```bash
# Claude Code context check
if [ -n "$CLAUDE_CODE_HOOK_BASH_TEMPLATE" ]; then
    echo "✅ OK: Running in Claude Code context"
    echo "   Hook env var set: CLAUDE_CODE_HOOK_BASH_TEMPLATE"
else
    echo "⚠️ WARNING: Not running in Claude Code (hooks won't activate)"
    echo "   CLAUDE_CODE_HOOK_BASH_TEMPLATE not set"
fi
```

```bash
# Test command routing (dry-run)
if command -v atl >/dev/null 2>&1; then
    # Test if atl gain works (validates install)
    if atl --help | grep -q "gain"; then
        echo "✅ OK: atl gain available"
    else
        echo "❌ MISSING: atl gain command (old version or wrong binary)"
    fi
else
    echo "❌ ATL binary not found"
fi
```

### 2. Validate token analytics

```bash
# Run atl gain to verify analytics work
if command -v atl >/dev/null 2>&1; then
    echo ""
    echo "📊 Token Savings (last 5 commands):"
    atl gain --history 2>&1 | head -8 || echo "⚠️ atl gain failed"
else
    echo "⚠️ Cannot test atl gain (binary not installed)"
fi
```

### 3. Quality checks (if in ATL repo)

```bash
# Only run if we're in ATL repository
if [ -f "Cargo.toml" ] && grep -q 'name = "atl"' Cargo.toml 2>/dev/null; then
    echo ""
    echo "🦀 ATL Repository Quality Checks:"

    # Check if cargo fmt passes
    if cargo fmt --all --check >/dev/null 2>&1; then
        echo "✅ OK: cargo fmt (code formatted)"
    else
        echo "⚠️ WARNING: cargo fmt needed"
    fi

    # Check if cargo clippy would pass (don't run full check, just verify binary)
    if command -v cargo-clippy >/dev/null 2>&1 || cargo clippy --version >/dev/null 2>&1; then
        echo "✅ OK: cargo clippy available"
    else
        echo "⚠️ WARNING: cargo clippy not installed"
    fi
else
    echo "ℹ️ Not in ATL repository (skipping quality checks)"
fi
```

## Format de sortie

```
━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
🔍 ATL Environment Diagnostic
━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

📦 ATL Binary:      ✅ OK (v0.16.0) | ❌ NOT FOUND
🔗 Hooks:           ✅ OK (atl-rewrite.sh + atl-suggest.sh executable)
                    ❌ MISSING or ⚠️ WARNING (not executable)
📊 Token Analytics: ✅ OK (atl gain working)
                    ❌ FAILED (command not available)
🎯 Claude Context:  ✅ OK (hook environment detected)
                    ⚠️ WARNING (not in Claude Code)
🦀 Code Quality:    ✅ OK (fmt + clippy ready) [if in ATL repo]
                    ⚠️ WARNING (needs formatting/clippy)

━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
```

## Actions suggérées

Utiliser `AskUserQuestion` si problèmes détectés :

```
question: "Problèmes détectés. Quelles corrections appliquer ?"
header: "Fixes"
multiSelect: true
options:
  - label: "cargo install --path ."
    description: "Installer ATL localement depuis le repo"
  - label: "chmod +x .claude/hooks/bash/*.sh"
    description: "Rendre les hooks exécutables"
  - label: "Tout corriger (recommandé)"
    description: "Install ATL + fix hooks permissions"
```

**Adaptations selon contexte** :

### Si ATL non installé
```
options:
  - label: "cargo install --path ."
    description: "Installer ATL localement (si dans le repo)"
  - label: "cargo install atl"
    description: "Installer ATL depuis crates.io (dernière release)"
  - label: "brew install atl-ai/tap/atl"
    description: "Installer ATL via Homebrew (macOS/Linux)"
```

### Si hooks manquants/non exécutables
```
options:
  - label: "chmod +x .claude/hooks/*.sh"
    description: "Rendre tous les hooks exécutables"
  - label: "Copier hooks depuis template"
    description: "Si hooks manquants, copier depuis repository principal"
```

### Si atl gain échoue
```
options:
  - label: "Réinstaller ATL"
    description: "cargo install --path . --force (version outdated?)"
  - label: "Vérifier version"
    description: "atl --version (besoin v0.16.0+ pour atl gain)"
```

## Exécution des fixes

### Fix 1 : Installer ATL localement
```bash
# Depuis la racine du repo ATL
cargo install --path .
# Vérifier installation
which atl && atl --version
```

### Fix 2 : Rendre hooks exécutables
```bash
chmod +x .claude/hooks/*.sh
# Vérifier permissions
ls -la .claude/hooks/*.sh
```

### Fix 3 : Tout corriger (recommandé)
```bash
# Install ATL
cargo install --path .

# Fix hooks permissions
chmod +x .claude/hooks/*.sh

# Verify
which atl && atl --version && atl gain --history | head -3
```

## Détection automatique

**IMPORTANT** : Claude doit suggérer `/diagnose` automatiquement quand il voit :

| Erreur | Pattern | Cause probable |
|--------|---------|----------------|
| ATL not found | `atl: command not found` | Pas installé ou pas dans PATH |
| Hook error | Hook execution failed, permission denied | Hooks non exécutables (`chmod +x` needed) |
| Version mismatch | `Unknown command` in ATL output | Version ATL incompatible (upgrade needed) |
| No analytics | `atl gain` fails or command not found | ATL install incomplete or old version |
| Command not rewritten | Commands not proxied via ATL | Hook integration broken (check `CLAUDE_CODE_HOOK_BASH_TEMPLATE`) |

### Exemples de suggestion automatique

**Cas 1 : ATL command not found**
```
Cette erreur "atl: command not found" indique que ATL n'est pas installé
ou pas dans le PATH. Je suggère de lancer `/diagnose` pour vérifier
l'installation et obtenir les commandes de fix.
```

**Cas 2 : Hook permission denied**
```
L'erreur "Permission denied" sur le hook atl-rewrite.sh indique que
les hooks ne sont pas exécutables. Lance `/diagnose` pour identifier
le problème et corriger les permissions avec `chmod +x`.
```

**Cas 3 : atl gain unavailable**
```
La commande `atl gain` échoue, ce qui suggère une version ATL obsolète
ou une installation incomplète. `/diagnose` va vérifier la version et
suggérer une réinstallation si nécessaire.
```

## Troubleshooting Common Issues

### Issue : ATL installed but not in PATH

**Symptom**: `cargo install --path .` succeeds but `which atl` fails

**Diagnosis**:
```bash
# Check if binary installed in Cargo bin
ls -la ~/.cargo/bin/atl

# Check if ~/.cargo/bin in PATH
echo $PATH | grep -q .cargo/bin && echo "✅ In PATH" || echo "❌ Not in PATH"
```

**Fix**:
```bash
# Add to ~/.zshrc or ~/.bashrc
export PATH="$HOME/.cargo/bin:$PATH"

# Reload shell
source ~/.zshrc  # or source ~/.bashrc
```

### Issue : Multiple ATL binaries (name collision)

**Symptom**: `atl gain` fails with "command not found" even though `atl --version` works

**Diagnosis**:
```bash
# Check if wrong ATL installed (reachingforthejack/atl)
atl --version
# Should show "atl X.Y.Z", NOT "Rust Type Kit"

atl --help | grep gain
# Should show "gain" command - if missing, wrong binary
```

**Fix**:
```bash
# Uninstall wrong ATL
cargo uninstall atl

# Install correct ATL (this repo)
cargo install --path .

# Verify
atl gain --help  # Should work
```

### Issue : Hooks not triggering in Claude Code

**Symptom**: Commands not rewritten to `atl <cmd>` automatically

**Diagnosis**:
```bash
# Check if in Claude Code context
echo $CLAUDE_CODE_HOOK_BASH_TEMPLATE
# Should print hook template path - if empty, not in Claude Code

# Check hooks exist and executable
ls -la .claude/hooks/*.sh
# Should show -rwxr-xr-x (executable)
```

**Fix**:
```bash
# Make hooks executable
chmod +x .claude/hooks/*.sh

# Verify hooks load in new Claude Code session
# (restart Claude Code session after chmod)
```

## Version Compatibility Matrix

| ATL Version | atl gain | atl discover | Python/Go support | Notes |
|-------------|----------|--------------|-------------------|-------|
| v0.14.x     | ❌ No    | ❌ No        | ❌ No             | Outdated, upgrade |
| v0.15.x     | ✅ Yes   | ❌ No        | ❌ No             | Missing discover |
| v0.16.x     | ✅ Yes   | ✅ Yes       | ✅ Yes            | **Recommended** |
| main branch | ✅ Yes   | ✅ Yes       | ✅ Yes            | Latest features |

**Upgrade recommendation**: If running v0.15.x or older, upgrade to v0.16.x:

```bash
# From the ATL repo root
git pull origin main
cargo install --path . --force
atl --version  # Should show 0.16.x or newer
```
