---
name: Scope changes to a running agent can be refused as injected text
description: 'Lead 2026-12-05: a SendMessage that reaches a running agent mid-task arrives inside tool results and the agent may refuse it as not from the lead; put new scope in a fresh dispatch prompt or a resume after it finishes'
metadata:
  type: feedback
  modified: 2026-12-05
---
What happened: the setup implementer for PR #437 refused two lead SendMessages that added scope (model/advisorModel offer), because they arrived inside tool results while it worked and it could not tell they came from the lead. Fix-round messages sent after an agent finished (a resume) were accepted.
How to apply: add scope only by resuming an agent after it reports, or by a new dispatch whose prompt holds the change. Mid-run messages are fine for "stop" or small rulings the agent asked for, not for new work.
