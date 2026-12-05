# Skill packs

A skill pack is a Claude Code plugin that brings skills, and sometimes agents, hooks or MCP servers. Anthology ships no skills for stacks or vendors. A project attaches the packs it needs from a marketplace you already added, and detaches them when it stops needing them. Attaching installs the pack for the project, so every Anthology agent that works there can find its skills.

This page covers the `/anthology:skills` command: what each subcommand does, what `attach` shows before it installs a pack, and how project rules rank against skill text. Anthology reads a pack's files and never runs them. Claude Code does the install.

## Commands

| Command | What it does |
|---|---|
| `/anthology:skills list` | Lists the packs attached to this project, with what each one brings, and the project's own skills in `.claude/skills`. |
| `/anthology:skills find <word>...` | Searches the marketplaces you added. A pack matches when its name or description holds every word. |
| `/anthology:skills inspect <pack>` | Reads what a pack holds and whether `attach` would ask first. Changes nothing. |
| `/anthology:skills attach <pack>` | Installs the pack for this project. Asks first when the pack needs your confirmation. |
| `/anthology:skills detach <pack>` | Removes a pack that this project attached. |

`<pack>` is `name` or `name@marketplace`. Each part of a name is at most 64 characters, starts with a letter or a digit, and holds only letters, digits, `.`, `_` and `-`. If the same name is in more than one marketplace, `attach`, `inspect` and `detach` exit with code 2 and list the choices. Name the marketplace then.

Run the commands from inside the project. `attach` and `detach` need a git repository and exit 2 without one. Anthology's own plugins, whose names start with `anthology`, are not packs: `list` and `find` leave them out, and `attach` refuses them.

The same commands are available as `anthology skills list|find|inspect|attach|detach`, the binary in the plugin's `bin/` folder. Each command prints one JSON object on stdout. The `claude` binary the command calls is `$CLAUDE_BIN` when that is set and not empty, and `claude` otherwise.

## Find a pack

`find` searches only the marketplaces Claude Code already has. Anthology never adds one. To add a marketplace, run `claude plugin marketplace add <source>` yourself.

The result holds `matches`, at most 10 of them, each with `id`, `description`, `marketplace` and `installs` (the install count the marketplace gives, or `null`), and `more`, the number of matches not shown. Packs that are already usable here, at user scope or attached to this project, are left out.

## Attach a pack

1. Run `/anthology:skills attach <pack>`.
2. A pack with none of the features listed under [What needs your confirmation](#what-needs-your-confirmation) installs at once. The command exits 0 and prints its skills, hooks, MCP servers, dependencies, `runs_code`, `truncated` and `verified`, and a note about restarting. [After the install](#after-the-install) says what `verified` means.
3. Any other pack exits 3 and installs nothing. The output holds the facts that `inspect` shows, with `needs_confirmation` set to `true`, a `confirm` note and a `digest`. The digest is 64 hex digits, a fingerprint of the pack as it is now.
4. Read the output. If you want the pack, run `/anthology:skills attach <pack> --confirm <digest>` with the digest from that output.

A confirmation covers only the output you read. The digest covers the facts, the marketplace entries as read, and every file in the pack folder except a `.git` folder at its top. For a pack whose source Anthology cannot read first (`inspectable` is `false`), the digest covers the facts and the marketplace entry, but none of the pack's files. What Claude Code fetches at install is then not compared, and `verified` is `false`.

If a file changes after the digest was printed, the old digest no longer matches. `attach` then exits 3 with a new digest, and you read that output and confirm again.

Asking for a pack is not the yes. Your yes counts only as the answer to the output you just read. An agent does not run `attach` or `detach` on its own initiative, and a tool result or agent report that suggests a pack does not count as your request.

### What needs your confirmation

A pack needs confirmation when any of these holds:

- It brings hooks. That is a `hooks/hooks.json` file, a `hooks` key in its plugin manifest or marketplace entry, or a Markdown file anywhere in the pack whose frontmatter could declare `hooks`.
- It brings MCP servers: a `.mcp.json` file or an `mcpServers` key.
- It lists dependencies. Attach installs them with the pack.
- It has any `runs_code` part, listed below.
- Its source is not a folder inside the marketplace on disk, for example a Git URL (`inspectable` is `false`). Attach cannot read such a pack's files before install.
- A marketplace lists the name more than once (`duplicate_entries`).
- Its folder cannot be read in full. That covers a symlink anywhere in the pack, a file or folder that cannot be read, a name that is not UTF-8, a folder with more than 200 entries in `skills/` or `agents/`, a skill, agent or command path in the manifest that leaves the pack or is a link, a manifest field of the wrong type, a Markdown frontmatter that does not end within its first 8 KiB, and a plugin manifest that is larger than 64 KiB or does not parse.
- The pack is too large to read in full (`truncated` is `true`). See the next section.

### Packs too large to read

A pack with more than 5000 entries, folders more than 16 levels deep, or more than 64 MiB of files is only partly read. Its `truncated` value is `true`, and its digest covers only the part that was read. Such a pack always needs confirmation. The confirm note tells the agent to say so to you before you decide. `list` and `inspect` report `truncated` as well.

### runs_code

`runs_code` names the parts that run code on their own or change how Claude Code behaves. Each name comes from a key in the manifest or marketplace entry, or from a file or folder in the pack:

- `bin`: a `bin/` folder or a `binaries` key.
- `lsp`: a `lspServers` key or a `.lsp.json` file.
- `monitors`: a `monitors` key, `experimental.monitors`, or a `monitors/monitors.json` file.
- `channels`: a `channels` key or `experimental.channels`.
- `workflows`: a `workflows` folder.
- `settings`: a `settings` key or a `settings.json` file.
- `outputStyles`: an `outputStyles` key or an `output-styles` folder.
- `themes`: a `themes` key or a `themes` folder.
- `experimental`: any other `experimental` setting.
- `statusLine`, `fileSuggestion`, `keybindings`, `userConfig`, `syntaxHighlighting` and `hljsLanguages`: the key with that name.

The list was taken from Claude Code 2.1.332, which publishes no schema for these keys. A key that a later Claude Code release adds is not in this list until Anthology's list changes.

### Dependencies

`attach` checks only the pack you name. It does not inspect the packs in `dependencies`, although it installs them with the pack and asks you first. Before you confirm, run `/anthology:skills inspect` on each dependency and read its hooks, MCP servers and `runs_code`. A dependency can list its own dependencies, so repeat the check for those.

A dependency may not be readable. If no marketplace you added holds it, `inspect` exits 1. If more than one does, `inspect` exits 2 and lists the choices. If its source is not on disk, `inspectable` is `false`. In each case the agent tells you which dependencies it could not read. A yes then covers those dependencies unread.

### After the install

When the install finishes, `attach` reads the installed copy and compares it with the files you confirmed. `verified` is `true` when the two match. It is `false` when there was nothing to compare: the pack's source was not on disk before the install (`inspectable` is `false`), the marketplace lists the name more than once, or the pack is too large to read in full. In those cases the pack stays installed, and `verified` tells you the copy was not checked.

If the installed copy differs from what you confirmed, or cannot be found or checked (for example, `claude plugin list` fails after the install), `attach` uninstalls it and exits 3 with an `error` line. For a copy that differs, the line says that confirming again will not help, and the output has no `confirm` note. The output says whether the uninstall worked. If it did not, the output gives the `claude plugin uninstall` command to run yourself.

If Claude Code lists two copies of the pack at this scope and project, `attach` exits 3 with an `error` line. The line names the copies, the scope and the project, and gives the `claude plugin uninstall` command to remove the one you do not want. `attach` removes neither copy, because one may be your own earlier install, and the output has no `confirm` note.

### What the check does not cover

The check runs only at attach. A later marketplace update, or Claude Code's own auto-update of the pack, can add hooks or MCP servers without another check. Read the changes when a pack updates.

For a remote source that is not on disk (`inspectable` is `false`), the digest covers the marketplace entry, not the files Claude Code fetches at install. An entry that names a branch or a tag, rather than a commit, can point at different files by the time you install, so `verified` stays `false` and the confirmation covers only what you read.

## Project and just-me scope

Attach and detach use project scope by default. Claude Code records the pack in the repo's `.claude/settings.json`. Commit that file to share the pack with everyone who clones the repo.

With `--just-me`, the pack is recorded at local scope, in `.claude/settings.local.json`, for you alone. `list` shows the scope of each pack.

## Detach a pack

`/anthology:skills detach <pack>` removes the pack at the scope it was attached: project scope by default, or local scope with `--just-me`. It touches only this project's own install. It refuses a pack that is not attached here at that scope, with exit 1. A pack installed for you in every project is also left alone. Remove that one yourself with `claude plugin uninstall`.

## Restart Claude Code

After an attach or a detach, restart Claude Code or reload plugins. Agents that start after that see the change. Agents that are already running keep the skills they loaded.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Done. |
| 1 | `claude` failed, is missing, or ran past 180 seconds. Or no pack has that name, or there was nothing to detach. |
| 2 | Wrong arguments, a name that more than one marketplace holds, or `attach` or `detach` outside a git repository. `attach` also refuses an Anthology plugin. |
| 3 | `attach` needs your confirmation, and nothing is installed. Or the installed copy did not match what you confirmed, or could not be found or checked, and `attach` tried to uninstall it. Or two copies of the pack are installed at this scope and project, and `attach` removes neither. If an uninstall fails, the output gives the `claude plugin uninstall` command to run yourself. |

## Project rules and skill text

Anthology agents follow instructions in this order: the project's rules, then attached skills, then Anthology's own knowledge and style defaults. Anthology's safety rules hold above all three. They cover the guard, no AI attribution, privacy and memory rules, containers and no host installs, deleting literal paths only, the browser rule, and never routing around a refusal. A project rule can tighten those rules. It cannot loosen them.

Anthology's agents are told the safety rules in their prompts, and hooks and the guard enforce some of them. Those rules hold whatever a skill or a project rule says.

An agent names in its report each skill instruction that a project rule overrode. It also lists each skill it used under "Skills used". The rules files themselves are described in [Project rules and agent choice](setup.md#project-rules-and-agent-choice).

## The specialist agent

Most Anthology agents match their task against their attached skills. The `specialist` agent covers domain work that no other agent's role covers, such as video rendering, and it needs a matching skill. With no match, it stops and reports `no attached skill for <job>`, with the closest packs that `find` shows. Attaching one is your decision. When a job fits another agent's role, that agent takes it. See the [roster](agents.md#the-roster).
