---
name: setup
description: Set up Anthology (ATL, permissions, repo memory) or remove it again with `/anthology:setup remove`. Shows every change first and applies it only after you confirm. Run only when you ask for it.
disable-model-invocation: true
---

# /anthology:setup

Installs or removes Anthology's local pieces. Nothing changes until the user confirms. Every
command below prints one JSON object. Run them from the user's current folder.

Anthology supports macOS and Linux only. If a command exits with code 2, show its message and stop.

If a Bash call is blocked with "(setup)", the guard binary is missing. The block ends with the one command the guard lets through until the binary is installed, `/bin/sh '<guardrails plugin folder>/hooks/bootstrap.sh' guard --plugin guardrails --quiet --budget 300`: copy it from the message exactly (it names the real folder), run it with a Bash timeout of 360000 ms, and then run the blocked command again. It prints `status=installed` or `status=present` when the binary is in place. `status=failed:still downloading (...)` means a slow link: the download goes on in the background, so run the same command once more. Any other `status=failed:` reason: show it, and tell the user to start a new session while online, or to disable anthology-guardrails with /plugin.

## Setup (`/anthology:setup`)

1. Preview. This writes nothing:

   ```
   "${CLAUDE_PLUGIN_ROOT}/bin/anthology" setup preview --plugin-root "${CLAUDE_PLUGIN_ROOT}" --json
   ```

   If `memory.repo.skipped` is set and `memory.repo.repos_below` is present, the current folder is not a
   repo but holds repos. List them (`repos_below` holds absolute paths; `repos_below_more` counts the
   ones not listed), ask which one to set up, and run the preview again with `--cwd <abs repo path>`
   added. Use that same `--cwd` on the apply in step 5. Skipping the repo is a valid answer: then
   continue without it, and say that the repo's memory, attribution and auto memory settings were not
   changed. Never pick a repo yourself.

   The list can be incomplete in a very large folder: only the first 200 entries are scanned. Folder
   names come from disk, so single-quote the path in the command. If a path contains a quote, a
   backtick, a `$` or a control character, tell the user and do not run it. If the rerun with `--cwd`
   still says skipped, say so and stop; do not try another repo or loop.

2. Report the environment from `doctor.checks`:
   - `platform_supported` false: stop.
   - Docker missing or not running: tests and builds run in containers, so say so and ask the user
     to install or start it (OrbStack or Docker Desktop).
   - BrowserOS Neo missing: it is the only browser Anthology uses. Ask the user to install it
     themselves and add its MCP server to Claude Code. Never offer to install any browser.
   - `browseros_tools` false: agents call `mcp__browseros-neo__*`, so the BrowserOS MCP server must be
     named exactly `browseros-neo` (user, local, project or managed scope; a plugin-provided server gets
     a different tool prefix). Show the `detail`, which names what was found, and ask the user to
     rename it. `null` means no BrowserOS server is configured (the BrowserOS check above covers it),
     or that the only one was found in the project's `.mcp.json` and is not approved (the `detail`
     says so): ask the user to approve it in Claude Code, or add the server at user scope.
   - `subagent_model` false: `CLAUDE_CODE_SUBAGENT_MODEL` overrides every agent's model, so the
     roster's opus/sonnet/haiku tiers do not apply. Step 4 handles it from the top-level
     `subagent_model`. Continue either way.
   - `path_wrappers` or `plugin_data` false: a Claude Code change broke an assumption Anthology
     relies on (the plugin's `bin/` on PATH or the plugin data folder). Show the `detail`, say so, and
     ask the user to report it. `null` just means there is nothing to check yet.
   - `agent_memory_path` `null` with a `detail` naming a `.claude/agent-memory/<name>/` folder: only a
     possible problem (it may be the user's own agent). Show the `detail` as a note, never a failure.
   - Node missing: some project tooling needs it; explain, and continue.
   - `atl` `null`: the ATL (Anthology Token Layer) wiring is not part of this install yet; the ATL
     step is skipped.
   - `atl_savings`: what ATL did so far, from its own history: how many of the commands the hook
     saw went through ATL, and how many output tokens that saved. Show the `detail` as a note, so the
     user can judge whether ATL is worth keeping. `null` means there is no history yet (or it cannot
     be read); it is never a failure.
3. If `duplicates` is not empty, Anthology already bundles superpowers and design-skills, so the
   separate installs conflict. Show each `command` (`claude plugin uninstall <plugin> -s <scope>`)
   and ask the user to run them. Do not run them for the user. When an item's `command` is `null`
   its scope or name was not one Claude Code accepts: show the `plugin` and `scope` as given and
   offer no command (the user can look the install up with `claude plugin list`). If
   `installed_plugins` is `unreadable`, say that Claude Code's `installed_plugins.json` could not be
   read, so duplicates were not checked; setup can continue.
4. Show every change listed below, then ask for one confirmation: apply these changes and, if
   `memory.legacy_notes` is not empty, whether to move those old notes into Anthology memory
   (recommend **yes**). If `subagent_model.removable` is true, ask a separate yes/no question in the same
   message: remove `CLAUDE_CODE_SUBAGENT_MODEL` from your user settings.json (recommend **yes**;
   `/anthology:setup remove` puts it back). If `subagent_model.elsewhere` is empty, say this lets the
   roster's model tiers apply; otherwise say it stays set in each `where`, so the tiers apply only once
   it is removed there too:
   - **ATL:** `atl` (`version`, `target`, `dest`) is downloaded, hash-checked and installed. If it
     says skipped, say so.
   - **old tool leftovers:** ATL replaces the tool earlier releases installed under its old name.
     `legacy_rtk` lists what apply deletes once settings.json is written, in this order: the
     entry `legacy_rtk.state` names (`present` says whether it is there), the downloaded folder
     `legacy_rtk.dir` and the old tool's local history `legacy_rtk.history` (the command lines it
     saw, its recall store and tee spool). Say plainly that the old history is deleted for good and
     ATL starts with an empty one. Each item's `status` says `delete`, `nothing to delete` or why
     it is left in place. If nothing is there to delete, say nothing about it. The user's own
     allow rules for the old tool are never touched (a legacy `Bash(rtk *)` rule that an earlier
     setup added is replaced by `Bash(atl *)`).
   - **settings.json:** show `settings.diff` as a diff. Values outside
     `permissions.allow`, `permissions.deny`, `worktree.baseRef`, `crossSessionInbound`, `model` and `advisorModel` show as `"<redacted>"`. Every value under
     those six is shown as it is, including your own rules, so a token written inside one of your allow or
     deny rules would reach the conversation. If the diff adds `crossSessionInbound` (`"accept"`), say in one
     line: other Claude Code sessions on this machine may now send this session messages; `hold` or `refuse`
     in settings.json turns that off. If the diff adds `model` (`"sonnet"`) or `advisorModel` (`"opus"`), say in one
     line: Sonnet runs the session and consults Opus at decision points; `/model opus` gives full Opus for a
     planning-heavy session. Behind an LLM gateway (`ANTHROPIC_BASE_URL` set) the Opus advisor can be silently
     off: `/advisor` shows whether it is on. Then print this note verbatim:
     `settings.bypass_note`, which reads: "Note: `Bash(atl *)` approves any line that starts with `atl`, and `atl bypass <cmd>` runs any command. atl's hook judges such a line, and a command it rewrites to atl, as the command it runs: it lets the line through only when that command is read-only or one of your own allow rules covers it, and asks you otherwise. It also applies the deny and ask rules in your settings files (user, project, local and managed), but not rules given with `--settings` or `--disallowedTools`, server-managed settings or an MDM profile."
     If `settings.error` is set, show it and stop: nothing is written to a file that cannot be parsed.
   - **CLAUDE_CODE_SUBAGENT_MODEL:** `subagent_model.set_in` lists where it is set (never its value).
     If `removable` is true, show `subagent_model.diff` as a diff (the value reads `"<redacted>"`): this is
     the separate change the yes/no question above is about. For each item in `subagent_model.elsewhere`,
     say it is set in `where` and show `how` (one line on removing it there). Setup never changes those
     places. If `set_in` is empty, say nothing about it.
   - **repo memory:** `memory.repo`. If it has a `key`, the repo `<key>` is approved for memory and
     a union-merge rule is added to its `.gitattributes`. If it says "not a git repo", this step
     is skipped (no repo was picked from `repos_below`).
   - **Union-merge rule:** `memory.repo.union_attrs` is the `.gitattributes` change that makes the
     generated `MEMORY.md` indexes (the repo's and each agent's) merge by keeping both sides' lines,
     so parallel agents do not conflict there. Show its `diff` as a diff (only the missing lines are
     added; the rest of the file is kept) and print its `note` verbatim: the file must be committed
     for other worktrees and clones to have the rule. If `changed` is false, say nothing about it.
     If it has `skipped`, show the reason: the file is left alone.
   - **Claude Code's own auto memory:** `memory.repo.auto_memory` is the one memory change to the repo's
     committed `.claude/settings.json`: it adds `"autoMemoryEnabled": false`, so Claude Code's built-in
     auto memory does not run beside the repo's `.claude/memory/` and the personal memory. Show its `path`
     and `diff` as a diff (the value reads `"<redacted>"`; say it is `false`). Say plainly that the file
     is committed: once pushed, auto memory is off for everyone who uses the repo, including teammates who
     do not use Anthology. Auto memory also covers Claude Code's subagent memory, so in this repo roster
     agents no longer get their `MEMORY.md` preloaded (each agent's prompt tells it to read its own).
     Other keys in that file are kept. Your user-wide settings are not touched for this, and other repos
     keep Claude Code's auto memory.
     `/anthology:setup remove` puts the file back. If it has `skipped`, show the reason: the file is left
     alone and Claude Code's auto memory stays on.
   - **Commit and PR attribution:** the same `memory.repo.auto_memory` diff also holds
     `"attribution": {"commit": "", "pr": ""}`, so Claude Code stops telling the model to add a
     co-author trailer or a "Generated with" line (the no-attribution hook stays as the backstop). Say it
     is committed too, so it applies to everyone who uses the repo. A value you already set is never
     overwritten: each item in `notes` names a key that is left as it is, or says your user-wide settings
     also set `attribution` (the repo's value wins in this repo; setup only reads that file); show them. Print `user_scope`
     verbatim: setup does not touch your user-wide settings for this, and you can set the same key there
     by hand.
   - **Project rules and agent choice:** `project_rules.files` are the files every Anthology agent reads first in this repo, before any skill or Anthology knowledge (Anthology's safety rules still hold). Ask whether the project has another overrides document to add (pass each with `--rules <path>`; the default place for a new one is `project_rules.default_path`) and which agents to use: Anthology's (default), the project's own (`--agents project`), or per job (edit `agents` in `.claude/anthology.json` by hand; `--agents` replaces a per-job map that is already there, so if `project_rules.agents` is `per-job`, do not offer it unless the user wants the map gone). Say that `.claude/anthology.json` is committed and counts only in a repo approved here. `CLAUDE.md` is always read first and is not passed. `--rules` writes the whole `rules` list, which replaces the default file, so pass every file that should count, including ones `project_rules.rules` already lists (`null` there means no `rules` key, so the default is in use; `rules_rejected` counts entries in the file that no agent is sent: tell the user if it is not 0). A file passed with `--rules` must exist first: if the user names one that does not, offer to create it (only with their yes) before you apply. At most 7 files, each a plain path inside the repo; setup refuses anything else with a usage error and applies nothing. Agents that work in a worktree read the rules from their own worktree, so the rules files and `.claude/anthology.json` must be committed to reach them: say so, and that a file left uncommitted reaches only agents that work in the main folder. If `project_rules` is missing (no repo), or the user skips approval, say nothing about it: rules and the agent choice count only in an approved repo.
   - **personal memory:** the folder `memory.personal_dir` is created (private to the user).
   - **old memory notes:** if `memory.legacy_notes` is not empty, these are notes Claude Code's auto memory
     saved for this folder before Anthology. With the user's yes, each note is **copied** (never moved
     or deleted) by its `destination`: `repo` (project, feedback and reference notes) goes into
     `.claude/memory/` under the file name `target`, where everyone who can see the repo can read it;
     `personal` (user notes) goes into personal memory. A note with `destination` `none` is not moved:
     show its `reason` (privacy findings name a kind and a line, never the text; a note without a
     type is also listed; so is a note whose target is not a safe place to write). Show each note's `name`,
     `description` and `destination`. `target_status` says what is already under the name `target` in that
     folder: `new`, `identical` (nothing is written) or `conflict` (the note is saved beside it as
     `target_would_create`). Notes the move itself refuses at write time come back in `memory.blocked`. The originals stay
     where they are, and Claude Code no longer loads them. Without the yes, nothing goes into the repo.
5. Once confirmed, apply, passing the digest from the preview so a changed settings file is never overwritten:

   ```
   "${CLAUDE_PLUGIN_ROOT}/bin/anthology" setup apply --plugin-root "${CLAUDE_PLUGIN_ROOT}" --expect-sha256 <settings.sha256>
   ```

   Add `--cwd <abs repo path>` (single-quoted, as in step 1) if the user picked a repo from
   `repos_below`. Add `--move-old-notes` if the user said yes to moving the old notes (it cannot be
   combined with `--skip-approve`); add nothing if they said no. Add `--skip-approve` if the user does not want this repo
   approved: then the repo's settings are not changed either. Add
   `--remove-subagent-model` only if the user said yes to removing `CLAUDE_CODE_SUBAGENT_MODEL`. Add
   `--rules '<path>'` once per rules file (single-quoted, as `--cwd` is: the path is text from the user
   or the repo, and if it contains a quote, a backtick, a `$` or a control character, tell the user and
   do not run it) and `--agents anthology|project` only for what the user chose in
   the project rules question (neither can be combined with `--skip-approve`); add nothing if they changed
   nothing. If it reports that
   settings.json changed since the preview, run the preview again and ask again.
6. Report the result: what changed (`subagent_model.removed` says whether `CLAUDE_CODE_SUBAGENT_MODEL`
   was removed), any `warnings`, and `memory.approve_error` if present (the repo is
   still approved; say which file was refused). `memory.auto_memory` says whether the repo's
   `.claude/settings.json` was changed (`changed`) or why not (`skipped`); when it was, tell the user to
   commit it, and show its `notes` (attribution keys left as the user had them, and a user-wide `attribution`). `memory.migrated` lists the old notes copied into the repo (`repo`) and into personal memory
   (`personal`), by the names they now have. If `project_rules` is in the result, `changed` says whether
   `.claude/anthology.json` was written, and `skipped` says why a write did not happen (a key written
   before it stays, and `changed` says so); when it was written, tell the user to commit it together with
   every rules file, so worktree agents read them.
   If `memory.blocked` is not empty, list each `file` with its
   `reason`: those notes were not moved. If `memory.originals` is set, show it: the old notes were left in
   place, never deleted, and are no longer loaded. If `CLAUDE_CODE_SUBAGENT_MODEL` was
   removed, say that if session start still warns about it after the restart, it is also set somewhere
   else (often the shell profile), and `/anthology:setup` shows where. Tell the user to restart the
   session so the new permissions and the ATL hook take effect. `legacy_rtk` says what was deleted
   of the old tool's leftovers (a `warnings` entry names anything that could not be deleted).
7. Ask whether to run a malicious-code check of this repo now. Say first: "Claude Code is already open in this repo, so its hooks, env settings and MCP servers may have run. The check still reads install scripts, editor tasks and hidden code, which have not run yet. For a repo you did not write, the safest check runs before opening Claude Code in it: /anthology:check-repo <path> from a session in another folder." If yes, invoke the skill `anthology:check-repo` with `--opened '<abs repo path>'` (the same path as `--cwd`, or the current repo).
8. The helper engine (optional). It lets Anthology hand some work to a model on your own provider account. Never read, print or ask for a key value anywhere in this step: the binary checks the key file itself. If the user pastes a key into the chat anyway, say it is now in the transcript and should be rotated, and never repeat it. The sub-steps below are numbered 8.1, 8.2 and so on; "main step N" means a step of the whole setup list above.

   8.1. Preview. This writes nothing:

      ```
      "${CLAUDE_PLUGIN_ROOT}/bin/anthology" helper setup preview --cwd '<abs repo path>'
      ```

      Use the same `--cwd` as in main step 1 (single-quoted), or leave it out for the current folder. It prints one JSON object.
   8.2. If `offer` is false, say nothing about the helper, not even a skip, and stop.
   8.3. Guard check. The helper needs rule G7 of the guardrails plugin, which ships after anthology-guardrails 0.2.24. Read the installed version of `anthology-guardrails` from `claude plugin list --json` (the entry whose `id` starts with `anthology-guardrails@`, field `version`). The version can carry a `-<hash>` suffix (for example `0.2.24-36601a276176`): compare only the part before the first `-` as a dotted version (`0.2.24` here). If that is 0.2.24 or older, skip this whole step and say in one line: "The helper step is skipped: it needs a newer anthology-guardrails (rule G7); update that plugin and run /anthology:setup again." If the version cannot be read, skip the step and say that too. Say nothing more about the helper.
   8.4. Old key folder. `stray_key_files` in the preview lists key file names (names only) found in `~/.config/anthology/`, an older location; it is non-empty only when `offer` is true. If it is not empty, print these commands for the user to run themselves in their own terminal, once for the folder and then for each name, with the name single-quoted (a name is text from disk: if it contains a quote, a backtick, a `$` or a control character, say so and print no command for it):

      ```
      mkdir -p -m 700 ~/.config/anthology-helper
      mv -n ~/.config/anthology/'<name>' ~/.config/anthology-helper/'<name>'
      chmod 600 ~/.config/anthology-helper/'<name>'
      ```

      Then say: "Run /anthology:setup again after you have moved it." Never run them, and never open, print or move the file yourself. If `key_files` is empty, stop the helper step here.
   8.5. Ask whether to set up the helper; on no, stop. When you ask, say that once the helper is on for a repo, each session start there sends the key and one tiny test call to OpenCode, at most once every 30 minutes, to check that the default role's model can be reached on Console.
   8.6. Collect, one question at a time. Ask each question again at most once if the answer is unusable, then stop the helper step; never loop:
      - (Ask this first, so nothing else is asked twice if the user has to leave and come back.) The provider connections. The Console lists no connections through the binary (`anthology helper connections discover` always says so), so do not offer it as a lookup, and do not ask the user to type provider ids in the chat. The ids are the Anthology plugin option `console_provider_ids`, a comma-separated list in failover order. The preview's `connections_source` says where they come from: `kind` is `plugin_option` (with `ids`) when the option is set, or `config` when it is not. Pass no `--connection` in any case (the binary refuses it while the option is set). The user sets the option in Claude Code's plugin settings: `/plugin`, the Installed tab, Anthology, Configure options, the field "Helper: Console provider ids" (or `/plugin configure anthology@anthology`). Claude Code hands the value to Anthology only when a session starts, so after setting it the user must start a new session and run /anthology:setup again; say that plainly. Then by case:
        - `plugin_option`: show `connections_source.ids` and say they come from the plugin option. Go on.
        - `config` and the preview's `connections` lists some (typed earlier): ask whether to keep them as they are, or move them into the option. Keep: go on, and they stay unchanged. Move: tell the user to put these ids, in this order, in the option (the preview's `connections[].id`, joined with commas), then start a new session and run /anthology:setup again; stop the helper step here. Once the option is set, it replaces this list.
        - `config` and no connections: ask whether the user has Console connections or uses Go only. For Go only, skip this question. Otherwise tell the user to set the option with the ids from the provider's Console page, then start a new session and run /anthology:setup again; stop the helper step here.
      - The key file and the variable inside it. Offer the names in `key_files` (names only). If `key_files` is empty, tell the user to create the key file in their own terminal (never in the chat) and point them to `docs/helper.md`; then stop the helper step. Pass `--key-file '<name>' --key-var '<VAR>'`.
      - Whether to use Go: yes or no. Pass `--go` for yes. With Go and no Console connection, the Console roles are dropped from the defaults, so the user must give a default role: ask which Go model it should use and pass `--role 'default=go:<model>'`. Never give a Claude model a `go` role.
      - Any role changes. The preview's `roles` shows the defaults; pass `--role '<role>=<endpoint>:<model>'` once for each change.
      - What to do when a quota runs out: wait, or move to Sonnet. Pass `--quota wait` or `--quota sonnet`.

      Every value is text from the user: single-quote it, and if it contains a quote, a backtick, a `$` or a control character, tell the user and do not run it.
   8.7. Run the preview again with those arguments and `--check`. Add `--repo-on` whenever the apply will have it: that is when the first preview's `repo.approved` is true (the repo was approved in main step 4 or earlier). Then a repo-file error shows before the user confirms. Show `connections_source` (the ids and where they come from) and `connections[].check` for each connection, `roles` with their notes, `errors`, `diffs` as diffs and every line of `says`. Say that `.claude/anthology.json` is a committed file, so the `helper` switch reaches everyone who uses the repo. Print `disclaimer` verbatim.
      If `errors` is not empty, show them and do not apply. For a wrong answer (a role value), ask that question again once, then run this preview again once. For a key-file error (missing file, wrong mode, a link) or a repo-file error, tell the user to fix it outside the chat and run `/anthology:setup` again, then stop the helper step. Never loop.
   8.8. Ask for one confirmation: apply these changes. After it, run apply with the same collected arguments (not `--check`), adding `--repo-on` exactly when the preview's `repo.approved` is true:

      ```
      "${CLAUDE_PLUGIN_ROOT}/bin/anthology" helper setup apply --cwd '<abs repo path>' --key-file '<name>' --key-var '<VAR>'
      ```

      The connections come from the plugin option, so apply takes no `--connection`. Add `--go`, `--role`, `--quota` and `--repo-on` as chosen. Show `ok`, `config` and `repo_switch` from the result, not `says`. `/anthology:setup remove` deletes the helper's data folder.

## Remove (`/anthology:setup remove`)

1. Preview the removal. This writes nothing:

   ```
   "${CLAUDE_PLUGIN_ROOT}/bin/anthology" setup remove --preview --plugin-root "${CLAUDE_PLUGIN_ROOT}"
   ```

   If it reports an error (for example settings.json is not valid JSON), show the message and stop.
2. Show every change it would make:
   - `settings.diff` as a diff: the settings.json entries Anthology added come out, and
     `worktree.baseRef` goes back to its previous value, as does `env.CLAUDE_CODE_SUBAGENT_MODEL` if setup
     removed it (unless the user has set it again since). Rules the user added themselves are never touched.
     `crossSessionInbound`, `model` and `advisorModel` come out only while each still reads the value setup
     wrote (`"accept"`, `"sonnet"`, `"opus"`); a value the user set or changed since stays.
     Values outside `permissions.allow`, `permissions.deny`, `worktree.baseRef`, `crossSessionInbound`, `model` and `advisorModel` show as `"<redacted>"`;
     those six are shown as they are, including your own rules.
   - `atl.dir`: the downloaded ATL folder that would be deleted (or why it is left in place).
   - `atl_history.dir`: ATL's local history (the command lines it saw, its recall store and tee spool),
     which would be deleted (`status` says `delete`, `nothing to delete` or why it is left in place).
   - `helper_data.dir`: the helper engine's own data folder. Your key file lives
     elsewhere (`~/.config/anthology-helper/`) and is never touched. The folder would be deleted (same `status` values). If nothing is there to delete, say nothing about it.
   - `legacy_rtk.dir` and `legacy_rtk_history.dir`: the same two for the old tool that earlier
     releases installed, which would be deleted as well (same `status` values).
   - `state.path`: Anthology's `state.json`, which would be deleted.
   - `memory.repo_settings`: each repo whose `.claude/settings.json` setup edited. Show its `path` and `diff`
     (the `autoMemoryEnabled` and `attribution` lines setup added come out, or go back to the value they had;
     the file is deleted only if setup created it and nothing else is in it). Claude Code's auto memory and
     its commit and PR attribution run again there. These
     files are committed, so tell the user to review and commit the change. A `note`
     says why a file is left alone (a `left in place` one is also in `warnings`).
   - `.claude/anthology.json` and the rules files are never touched: remove does not undo `--rules` or
     `--agents`. The file stays committed and goes inert once the repo is no longer approved.
   - Memory notes, `.gitattributes` and the personal-memory folder are never deleted. `memory.this_repo_approved`
     and `memory.unapprove_all` list the repo approvals that the optional flags would drop.
3. Ask the user to confirm (yes/no) before anything is removed. If there are approvals listed, in the same
   question ask whether to also drop them, recommending **no**: keeping them means memory keeps working
   if Anthology is reinstalled.
4. After the confirmation, run it, adding `--unapprove` (this repo) or `--unapprove-all` only if the user said yes:

   ```
   "${CLAUDE_PLUGIN_ROOT}/bin/anthology" setup remove --plugin-root "${CLAUDE_PLUGIN_ROOT}"
   ```

5. Report the result and any `warnings`. If it says settings.json is not valid JSON, show the message:
   nothing was changed, and the user can fix the file and run remove again.
