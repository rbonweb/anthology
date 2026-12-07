# The owner inbox

When several agents work at once, a question or a to-do for you can scroll away while the session moves on. The inbox keeps each one in a list until you answer it. Your answer goes back to the lead agent without you retyping it.

This page covers what the inbox is, the three kinds of item, the `anthology inbox` command, the file format (the VS Code extension reads and writes the same files), how the lead hears your answer, and what stays on your machine.

## What it is

The inbox is a folder of plain Markdown files, one per item, in your repo at `.anthology/inbox/`. There is no server and no account. You can read and edit an item in any editor or in a terminal.

Only the lead agent adds items. You, or the VS Code extension, answer them. The lead is told about each new answer once, at your next prompt.

## The three kinds

| Kind | What the lead gives | How you answer |
| --- | --- | --- |
| question | A title, plain detail, 2 to 4 options and a recommended one | Pick an option, or write your own words (Other) |
| task | A title, what to do and, often, the command to run | Done or Not done, with an optional note |
| blocker | What is stuck, what was tried and what is needed | Paste the fix, say access is granted, or say skip it |

A blocker is for the thing you could fix in a minute and the agents cannot: a red CI job nobody can explain, an access you already have, a missing credential, a refused step. It has three short paragraphs: what is stuck, what was tried, what is needed. What is needed is one of `access`, `fix`, `decision` or `skip`.

Never put a secret in an item or an answer. `add` and `answer` refuse text that looks like a key or token. Name the variable or the file instead, and say who sets it.

## The command

```text
anthology inbox add --kind question|task|blocker --title TEXT
                    [--detail TEXT | --detail-file FILE]
                    [--option TEXT]... [--recommended N]
                    [--command TEXT] [--needed access|fix|decision|skip]
anthology inbox list [--open | --answered | --all] [--json]
anthology inbox answer ID (--choice N | --other TEXT | --done | --not-done | --access-granted | --skip) [--note TEXT]
anthology inbox close ID
anthology inbox seen ID
anthology inbox hook [--start]
```

- Every command takes `--cwd DIR`. The repo is the git top folder of that folder, or of the current folder. Outside a repo the folder itself is used.
- `add` prints one JSON line, `{"id":12,"path":"..."}`. A question needs 2 to 4 options. Only a task has a command, and only a blocker has `--needed` (it defaults to `decision`). `--detail-file -` reads the detail from standard input.
- `list` shows open items by default, one per line: `#12 question: title`. Other statuses carry a tag, such as `[answered]`. `--json` prints one JSON array with every field, the answer and the file path.
- `answer` sets the item to answered and writes the Answer block. `--choice` is for a question, `--done` and `--not-done` for a task, `--access-granted` and `--skip` for a blocker, and `--other` for any kind. A second answer replaces the first. A closed item cannot be answered.
- `close` withdraws an item that no longer matters. It stays in the folder, marked closed.
- `seen` records that the lead was given the answer.
- `hook` is what the session hooks run. It prints context for the lead and always exits 0.

Exit 0 is done, 1 is an error (an unknown id, text that looks like a secret, a file that cannot be written) and 2 is a usage mistake.

## How the lead hears your answer

At session start, and at each prompt, the hook looks for answers marked `seen: false`. It adds one short line per answer, at most five and at most 600 characters each, then marks them seen, so each answer is given once:

```text
Owner answered inbox item 12 (question "Ship the fix now?"): option 2 "Wait for review" | note: after lunch
```

At session start only, it adds `Inbox: N open item(s) need the owner` when N is not 0.

The hook speaks only for a repo you approved in `/anthology:setup`, as the project rules do. A repo you cloned could carry an inbox of its own, and its text must not reach the lead as if you had written it.

The session-start part is in the `anthology` binary. The per-prompt part is a Claude Code mod, so it needs a Claude Code that runs mods (see [Claude Code mods](mods.md)); `ANTHOLOGY_MODS=0` turns it off. A broken file is skipped and never printed.

## The file format

One file per item, named `NNNN-<slug>.md`: a zero-padded number (the next free one) and the title in lowercase words joined by dashes, cut to 40 characters. Ids are never reused. Every write goes to a temp file first and is then moved into place.

```text
---
id: 12
kind: question
status: open
created: 2026-12-07T10:00:00Z
recommended: 2
seen: false
---
# Ship the fix now?
Customers cannot pay until this is out.

## Options
1. Ship now
2. Wait for review

## Answer
choice: 2
text: after lunch
answered: 2026-12-07T10:30:00Z
```

- Front matter: `id`; `kind` (`question`, `task` or `blocker`); `status` (`open`, `answered` or `closed`); `created` in UTC; `recommended` (a question's option number; left out otherwise); `seen` (`true` once the lead was given the answer); `needed` (blockers only). A `# comment` after a value is ignored.
- Body: `# title`, the detail in plain words, then the sections that apply. `## Options` is a numbered list (`1. text`). `## Command` is one fenced code block. `## Answer` comes last and is written by `answer`.
- Answer block: `choice` (an option number, `other`, `access-granted` or `skip`), `text` (Other, a note or a pasted solution), `done` (`true` or `false`, for a task) and `answered` in UTC. A `text` that runs over several lines continues on lines indented by two spaces.
- A line of text that spells a section heading (`## Answer`) is written with one space in front, so it cannot open a section.

## Privacy

The folder is local. On first use the command writes `.anthology/inbox/.gitignore` containing `*`, so nothing in it is ever committed. Nothing is sent anywhere. A file that is a link is not followed, and a file larger than 128 KiB counts as broken.
