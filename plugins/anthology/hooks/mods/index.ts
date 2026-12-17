// The anthology plugin's Claude Code mods: the one hooks module hooks.json names under
// `modules` (one entry per plugin; a second fails the whole hooks.json). Each feature is a file
// beside this one exporting a `register<Feature>(on)` for the events only it hooks.
//
// An event that two features hook is registered here, once. Claude Code throws on a second
// registration of one event, which unloads the whole module. So a shared event's hook calls `next`
// once, then hands `e` (and what `next` resolved to, where the part changes it) to each feature's
// exported part, each in its own `isolated` try/catch: one feature's failure never drops another's
// result, and the hook's `.catch` (which calls `next` again) is left for a failure of this file only.
//
// Every hook carries `.catch(($, e, next) => next(e))`, so a failing mod leaves Claude Code's own
// verdict and the shell hooks in charge. `ANTHOLOGY_MODS=0` turns them all off (util.ts).
//
// Claude Code before 2.1.330 refuses a module that hooks an event it lacks, silently and whole;
// the shell hooks in hooks.json still run there, so nothing gets looser without the mods.
// `tool.check` is the exception: it loads from 2.1.311, and `engines` (>=2.1.330) is not enforced,
// so permissions.ts checks `$.session.version()` itself and keeps Claude Code's verdict below
// 2.1.330.
//
// `tool.check` is hooked by the permissions feature alone, so it is registered in
// `registerPermissions` like any single-owner event; only `agent.report` and `prompt.submit` are
// shared (below).
// Likewise `session.append` belongs to the masking feature alone (`registerMasking`). `prompt.submit`
// is shared (quiet check and the parallel work reminder), registered below.
import type { Register } from 'claude-code'
import { afterworkReport, captureFinalText } from './afterwork.ts'
import { alertsReport, alertsSpawn, registerAlerts } from './alerts.tsx'
import { registerDelegation } from './delegation.ts'
import { GUARD_FAILED, registerDispatchCheck, spawnGuard } from './dispatchcheck.ts'
import { inboxPrompt } from './inbox.ts'
import { registerMasking } from './masking.ts'
import { nudgePrompt, nudgeReport } from './nudge.ts'
import { registerPermissions } from './permissions.ts'
import { quietCheck } from './quietcheck.ts'
import { isolated } from './util.ts'

export const register: Register = on => {
  registerPermissions(on)
  registerAlerts(on)
  registerDelegation(on)
  registerDispatchCheck(on)
  registerMasking(on)

  // Shared: the subagent guard (refuses or rewrites a start under a subagent) and the status pane
  // (adds the started agent). The guard fails closed: a start it cannot judge is refused, and the
  // hook's `.catch` refuses a subagent's start the same way; the lead's start goes on as it was.
  on('agent.spawn', async ($, e, next) => {
    const guarded = await spawnGuard($, e)
    if ('deny' in guarded) return { deny: guarded.deny }
    let started: Awaited<ReturnType<typeof next>>
    try {
      started = await next(guarded.input)
    } catch (error) {
      // Never replay a subagent's start as it was written: the guarded input is what failed.
      if (e.parentAgentId !== undefined) return { deny: GUARD_FAILED }
      throw error
    }
    await isolated(() => alertsSpawn($, guarded.input, started), undefined)
    return started
  }).catch(($, e, next) => (next.called || e.parentAgentId === undefined ? next(e) : { deny: GUARD_FAILED }))

  // Keep each subagent's final text before it reports. An agent that ends without a
  // SubagentHandback call gets only the engine's note; afterworkReport uses this to put the text in
  // the report the parent reads instead of losing it. The main session has no agentId to keep.
  on('turn.complete', async ($, e, next) => {
    await isolated(() => (e.agentId === undefined ? undefined : captureFinalText($, e.agentId, e.answer)), undefined)
    return next(e)
  }).catch(($, e, next) => next(e))

  // Shared: the after-work check and the parallel work reminder (each changes the text, in that
  // order) and the status pane (tracks the run).
  on('agent.report', async ($, e, next) => {
    const core = await next(e)
    let report = await isolated(() => afterworkReport($, e, core), core)
    report = await isolated(() => nudgeReport($, e, report), report)
    await isolated(() => alertsReport($, e), undefined)
    return report
  }).catch(($, e, next) => next(e))

  // Shared: the quiet check (drops a scheduled check prompt when nothing it watches changed) and the
  // owner-asks-for-parallel-work reminder (adds context). A dropped prompt never reaches `next`, so
  // no turn starts. Both fail open: an error in a part lets the prompt go on as it was.
  on('prompt.submit', async ($, e, next) => {
    const drop = await isolated(() => quietCheck($, e), undefined)
    if (drop !== undefined) return { drop }
    const ask = await isolated(() => nudgePrompt($, e), undefined)
    const answers = await isolated(() => inboxPrompt($, e), undefined)
    const context = [...(e.context ?? []), ...(ask === undefined ? [] : [ask]), ...(answers === undefined ? [] : [answers])]
    return next(context.length === (e.context ?? []).length ? e : { ...e, context })
  }).catch(($, e, next) => next(e))
}
