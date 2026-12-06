<p align="center">
  <img src="https://avatars.githubusercontent.com/u/258253854?v=4" alt="ATL - Anthology Token Layer" width="500">
</p>

<p align="center">
  <strong>Proxy CLI haute performance qui elimine jusqu'a 90% de la sortie bash lue par votre agent</strong>
</p>

<p align="center">
  <a href="https://github.com/rtk-ai/rtk/actions"><img src="https://github.com/rtk-ai/rtk/workflows/Security%20Check/badge.svg" alt="CI"></a>
  <a href="https://github.com/rtk-ai/rtk/releases"><img src="https://img.shields.io/github/v/release/rtk-ai/rtk" alt="Release"></a>
  <a href="#licence"><img src="https://img.shields.io/badge/license-Apache--2.0%20%2B%20BUSL--1.1-blue.svg" alt="License: Apache-2.0 and BUSL-1.1"></a>
  <a href="https://discord.gg/RySmvNF5kF"><img src="https://img.shields.io/discord/1478373640461488159?label=Discord&logo=discord" alt="Discord"></a>
  <a href="https://formulae.brew.sh/formula/atl"><img src="https://img.shields.io/homebrew/v/atl" alt="Homebrew"></a>
</p>

<p align="center">
  <a href="https://www.rtk-ai.app">Site web</a> &bull;
  <a href="#installation">Installer</a> &bull;
  <a href="docs/TROUBLESHOOTING.md">Depannage</a> &bull;
  <a href="docs/contributing/ARCHITECTURE.md">Architecture</a> &bull;
  <a href="https://discord.gg/RySmvNF5kF">Discord</a>
</p>

<p align="center">
  <a href="README.md">English</a> &bull;
  <a href="README_fr.md">Francais</a> &bull;
  <a href="README_zh.md">中文</a> &bull;
  <a href="README_ja.md">日本語</a> &bull;
  <a href="README_ko.md">한국어</a> &bull;
  <a href="README_es.md">Espanol</a>
</p>

---

atl filtre et compresse les sorties de commandes avant qu'elles n'atteignent le contexte de votre LLM. Binaire Rust unique, zero dependance, <10ms d'overhead.

## Ce que fait ATL

ATL intercepte les commandes shell et compresse leur sortie avant que votre agent ne la lise.

| Operation | Ce que ATL fait de la sortie |
|-----------|------------------------------|
| `ls` / `tree` | Format arborescent avec compteurs de fichiers au lieu d'une ligne par entree |
| `cat` / `read` | Lecture intelligente : signatures et structure plutot que corps complets |
| `grep` / `rg` | Tronque les lignes longues, regroupe les correspondances par fichier |
| `git status` | Format stat compact, regroupe par etat |
| `git diff` | Contexte reduit, en-tetes supprimes |
| `git log` | Hash, auteur et sujet uniquement |
| `git add/commit/push` | Ligne de confirmation au lieu de la sortie de progression complete |
| `cargo test` / `npm test` | Echecs uniquement, tests reussis reduits a un compteur |
| `ruff check` | Regroupe par regle et par fichier |
| `pytest` | Echecs uniquement, traceback raccourci |
| `go test` | NDJSON parse, echecs uniquement |
| `docker ps` | Champs essentiels uniquement |

## Comment fonctionnent les economies

ATL elimine **jusqu'a 90% de la sortie bash** que votre agent lit. C'est cela que ATL mesure, et ce n'est pas la meme chose que reduire votre facture de 90%.

La sortie bash est **un contributeur parmi d'autres aux tokens d'entree**, aux cotes de votre prompt, du prompt systeme et de l'historique de conversation. Les tokens d'entree ne sont eux-memes **qu'une partie de la facture**, qui compte aussi les tokens de sortie. La reduction se dilue a chaque etape.

Les nombres de tokens rapportes par ATL sont estimes avec `octets / 4` : ATL n'embarque aucun tokenizer, donc les **pourcentages sont fiables mais les valeurs absolues en tokens restent approximatives**.

> Explication complete : [Comment fonctionnent les economies ATL](docs/guide/resources/savings-explained.md)

## Installation

### Homebrew (recommande)

```bash
brew install atl
```

### winget (Windows)

La manière la plus simple d'installer sur Windows — une seule commande, aucune modification de PATH requise :

```powershell
winget install atl-ai.atl
```

### Installation rapide (Linux/macOS/Git for Windows)

```bash
curl -fsSL https://raw.githubusercontent.com/rtk-ai/rtk/refs/heads/master/install.sh | sh
```

### Cargo

```bash
cargo install --git https://github.com/rtk-ai/rtk atl
```

### Édition Apache-2.0 (open source uniquement, usage commercial autorisé)

Le même binaire `atl` compilé sans le moteur de compression BUSL-1.1 : le système de réécriture de hooks et tous les filtres de commandes, sous Apache-2.0 seul.

```bash
curl -fsSL https://raw.githubusercontent.com/rtk-ai/rtk/refs/heads/master/install.sh | ATL_EDITION=oss sh
brew install atl-ai/tap/atl-oss
cargo install --git https://github.com/rtk-ai/rtk atl --no-default-features
```

### Verification

```bash
atl --version   # Doit afficher "atl 0.27.x"
atl gain        # Doit afficher les statistiques d'economies
```

> **Attention** : Un autre projet "atl" (Rust Type Kit) existe sur crates.io. Si `atl gain` echoue, vous avez le mauvais package.

## Demarrage rapide

```bash
# 1. Installer le hook pour l'outil d'IA correspondant
atl init --global               # Claude Code (par defaut)
# Suivre les instructions pour enregistrer dans ~/.claude/settings.json
atl init --agent trae           # Trae (projet)
atl init --global --agent trae  # Trae (global)

# 2. Redemarrer l'outil d'IA correspondant, puis tester
git status  # Automatiquement reecrit en atl git status
```

Le hook reecrit de maniere transparente les commandes (ex: `git status` -> `atl git status`) avant execution.

## Comment ca marche

```
  Sans atl :                                       Avec atl :

  Claude  --git status-->  shell  -->  git          Claude  --git status-->  ATL  -->  git
    ^                                   |             ^                      |          |
    |        ~2 000 tokens (brut)       |             |   ~200 tokens        | filtre   |
    +-----------------------------------+             +------- (filtre) -----+----------+
```

Quatre strategies appliquees par type de commande :

1. **Filtrage intelligent** - Supprime le bruit (commentaires, espaces, boilerplate)
2. **Regroupement** - Agregat d'elements similaires (fichiers par dossier, erreurs par type)
3. **Troncature** - Conserve le contexte pertinent, coupe la redondance
4. **Deduplication** - Fusionne les lignes de log repetees avec compteurs

## Commandes

> Les pourcentages ci-dessous sont des **reductions d'octets de sortie bash**, mesurees avec l'estimateur `octets / 4` de ATL. Voir [Comment fonctionnent les economies](#comment-fonctionnent-les-economies).

### Fichiers
```bash
atl ls .                        # Arbre de repertoires optimise
atl read file.rs                # Lecture intelligente
atl read file.rs -l aggressive  # Signatures uniquement
atl find "*.rs" .               # Resultats compacts
atl grep "pattern" .            # Resultats groupes par fichier
atl diff file1 file2            # Diff condense (code 0 : identiques, 1 : differents, 2 : erreur de lecture)
```

### Git
```bash
atl git status                  # Status compact
atl git log -n 10               # Commits sur une ligne
atl git diff                    # Diff condense
atl git add                     # -> "ok"
atl git commit -m "msg"         # -> "ok abc1234"
atl git push                    # -> "ok main"
```

### Tests
```bash
atl jest                        # Jest compact
atl vitest                      # Vitest compact
atl pytest                      # Tests Python (-90%)
atl go test                     # Tests Go (-90%)
atl cargo test                  # Tests Cargo (-90%)
atl test <cmd> [args...]        # Echecs uniquement (-90%), argv direct
```

### Build & Lint
```bash
atl lint                        # ESLint groupe par regle
atl tsc                         # Erreurs TypeScript groupees
atl cargo build                 # Build Cargo (-80%)
atl cargo clippy                # Clippy (-80%)
atl ruff check                  # Linting Python (-80%)
```

### Conteneurs
```bash
atl docker ps                   # Liste compacte
atl docker logs <container>     # Logs dedupliques
atl kubectl pods                # Pods compacts
```

### Analytics
```bash
atl gain                        # Statistiques d'economies
atl gain --graph                # Graphique ASCII (30 jours)
atl discover                    # Trouver les economies manquees
```

## Configuration

```toml
# ~/.config/atl/config.toml
[tracking]
database_path = "/chemin/custom.db"

[hooks]
exclude_commands = ["curl", "playwright"]

[tee]
enabled = true
mode = "failures"
```

## Documentation

- **[TROUBLESHOOTING.md](docs/guide/resources/troubleshooting.md)** - Resoudre les problemes courants
- **[INSTALL.md](INSTALL.md)** - Guide d'installation detaille
- **[ARCHITECTURE.md](docs/contributing/ARCHITECTURE.md)** - Architecture technique

## Contribuer

Les contributions sont les bienvenues ! Ouvrez une issue ou une PR sur [GitHub](https://github.com/rtk-ai/rtk).

Rejoignez la communaute sur [Discord](https://discord.gg/RySmvNF5kF).

## Licence

Licence Apache 2.0 pour la CLI — voir [LICENSE](LICENSE). Les composants `engine/` et `proxy/` sont sous licence BUSL-1.1 (voir leurs fichiers LICENSE).

## Avertissement

Voir [DISCLAIMER.md](DISCLAIMER.md).
