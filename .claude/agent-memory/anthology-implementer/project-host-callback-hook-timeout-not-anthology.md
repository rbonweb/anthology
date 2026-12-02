---
name: 'Hook did not respond (host client may be unreachable) is the SDK host callback, not Anthology'
description: 'Where that 600 s file-tool timeout comes from, why mods cannot cause it, and the test that pins the subagent path'
metadata:
  type: project
  modified: 2026-12-02
---

The tool result "PreToolUse hook did not respond before its timeout (host client may be unreachable)" is raised by Claude Code for an SDK host callback hook: the host (the VS Code extension) registers PreToolUse hooks of type callback, Claude Code sends a hook_callback control request over stdio and waits up to the hook timeout (600 s seen), then fails the call (telemetry tengu_sdk_hook_callback_timeout; the follow-up sentence about folders the host allowed is the outside_hosts_folders case). Found in 2.1.333 by grep -a -b on the native binary for the message text, then dd around the offset.
Anthology cannot cause it: its command hooks have a 60 s timeout and the mods are function hooks in a worker with a 10 s own-time budget; a mod tool.call hook that calls next(e) only waits on what runs beneath it (classic PreToolUse, the permission prompt, the tool), the same as with no mod. The delegation tool.call subagent path makes no $ call before next(e) (only a text scan for the mask marker); plugins/anthology/tests/mods/delegation.test.ts "a subagent file call asks nothing of the session before it runs" pins that, and moving the agentId check after delegationOff turns it red.
Why: the rakazo 2026-11-29 freeze (46 Edit, Write and Read calls of 9 agents, 600 s each, while the lead's AskUserQuestion was open) looked like an Anthology hook; Read is not even hooked by the mods. The fix is a lead rule (no question dialog while agents run) and an upstream report.
