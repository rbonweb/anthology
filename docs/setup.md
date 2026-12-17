# Setup, updating and removing

This page covers what `/anthology:setup` checks and changes, what Anthology does at session start, how to replace the official superpowers and design-skills plugins, and the full steps for updating and removing.

## What `/anthology:setup` does

It checks your machine, then shows every change and applies them only after you confirm once. Run it in each repo you want memory in. The first run also does the one-time machine setup.

1. **Doctor.** Checks:
   - the `anthology` binary that the guardrails use is installed and matches its `anthology.lock`;
   - the installed guardrails/wrapper version against `anthology.lock` and the version the plugin manager records, so a stale wrapper or plugin entry is named (`guardrails_version`);
   - whether the current repo is approved for Anthology memory; when it is not, the check prints the one-step command that approves it (`repo_approval`, see [One-step repo approval](#one-step-repo-approval));
   - the project's generic CI tool list from `.claude/anthology.json` (`ci_tools`), only when the project opts in with a list (see [CI runner tool preflight](ci-runners.md#ci-runner-tool-preflight));
   - `node` and `docker` are on your path, and Docker is running;
   - BrowserOS Neo is installed or configured as an MCP server. It is found as any `BrowserOS*.app` in `/Applications` or `~/Applications`, a `browseros` binary on your path, or an MCP server in any scope. A separate check says whether that server is named `browseros-neo`, because agents call `mcp__browseros-neo__*`;
   - the ATL binary and the platform. On Windows, setup refuses and stops.

   Doctor also checks the compatibility assumptions Anthology relies on: the plugin's `bin/` wrappers exist and (inside Claude Code) are on your path, the plugin data folder exists, and agent notes land in `.claude/agent-memory/anthology-<agent>/` (agents save them with `anthology-mem save`; Claude Code preloads them only while its auto memory is on). If `CLAUDE_CODE_SUBAGENT_MODEL` is set, it says where (see [Agent models](agents.md#agent-models)). After a first setup it also checks that the plugin-read permission (step 4) still matches where the plugin is installed.
2. **Duplicates.** If you have the official `superpowers` or `design-skills` installed, it recommends uninstalling them and shows the commands for you to run (see [Replacing the official superpowers and design-skills](#replacing-the-official-superpowers-and-design-skills)).
3. **Binaries.** Makes sure the `anthology` binary that `anthology-guardrails` pins is installed, with the same download and checks as at session start (see [The `anthology` binary](binary.md)). Then it downloads the pinned ATL binary for your platform from this repo's releases, checks its sha256 against `atl.lock` and installs it in the plugin's data folder. If the download or the check fails, nothing is installed and setup shows a warning.
4. **Settings.** Edits `~/.claude/settings.json`:
   - allows `Bash(atl *)`. ATL's hook never widens it: a command is rewritten, and a typed `atl bypass <cmd>` or other `atl …` line is let through, only when the command is read-only or your own allow rules cover it, and it asks otherwise (see [The `Bash(atl *)` risk](atl.md#the-bashatl--risk));
   - allows `Bash(anthology-mem save *)`, so agents that cannot edit files can still save their own memory notes (see [Saving notes](memory.md#saving-notes-anthology-mem-save));
   - denies `Read(...)` on the Chrome and Chromium data folders and everything under them: `~/Library/Application Support/Google` and `.../Chromium` on macOS, `~/.config/google-chrome` and `~/.config/chromium` (with the `-beta`, `-dev` and similar channel variants) on Linux;
   - allows `Read(...)` on the parent folder of the plugin's install location, so agents can read their own knowledge files. Outside auto mode, Claude Code does not auto-approve those reads;
   - sets `worktree.baseRef` to `"head"`, so agents that work in a worktree start from your current commit instead of the remote's default branch;
   - sets `crossSessionInbound` to `"accept"`, so other Claude Code sessions on this machine can send this one messages (see [Messaging between sessions](#messaging-between-sessions)). Setup adds it only when the key is not set yet: a value you already set, whatever it is, is left as it is and the preview does not show the key;
   - sets `model` to `"sonnet"` and `advisorModel` to `"opus"`, so Sonnet runs the session and consults Opus at decision points (see [Default model](#default-model)). Each key is added only when it is not set yet: a value you already set, whatever it is, is left as it is;
   - only if you say yes to its own question: removes `CLAUDE_CODE_SUBAGENT_MODEL` from the `env` block (see [Agent models](agents.md#agent-models)).
5. **Memory.** Approves the current repo for memory (you can decline this step). That adds two `merge=union` lines to the repo's `.gitattributes` and `"autoMemoryEnabled": false` to the repo's committed `.claude/settings.json`, merged into what is there.
   - The preview shows the `.gitattributes` change as a diff. It adds only the lines that are missing and keeps the rest of the file. Commit the file: a worktree or clone made from a commit without it does not union-merge the index files.
   - The setting turns off Claude Code's own auto memory in this repo, so the repo's `.claude/memory/` and your personal memory are the only memory. Other repos keep auto memory, and your user-wide settings are not touched for this.
   - The file is committed, so once you push it, auto memory is off for everyone who uses the repo, including teammates who do not use Anthology.
   - Auto memory also covers Claude Code's subagent memory, so in this repo roster agents no longer get their `MEMORY.md` preloaded. Each agent's prompt tells it to read its own.
   - The same step adds the `attribution` setting to that file (see [Commits carry only your name](guardrails.md#commits-carry-only-your-name)). A value you already set for either key is left as it is, and the preview says so. `remove` takes out only what setup added.
   - Setup also creates the personal-memory folder.
   - If Claude Code kept notes for this folder before Anthology (the old path-keyed `~/.claude/projects/<encoded path>/memory/`), setup lists each one and where it would go. If you say yes (recommended), `project`, `feedback` and `reference` notes are copied into the repo's `.claude/memory/` as `<type>-<slug>.md`, and `user` notes into personal memory. The originals are left in place, never deleted, and Claude Code no longer loads them. Notes the privacy scan flags (home paths, emails, IP addresses, private host names, ssh targets and key paths, secrets) and notes without a type are listed and not moved. Without your yes, nothing goes into the repo.
6. **Project rules and agent choice.** Asks which rules files the project has and which agents should do its jobs, then records the answers in `.claude/anthology.json`. It counts only in the repo you approved in step 5. See [Project rules and agent choice](#project-rules-and-agent-choice).
7. **Helper.** Runs when setup finds an OpenCode key file in `~/.config/anthology-helper/`, when `opencode models` on your machine lists `opencode-go/` models, or when it finds a key file in the older `~/.config/anthology/` folder. Otherwise this step says nothing and changes nothing. When it runs, setup asks for the key file and its variable and shows the Console connections (none for a Go-only setup), then asks for the roles and the quota behavior. The connection ids are not typed in the chat: you set them in the Anthology plugin option `console_provider_ids`, in Claude Code's plugin settings, and the preview shows the ids and where they came from (see [Where the connection ids live](helper.md#where-the-connection-ids-live)). It makes one small call on each enabled connection when it checks them, and shows the roles and their defaults. Its writes go to Anthology's own user state and, in an approved repo, to `"helper": true` in `.claude/anthology.json`. Setup writes nothing to Claude Code's settings. See [Helper](helper.md#setup).

When it finishes, restart the session so the new permissions and the ATL hook take effect. Nothing is written to `~/.claude/CLAUDE.md`.

After it finishes, setup asks whether to run a malicious-code check on this repo. It says first that Claude Code is already open in the repo, so the repo's hooks, env settings and MCP servers may have run. The check still reads install scripts, editor tasks and hidden code that have not run yet. For a repo you did not write, the safest check runs before you open Claude Code in it, with `/anthology:check-repo <path>` from a session in another folder. If you say yes, setup runs the check with `--opened`. See [Check a repo before you open it](check-repo.md).

## What happens at session start

After setup, some things happen on their own at session start. Anthology delivers the routing guide, runs the guardrails self-test (see [Guardrails](guardrails.md)), reconciles the ATL binary with `atl.lock`, and in approved repos keeps memory working (see [Memory](memory.md)).

It also tells you when something needs attention:

- Until you have run `/anthology:setup`, it prints a one-line reminder to do so.
- It warns you if the plugin has moved so that agents can no longer read their knowledge files. Re-run `/anthology:setup` to fix that.
- It prints one loud line when a compatibility assumption breaks: Claude Code did not pass `CLAUDE_PLUGIN_DATA`, the plugin's `bin/` wrappers are missing or not executable, agent memory was written somewhere other than `anthology-<agent>/`, or `CLAUDE_CODE_SUBAGENT_MODEL` is set (run `/anthology:setup` to remove it).
- When a release changes the `settings.json` entries that setup makes and one of them is missing, it prints "anthology settings changed in this release — run /anthology:setup to review" and changes nothing itself. If you deleted one of those entries on purpose (for example `Bash(atl *)`), the line returns at each session start after every such release, until you run setup again.
- When the official `superpowers` plugin is enabled next to Anthology's own `anthology-superpowers`, it prints one line at each session start (not on resume, clear or compact) that names both and gives the command that disables the official one, for example `claude plugin disable superpowers@claude-plugins-official -s user`. Both would otherwise load their instructions. It names the official plugin and not `anthology-superpowers` because `anthology` lists `anthology-superpowers` as a dependency, and Claude Code refuses to disable a plugin that an enabled one requires. A plugin manifest has no way to mark a dependency optional.
- If the personal-memory folder is a symlink or not a folder, it prints a line saying personal memory was not loaded and nothing was moved or copied.
- When the repo holds files that run code when Claude Code or an editor opens it (hooks, env or helper commands in `.claude/settings.json` or `.claude/settings.local.json`, `.mcp.json` servers, a VS Code task that runs on folder open, `.envrc`), it prints one line naming them, once for each repo, and points to `/anthology:check-repo`. It is not printed on resume, clear or compact (see [If the repo is already open](check-repo.md#if-the-repo-is-already-open)).

When another program drives the session, Anthology stays quiet instead (see [Host mode](agents.md#host-mode)).

## Project rules and agent choice

`.claude/anthology.json` at the repo root holds two settings that shape the Anthology agents in that repo: the rules files they read first, and the agent choice. Setup writes them when you pass `--rules` or `--agents`, and you can also edit the file by hand. Both count only in a repo you approved in `/anthology:setup`. In any other repo, agents read no rules, and session start says the agent choice was ignored.

### Rules files

Every Anthology agent reads these files, in this order, before any other work:

1. `CLAUDE.md` at the repo root, when the file exists.
2. The files in the `rules` key. With no `rules` key, the one file is `.claude/anthology/project-rules.md`, the place setup suggests for a new rules file.

To add a file, pass it with `--rules <path>`. Setup writes the whole `rules` list each time, so pass every file that should count, including the ones already listed. A path is relative to the repo root. It must not contain `..` or start with `/`, and it must stay inside the repo once links are followed. An entry is at most 256 bytes and holds no backtick, no control or invisible character, and no space other than a plain one. At most seven entries fit, because `CLAUDE.md` takes the eighth place. A `rules` value that is not a list names no files, and the default file is not read either. `CLAUDE.md` is still read.

A file that does not exist yet is skipped until you create it. A file larger than 256 KiB is skipped too. The list reaches Anthology's agents when they start, and the rules rank above attached skills. See [Project rules and skill text](skill-packs.md#project-rules-and-skill-text).

### Agent choice

The `agents` key says which agents do a job:

- `"anthology"`, the default when the key is unset: Anthology's agents do the work. A project agent runs only when you ask for it.
- `"project"`: the project's own agents do the jobs they cover, and Anthology's agents do the rest.
- An object that maps a job to an agent name, for example `{"release notes": "release-bot"}`. Those jobs go to the named agents, and every other job goes to Anthology's agents. Setup does not write this form, so edit the file by hand. [Your own agents and skills](agents.md#your-own-agents-and-skills) lists the rules for job labels and names.

Setup takes `--agents anthology` or `--agents project`. Passing `--agents` replaces a job map that is already in the file, so check the file first.

### Commit the files

Commit `.claude/anthology.json` and every rules file. Agents that work in a worktree read the rules from their own checkout, so a rules file that is not committed reaches only agents that work in the main folder.

`--rules` and `--agents` need an approved repo, so setup refuses them together with `--skip-approve` and writes nothing. `/anthology:setup remove` leaves `.claude/anthology.json` and your rules files alone, so removing Anthology does not undo either setting. Once the repo is no longer approved, the file has no effect.

## Replacing the official superpowers and design-skills

Anthology carries its own copies, so setup recommends uninstalling the official ones:

- **superpowers.** `anthology-superpowers` is the same skills library under a different name, so it does not clash with the official `superpowers` (two enabled plugins with one name lose hooks and collide on commands). Both would work side by side, but their instructions would load twice. Anthology's copy also adds `references/large-builds.md` to subagent-driven-development: the rules the main session follows on long multi-agent builds (start work against published interfaces, test once at the cheapest level, one review per task, batch merges, plain-language status reports). The main session reads it only when it runs such a build.
- **design-skills.** Anthology uses it only inside its agents' knowledge. An installed copy would expose its skills loose in the main session.

Setup finds the duplicates and shows the commands. You run them yourself; setup does not:

```text
claude plugin uninstall <plugin> -s <scope>
```

`claude plugin list` shows where each copy came from and at which scope it is installed.

## Messaging between sessions

Claude Code sessions on one machine can message each other. Setup sets `crossSessionInbound` to `"accept"` in `~/.claude/settings.json` (see step 4 above), so a session takes in messages from other sessions without asking. The setting has three values:

- `accept`: the message is delivered;
- `hold`: the session is told a message arrived, and it is not delivered;
- `refuse`: the message is dropped.

To stop receiving messages, set the key to `"refuse"` (or `"hold"`) in `~/.claude/settings.json`. Setup does not set it again once the key has a value. To also stop a session from sending or listing, add permission deny rules for `SendMessage` and `ListAgents`.

A lead session can message its nested agents too. `ListAgents` lists each running agent with its id, and `SendMessage` with that id delivers the text at the agent's next tool round. A finished agent is resumed with the message. Messaging needs Claude Code 2.1.224 or newer, on macOS or Linux. Messages between sessions on this machine go over a local socket and never through Anthropic.

## Default model

Setup sets `model` to `"sonnet"` and `advisorModel` to `"opus"` in `~/.claude/settings.json` (see step 4 above). Sonnet runs the session, and Opus is the advisor it consults at decision points. For a planning-heavy session, run `/model opus` to get full Opus.

The Opus advisor works on the Anthropic API directly. Behind an LLM gateway (`ANTHROPIC_BASE_URL` set) it can be silently off: the session runs on Sonnet alone and nothing says so. This was measured once, behind one gateway, with `advisorModel` set and the advisor not attached. The cause is not confirmed: Claude Code's binary gates the advisor on the provider, a flag and the model, and which one held it back was not determined. Run `/advisor` to check. If it is off, use `/model opus` for planning-heavy sessions. `/advisor off` turns the advisor off.

## One-step repo approval

The preview's `memory.repo` says `approved: false` for a repo you have not approved, and shows `approval_command`: `anthology setup approve --cwd <path>`. That command calls Anthology's existing generic repo-approval mechanism once, with the repo at `<path>`: it records the approval, lifts the note exclusion and adds the union merge attributes. It does not implement any `anthology-mem` command, and it changes nothing outside that repo. Doctor's `repo_approval` check prints the same one-step command while the repo is unapproved; once approved, the check reports it and the command is no longer shown. See [Doctor](doctor.md#repo-approval-repo_approval).

You can also let the full `/anthology:setup` apply approve the repo as part of its memory step. `anthology setup approve` is for the case where you only want that one step, for example after a doctor message in a repo where the rest of setup is already in place.

## Command preflight and the approval cache

`anthology setup preflight --line <command> --mode <default|auto|bypass> [--record]` is the classifier behind Anthology's permission preflight. It reads a command line and reports a `kind`, a stable `shape`, whether that shape is already `cached`, whether it is `approved` in the given mode, and a `shim` when one can be offered. It never runs the command.

- A delete of literal paths only (`rm`, `rmdir` or `unlink`, with no glob, variable, substitution, tilde or brace) gets a **literal-path shim**: a narrow `Bash(<verb> -- <literal paths>)` rule that names exactly those paths. Setup offers this in place of a broad permission such as `Bash(rm *)`. The shim is never built for a non-literal target.
- A line that matches a built-in Claude Code deny marker (a sensitive path, a force flag, a pipe into a shell) is reported as `denial`. It is never cached and never offered a shim: the preflight cannot override a built-in deny, and all Anthology safety rules still hold.
- With `--record`, a cacheable shape is written to `~/.claude/anthology/state.json` under `perm_approval_cache`. The cache is bounded: at most 64 shapes are kept, and the oldest entry is dropped when it is full. Entries hold a count, not the raw command line, so the file cannot grow with the text of what you ran.
- In `bypass` and `auto` mode a shape in the cache is reported as already approved, so an agent that runs the same literal delete again is not prompted again. In `default` mode the cache is consulted but the decision is still yours. A denial is never answered from the cache.

`anthology setup remove` clears the cache along with the rest of setup's state (see [Removing](#removing)).

## Updating

Auto-update is off by default for third-party marketplaces such as `anthology`. Turn it on in `/plugin` > **Marketplaces** > `anthology`. Claude Code then checks the marketplace after a session starts and updates the installed plugins on disk. It shows "Plugin updated", and the new version loads after `/reload-plugins` or at your next launch.

Setting `DISABLE_AUTOUPDATER=1`, `DISABLE_UPDATES=1` or `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` also turns plugin auto-update off unless you set `FORCE_AUTOUPDATE_PLUGINS=1`.

Without auto-update, update by hand: run `claude plugin marketplace update anthology`, then `claude plugin update anthology@anthology` (and the same for `anthology-guardrails` and `anthology-superpowers`), and restart Claude Code.

What an update changes:

- The routing guide updates with the plugin.
- The `anthology` binary that the new `anthology.lock` pins is installed beside the old one at the next session start.
- ATL is reconciled to the pinned version at each session start.
- The memory index format is versioned and rebuilt when it changes.

### Two copies of a plugin in the cache

The plugin cache can hold two folders for one dependency, `X.Y.Z` and `X.Y.Z-<sha>`. This is Claude Code's normal cache scheme for dependencies with a version range, and only the `-<sha>` copy is used. Nothing is broken, and you do not need to act.

Claude Code removes old versions on its own, about 14 days after they are orphaned. `/plugin` shows what is installed.

To clean up by hand instead, quit all Claude Code sessions first. Then delete only the version folders whose path is not an `installPath` in `~/.claude/plugins/installed_plugins.json`. Never delete a folder that file lists.

## Removing

Run `/anthology:setup remove`. It shows every change first and asks you to confirm. It:

- takes out the settings entries Anthology added: the `Bash(atl *)` and `Bash(anthology-mem save *)` allows, the Chrome deny rules and the plugin-read allow. Rules you added yourself are never touched. `worktree.baseRef` goes back to its previous value, and so does `CLAUDE_CODE_SUBAGENT_MODEL` if setup removed it. `crossSessionInbound` goes too, but only while it still reads `"accept"` (a value you set, or changed since, stays). `model` and `advisorModel` go the same way: each is taken out only while it still reads the value setup wrote (`"sonnet"` and `"opus"`);
- takes out the `autoMemoryEnabled` and `attribution` lines setup added to each approved repo's committed `.claude/settings.json` (or restores the value they had), so Claude Code's own auto memory and attribution run again there. The file is deleted only if setup created it and nothing else is in it. Review and commit that change;
- deletes the downloaded ATL, ATL's local history (`~/.claude/anthology/atl/`), the same two for the legacy rtk install if they are still there (`<plugin data>/rtk/` and `~/.claude/anthology/rtk/`) and `~/.claude/anthology/state.json`;
- deletes the helper's state folder, `~/.claude/anthology/helper/`, with its role settings, connection state, spend and run record. The removal output lists it as `helper_data`. Your key file in `~/.config/anthology-helper/` is not part of it;
- optionally removes the repo approvals. It asks, and recommends keeping them, so memory keeps working if you reinstall.

It never deletes memory notes, the `.gitattributes` lines, the personal-memory folder or your exports. It also leaves `.claude/anthology.json`, with any `"helper"` switch in it, and your rules files alone.

Then uninstall the plugin:

```text
claude plugin uninstall anthology@anthology --prune -y
```

`--prune -y` also removes the dependencies that were installed automatically. Uninstalling without `--keep-data` also removes the plugin's data folder (the ATL binaries and the memory search index).

Remove keeps the `anthology` binaries in `~/.claude/anthology/bin/` while `anthology-guardrails` is still installed, because its guard needs them. After you uninstall, delete that folder yourself (about 6 MB per version).
