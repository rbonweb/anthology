# Track work on GitHub: labels, templates and workflows

`anthology board github` puts the Anthology board into your own GitHub repo, so one GitHub view answers "what is waiting on me". It adds a set of labels, a pull request template and issue templates, and, only if you ask, a few small workflows. It changes nothing until you run `apply`, and it never writes on your current branch.

The board skill (see [The board skill](board.md)) tells the lead how to use the cards. This page is about installing the labels and files that GitHub Issues and pull requests need.

## Preview, then apply

Run `preview` first. It prints one JSON object and changes nothing: no label, no file, no branch.

```text
anthology board github preview [--cwd DIR] [--repo OWNER/REPO] [--workflow NAME]... [--no-templates]
```

It reports:

- the repo it found (from `gh repo view`, or the one you gave with `--repo`);
- the labels it would create, and the labels that already exist by name and are kept as they are;
- the files it would add to the repo, the files that are already there and identical, and the files it would skip because they exist and differ;
- `blockers`: what would make `apply` refuse (see below).

When you are happy with the preview, run the same command with `apply`:

```text
anthology board github apply [--cwd DIR] [--repo OWNER/REPO] [--workflow NAME]... [--no-templates]
```

`apply`:

1. Refuses, before it changes anything, if the working tree has uncommitted changes, if HEAD is detached, if the repo has no commit yet, or if the branch `chore/anthology-board` already exists.
2. Creates the missing labels with `gh label create`. It never uses `--force` and never edits or deletes a label that exists.
3. Creates the branch `chore/anthology-board` from your current HEAD, writes the files and makes one commit. Your current branch, including the default branch, is not written to. If the commit fails (for example a hook of yours refuses it), the branch and the files are taken out again.
4. Does not push. It prints the exact `git push` and `gh pr create` commands for you to run (the `push` and `pr_create` fields of its answer), so you review the branch first.

The commit subject, and the title in the `gh pr create` command, name only the kinds of file that were written in this run:

- the labels file only: `chore: add the Anthology board label list`;
- with the templates: `chore: add the Anthology board labels and templates`;
- with workflows as well: `chore: add the Anthology board labels, templates and workflows`.

A kind with no new file is left out of the subject. For example, if the labels file is already in the repo and only the templates are added, the subject is `chore: add the Anthology board templates`.

The `gh pr create` command uses the repo's default branch as `--base`, which it asks of GitHub with `gh repo view --json defaultBranchRef`. It does not use the branch you ran `apply` on. Only if `gh` cannot say what the default branch is does it fall back to the branch the new branch was created from, and it adds a warning that says so.

A file that already exists and differs from Anthology's version is left alone and listed as skipped. A link in the way (for example `.github/ISSUE_TEMPLATE` being a symbolic link) is never followed. Running `apply` again is safe: labels that exist are kept and files that match are not rewritten.

Exit codes: 0 when it worked, 1 for a refusal. A refusal prints `{"ok": false, "errors": [...]}` and says what to fix. Without `gh`, or with `gh` not signed in, the one fix it names is `brew install gh` (on macOS) or `gh auth login`.

## What it adds

| In your repo | What it is |
|---|---|
| `.github/anthology-labels.json` | The one list of labels. Skills and workflows read it, so everyone uses the same words. |
| `.github/pull_request_template.md` | A pull request template with Summary, Deployment steps and Owner needs. |
| `.github/ISSUE_TEMPLATE/` | Issue templates for a question, a request and a bug. |
| `.github/workflows/anthology-board-<name>.yml` | One workflow for each `--workflow` you chose, with its helper scripts under `.github/anthology/scripts/`. |

`--no-templates` skips the pull request and issue templates, so a team that has its own keeps them. The labels file is always added.

### Workflows are opt-in

None is added unless you pass `--workflow NAME` (repeat the flag for more than one), because some teams already have their own:

- `labels`: reads the pull request's Deployment steps and adds `needs:server-command` when it is anything other than "None".
- `server-command`: when a pull request with `needs:server-command` merges, opens one issue "Run after merge: ..." assigned to you, with the command copied in.
- `release`: on a release, comments "Released in <tag>" on the issues and pull requests it contains and removes `release:next-batch`.
- `reminders`: on a schedule, adds a reminder comment to any `needs:owner-*` item older than 3 days. It never closes anything.

## The labels, in plain words

The names have no space, so they are easy to quote in a `gh` command. A label name only sorts and filters; GitHub does not notify anyone because of one, so an item that needs you is also assigned to you or has you as a reviewer.

Whose turn it is (your inbox):

- `needs:owner-decision`: a choice only you can make.
- `needs:owner-review`: you should look at it, a pull request or a result, before it goes on.
- `needs:server-command`: after merge, a command must run on a server or a machine. The pull request says which command, where, and how to check it.
- `needs:owner-action`: something only you can do, such as restarting Claude Code, approving a permission or pasting a key.
- `needs:restart`: merged and released, active after a Claude Code restart.

What state the work is in (one at a time per item): `state:planned`, `state:in-progress`, `state:in-review` (agent review or CI is running), `state:blocked` (the item waits on something that is not you), `state:on-hold`.

What kind of work: `bug`, `enhancement`, `documentation`, `chore`, `release`, `request` (asked for by a customer or another project) and `upstream-watch`.

Release flow: `release:next-batch` (merged, waits for the next release) and `release:needs-bin` (the change touches the shipped binary, so a new binary release comes first).

Priority: `prio:high` only. Everything else is normal.

A closed issue is Done when it was closed as completed, and Canceled when it was closed as not planned.

## Permissions

None are needed for labels: `gh` needs only to be signed in (`gh auth login`) with the access you already use for the repo. The command never uses, asks for or prints a token, and it never needs the `project` scope.

A GitHub Projects board is optional and is not part of this command. If you want one later, you do the one permission step yourself: `gh auth refresh -s project`. Labels stay the source of truth either way.

## Where the files come from

The command reads the labels, templates, workflows and scripts from the plugin's `board/github/` folder at run time, so an updated plugin brings updated files. It finds the plugin folder from `--plugin-root DIR`, else `$CLAUDE_PLUGIN_ROOT`, else the folder above the folder the binary runs from. If the folder is not there, the command stops and tells you to update the plugin.
