# Anthology Inbox (VS Code extension)

A small viewer for what needs you. Anything an agent cannot decide alone (a question with options, a to-do such as "merge this PR and run this command", or something that is stuck) is a plain Markdown file in `.anthology/inbox/` inside your project. This extension shows those files as a list in the side bar, lets you answer with a click, and writes your answer back into the same file.

It has no server, no network access and no telemetry. It does not call the `anthology` command; it only reads and writes the files.

## What you see

- An **Inbox** icon in the Activity Bar. A badge on it shows how many items are open.
- A list grouped **Open** and **Answered**. Each line reads `#12 title` and has an icon for its kind (question, task, blocker).
- Click an item to open it in a panel:
  - **Question**: one button per option, the recommended one first and marked "Recommended", an "Other" box and a Send button.
  - **Task**: the command to run (as text), a **Done** and a **Not done** button, and a note box.
  - **Blocker**: what is needed, a box for a pasted solution with Send, and the buttons **Access granted** and **Skip it**.
  - After you answer, the panel shows a clear **Answered** state.
- New items appear on their own (the folder is watched). A message tells you when a new open item arrives. Turn that off with the setting `Anthology Inbox: Notify On New Item` (`anthologyInbox.notifyOnNewItem`).
- Command Palette: **Inbox: Refresh** and **Inbox: Open folder**.
- With several folders open in one window, each folder has its own list, with the folder name shown.

## Install from a file

1. Get the `.vsix` file (built into `extensions/vscode-inbox/dist/`, see below).
2. In VS Code open the **Extensions** view.
3. Click the **...** menu at the top of that view and choose **Install from VSIX...**.
4. Pick the `.vsix` file and reload the window if asked.

## Build it yourself

You need Node.js. From this folder:

```sh
npm install
npm test            # compiles, then runs the unit tests with node's test runner
npm run package     # writes dist/anthology-inbox.vsix
```

The tests cover reading and writing items and building the panel page. They do not need VS Code.

## The file format

The folder is `.anthology/inbox/` in the git top-level of your workspace folder (the nearest folder at or above it that has a `.git`; a folder outside any repository uses itself). One file per item, named `NNNN-slug.md`.

```markdown
---
id: 12
kind: question
status: open
created: 2026-12-06T10:00:00Z
recommended: 2
seen: false
---
# Which color for the button?

The checkout button is gray today. Customers may miss it.

## Options
1. Keep gray
2. Make it green
3. Make it blue
```

Front matter keys (between the `---` lines):

| Key | Meaning |
| --- | --- |
| `id` | Whole number. If missing, the number at the start of the file name is used. |
| `kind` | `question`, `task` or `blocker`. |
| `status` | `open`, `answered` or `closed`. |
| `created` | Time as ISO text. Shown in your own time zone. |
| `recommended` | Questions only: the option number to mark as recommended. |
| `seen` | `true` or `false`. Not used by this extension. |
| `needed` | Blockers only: `access`, `fix`, `decision` or `skip`. |

Other keys are allowed and are never changed.

After the front matter: `# title`, then the plain-language text, then these sections as they apply:

- `## Options`: a numbered list, `1. text`.
- `## Command`: a fenced code block (tasks).
- `## Answer`: written when you answer.

### How an answer is written

The extension sets `status: answered` and adds this block. Nothing else in the file changes.

```markdown
## Answer
choice: 2
text: optional note, or your own answer when choice is other
done: true
answered: 2026-12-06T13:00:00.000Z
```

- Questions write `choice: N` (the option number) or `choice: other` with `text:`.
- Tasks write `done: true` or `done: false`, and `text:` if you wrote a note.
- Blockers write `choice: access-granted`, `choice: skip`, or `choice: other` with the pasted solution in `text:`.
- A `text:` value may run over several lines: the first line follows the `text:` key, and every later line is indented by two spaces (an empty line in the middle is written as two spaces). When reading, the indent is removed and the lines are joined with a line break. Because of the indent, pasted text can never become a heading or a key of its own.
- The write is atomic: a temporary file in the same folder, then a rename. If the file changed on disk after the panel read it, nothing is written. The panel reloads the file and tells you, and you answer again.
- Files with Windows line endings (CRLF) keep them.

## Safety

Item text comes from other programs, so the extension treats it as untrusted. It is always shown as plain text, never as HTML or Markdown. The panel has a strict content security policy (`default-src 'none'`, scripts and styles only with a one-time key, no remote content). Text that looks like a secret is treated like any other text; keep secrets out of items.

## Not seen on screen yet

The logic is tested. The visual look is only half tested: nobody has seen the list or the panel on screen yet. If anything looks off (spacing, colors in a dark or light theme, an icon, a label), please report it.
