# Doctor

`anthology doctor` is the read-only environment check behind `/anthology:setup` and session start. It reports, it does not change anything: one `name / ok / detail` line per check, or a JSON object with `--json`. A check's `ok` is `true`, `false` or `null` (`n/a` when doctor cannot tell yet). The exit code is 0 when the platform is supported and 2 otherwise. Run it with `$CLAUDE_PLUGIN_ROOT` set when you want the checks that need the plugin folder; without it those checks say so instead of looking next to the working folder.

## The checks

Doctor runs the checks in a fixed order. The first ones are the machine checks: `anthology_binary` (the wrapper the guardrails use is installed and matches `anthology.lock`), `node`, `docker`, `browseros`, `atl`, `platform_supported`. Then come `plugin_read_rule`, `browseros_tools`, `plugin_data`, `path_wrappers`, `agent_memory_path`, `subagent_model` and `atl_savings`. Setup shows the same list before it changes anything; see [Setup](setup.md#what-anthologysetup-does). Three more checks were added for the permissions and doctor work:

### Guardrails version (`guardrails_version`)

Doctor reads `anthology.lock` from the guardrails folder that actually loads, and compares the pinned `anthology` wrapper version with the version folders under `<anthology home>/bin`. If an older wrapper is the only one installed, the check fails and names both the pinned and the installed version. It also compares the guardrails plugin's own version in Claude Code's `installed_plugins.json` with the manifest in that install folder, so a stale plugin record is named as well. Each version is read from data; doctor has no version of its own. A missing lock, a missing plugin folder or an unknown home is reported as it is, never guessed.

### Repo approval (`repo_approval`)

Doctor checks whether the working folder's repo is approved for Anthology memory. Outside a git repo the check is `n/a`. In an unapproved repo it fails and prints a one-step path:

```
anthology setup approve --cwd <path>
```

That command calls Anthology's existing generic repo-approval mechanism and nothing else (see [One-step repo approval](setup.md#one-step-repo-approval)). Doctor does not implement a memory command and never approves a repo on its own. Once the repo is approved the check reports `ok` and stops printing the command.

### CI runner tool preflight (`ci_runners`)

Doctor does not have a list of CI tools. A project opts in by putting one in its own `.claude/anthology.json`:

```json
{
  "ci_tools": ["<tool-one>", "<tool-two>"]
}
```

With no list, an empty list or an unreadable file, the check is `n/a`. With a list, doctor looks up each name on `PATH` with the same `which` it uses for `node` and `docker`, then reports the names that are missing. It fails when any tool is missing or when an entry is not a plain tool name; it never invents a tool name, never runs the tools and never connects to a runner. The list is read from the git root of the working folder, so a session started in a subfolder reads the same file. See [Dedicated CI runners](ci-runners.md#ci-runner-tool-preflight).

## CI runner mode

`anthology doctor --ci-runners` runs only the CI runner tool preflight. With `--json` it prints the same report shape as a full run, but with just the one check. The exit code is 1 when a required tool is missing or a name is invalid, and 0 otherwise; an empty or absent tool list is not a failure. This makes it useful as a local preflight before pushing a change to CI, and as a step in a build that wants to fail early with the names of the tools to install. The tools themselves stay in the project's `.claude/anthology.json`: adding a tool there needs no change to Anthology.
