---
name: 'prompt.submit origin for cron and wakeup prompts (Claude Code 2.1.332)'
description: 'A CronCreate or ScheduleWakeup firing reaches prompt.submit as origin kind scheduled-trigger; one-shot and recurring look the same'
metadata:
  type: reference
  modified: 2026-12-04
---

In the 2.1.332 binary the message origin task-notification with subkind scheduled-trigger maps to the hook origin kind scheduled-trigger (function tAe, with a wakeupSource fallback). Recurring cron, one-shot ScheduleWakeup and dynamic /loop all arrive that way, and the hook cannot tell them apart. A mod that drops such a prompt kills a one-shot chain and also hits an owner-authored scheduled prompt whose text matches. Why: PR 413 (quietcheck.ts) keys a drop on this origin plus a text match; judge any later scheduled-prompt mod against it. The binary is large: a grep -a over it takes over 100 s, so run it in the background with a timeout.
