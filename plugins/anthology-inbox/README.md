# anthology-inbox (SPIKE)

**This is a spike, not a release.** It tries one idea on a real Claude Code: a panel beside the chat that lists everything that needs the owner, and keeps it there until it is answered. It is not in the marketplace and no CI job validates it. Expect rough edges, and read "What is not proven" before you rely on it.

## Why

When several agents run at once, a question or a to-do the lead raises ("merge this PR and run this command", "pick option A or B") scrolls away while the session moves on. The owner misses it. This mod keeps each one in an Inbox until the owner answers.

## Try it

You need Claude Code 2.1.337 or newer. It uses versioned `$.store` reads, which older versions lack.

```
claude --plugin-dir plugins/anthology-inbox
```

Then ask the lead to post something, or type `/inbox` to open the pane. The first call of each tool may ask your permission once; the three tools are `mcp__anthology-inbox__inbox_add`, `inbox_list` and `inbox_close`.

## What the owner sees

- A pane named Inbox. Open items come first, newest on top. Answered and closed items are folded under "Answered (n)"; one press opens them.
- A status line entry, "Inbox: 3", the number of open items, and a toast when a new item arrives.
- If no surface draws the pane, a band above the prompt shows the newest open item with the same buttons, and "n more waiting" under it. The band goes away once a pane is drawn.

Three kinds of item:

| Kind | The lead gives | The owner answers with |
| --- | --- | --- |
| question | title, plain detail, 2 to 4 options, one recommended | one button per option, or their own words in the "Other" field |
| task | title, detail, the command text | Done or Not done, with an optional note |
| blocker | title, what is stuck, what was tried, what is needed (access, fix, decision or skip), since when, which work waits | pasted text, "Access granted" or "Skip it" |

Do not paste passwords or keys into an answer. Say where to find them. The lead is told the same: name the variable or file, never the value.

## What the lead gets

Three tools, registered with `$.tool.register`:

- `inbox_add`: post an item. The description tells the lead to use it for anything that needs the owner and must not be lost, to write in customer terms, give two outcomes and a recommendation.
- `inbox_list`: read open, answered and closed items, with the owner's answers.
- `inbox_close`: withdraw an open item that no longer matters. It stays in the list, marked closed.

The tools are answered at `tool.call`, ahead of the permission check, so posting never needs a click. They only touch the inbox.

When the owner answers, the next `prompt.compose` adds a short section ("Owner answered inbox item 3: option B"). The compose after that drops it. `inbox_list` always shows the answer.

## Where the data lives

`$.store`, key `inbox` (`InboxStore` in `types/index.d.ts`): the items, their answers and the next item number. It survives a reload and a new session, and sessions share it, so an item posted in one session shows in the others within about five seconds. Items are never deleted, only marked answered or closed. Writes check the store version and retry, so two sessions do not overwrite each other. A stored value this code does not know is read as empty and first copied to the key `inbox-declined`. Times are stored as UTC milliseconds; the pane shows none.

## Checks

From the repository root, in a container (the `ci/jobs/mods.sh` way):

```
claude plugin validate --strict plugins/anthology-inbox
claude plugin test plugins/anthology-inbox
```

`tsc -p plugins/anthology-inbox` needs Claude Code's declarations laid in `.claude-plugin/types/` first (the engine does it on load; `scripts/mods-types.mjs` does it from a binary). That folder is git-ignored.

## What is not proven

- **Whether the VS Code extension draws the pane, and where.** Claude Code's declarations say `Pane` and the band above the prompt are drawn on every attached surface, and VS Code is a listed surface with `Input` and `Button`. Nobody has run this mod in the extension yet. The mod opens the pane at start and on `/inbox`, and falls back to the band when `$.ui.open` says the pane is not placed. Which one shows up is decided at run time.
- **How often `prompt.compose` runs.** In an earlier measurement it ran once for a main session and once for each subagent. If it does not run each turn, an answer reaches the lead only at the next compose, not the next turn, and a subagent's compose can take it first. `inbox_list` is the sure way to read an answer. If this matters, move the delivery to `prompt.submit`.
- Typing in the Input fields and pressing buttons are tested with Claude Code's test kit, not on a screen. A half-typed answer is kept in memory only and is lost on a reload.
- Older Claude Code (before 2.1.337) fails: no versioned store.
