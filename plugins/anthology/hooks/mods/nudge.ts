// Parallel work reminder (phase 2 safety plan, task 3; session audit 2, task I2). During a long
// build the lead tends to run one task at a time when more could start. Two parts, both below.
//
// 1. `nudgeReport`: when an agent reports, one reminder goes below the report, in the main session
//    only. With a live SDD ledger (`.superpowers/sdd/<folder>/progress.md`) whose plan has tasks not
//    started, at most two other agents running and at least one task that could start now, it counts
//    the tasks. Without a usable ledger (leads kept theirs in a temp folder or a gitignored plan, and
//    the reminder never fired) it asks after the third report of the session when at most two other
//    agents run: the mod cannot know the plan, so the reminder says "if any task has its inputs".
//    A ledger that rules it out stays quiet (a `Serial:` line, or every task has an agent).
// 2. `nudgePrompt`: when the owner asks for more parallel work ("use more agents", "only two
//    agents?", "work in parallel"), the prompt enters as typed with one reminder beside it for the
//    model, no ledger needed. Asked five times in one project, each answered with 5 to 10 agents
//    within two minutes, so the work was startable earlier.
//
// Both read files and `$.agent.list()` only: no model call, no spawned process. Each is one part of
// a shared hook (`agent.report`, `prompt.submit`) that index.ts registers, so this file exports
// functions and registers nothing.
//
// A repo with no `.superpowers/sdd` folder costs one `$.fs.exists`. The ledger reminder shows at most
// once every 20 minutes and not again for the same number of tasks left on the same ledger (the last
// one is kept in `$.state`, key `nudge`); the ledger-less one at most once every 20 minutes. The
// report count and the reminders shown are the `reports` key: a session gets at most three report
// reminders in all (the owner's own ask is not counted). A ledger line that starts `Serial:` ends
// the ledger reminder.
//
// Off: ANTHOLOGY_NUDGE=0 turns this off, ANTHOLOGY_MODS=0 turns every anthology mod off. It fails
// open: index.ts runs each part in `isolated`, so an error leaves the report or the prompt as it was.
import type { AgentReportInput, AgentReportResult, EngineInterface, PromptSubmitInput } from 'claude-code'
import { isEmbeddedHost } from './delegation.ts'
import { modsOff } from './util.ts'

const last = { plugin: 'anthology', key: 'nudge' } as const
const reports = { plugin: 'anthology', key: 'reports' } as const

/** A ledger that did not change in this long is an old build's. */
const LIVE_MS = 6 * 3_600_000
/** The same ledger is not reminded again within this long; nor is the ledger-less reminder. */
const REPEAT_MS = 20 * 60_000
/** The most other agents running for the reminder to show: with more, the lead is already parallel. */
const MAX_ACTIVE = 2
/** The reports a session has had before the ledger-less reminder shows: one task alone is not a build. */
const MIN_REPORTS = 3
/** The most folders of `.superpowers/sdd` looked at, newest name first. */
const MAX_FOLDERS = 100
/** The most report reminders (ledger or ledger-less) one session gets; the owner's own ask is never capped. */
const MAX_FIRINGS = 3
/** The `ledger` of the last reminder when it was not about a ledger. */
const NO_LEDGER = ''

const LEDGER_HEAD = /^# SDD ledger \S plan: (\S+)/
const SERIAL = /^Serial:/m
const TASK_HEADING = /^### Task ([A-Za-z0-9.-]+):/gm
const TASK_DONE = /Task ([A-Za-z0-9.-]+): complete/g
/** The agent statuses that hold a slot: started, or about to be, or waiting on something. */
const BUSY: ReadonlySet<string> = new Set(['pending', 'running', 'waiting'])

/** An owner's ask that names agents: "more agents", "only two agents", "parallel agents". */
const ASKS_AGENTS: readonly RegExp[] = [
  /\b(?:more|multiple|several|many|extra)\s+(?:parallel\s+)?(?:agents|subagents|workers)\b/i,
  /\bonly\s+(?:one|two|three|four|five|six|\d+)\s+(?:agents?|subagents?)\b/i,
  /\bparallel\s+(?:agents|subagents|workers)\b/i,
]
/** An ask that names only parallelism ("in parallel"): it counts while agents run, so "run the tests in parallel" is left alone. */
const ASKS_PARALLEL: readonly RegExp[] = [/\b(?:in|and)\s+parallel\b/i, /\bparalleli[sz]e\b/i]
/** The origins of a prompt the owner wrote. A scheduled, peer, plugin or notification prompt never asks. */
const OWNER_ORIGINS: ReadonlySet<string> = new Set(['composer', 'bridge', 'sdk', 'channel', 'slack-ping', 'unclassified'])

/** The newest `<sdd>/<folder>/progress.md` by change time, or undefined when there is none. */
export async function newestLedger($: EngineInterface, sdd: string): Promise<{ path: string; mtimeMs: number } | undefined> {
  const names = (await $.fs.list(sdd))
    .filter(f => f.kind === 'dir' && !/\p{Cc}/u.test(f.name))
    .map(f => f.name)
    .sort()
    .reverse()
    .slice(0, MAX_FOLDERS)
  let newest: { path: string; mtimeMs: number } | undefined
  for (const name of names) {
    const path = `${sdd}/${name}/progress.md`
    const stat = await $.fs.stat(path).catch(() => undefined)
    if (stat?.kind === 'file' && (newest === undefined || stat.mtimeMs > newest.mtimeMs)) {
      newest = { path, mtimeMs: stat.mtimeMs }
    }
  }
  return newest
}

async function isOff($: EngineInterface): Promise<boolean> {
  return (await modsOff($)) || (await $.env.get('ANTHOLOGY_NUDGE')) === '0' || (await isEmbeddedHost($))
}

/** The agents that hold a slot, not counting `except` (the one that is reporting). */
async function busyAgents($: EngineInterface, except?: string): Promise<number> {
  return (await $.agent.list()).filter(a => a.id !== except && BUSY.has(a.status)).length
}

/**
 * The reminder the SDD ledger gives. `undefined`: there is no usable ledger (no folder, a stale one,
 * no plan line, no plan file), so the ledger-less reminder may answer. `{}`: a ledger that rules it
 * out (`Serial:`, nothing left to start, too many agents running, or already reminded). `{ line }`:
 * the reminder.
 */
async function ledgerReminder(
  $: EngineInterface,
  e: AgentReportInput,
  root: string,
): Promise<{ line?: string } | undefined> {
  const sdd = `${root}/.superpowers/sdd`
  if (!(await $.fs.exists(sdd))) return undefined

  const now = await $.clock.now()
  const ledger = await newestLedger($, sdd)
  if (ledger === undefined || now - ledger.mtimeMs > LIVE_MS) return undefined

  const text = await $.fs.read(ledger.path)
  const plan = LEDGER_HEAD.exec(text)?.[1]
  if (plan === undefined) return undefined
  if (SERIAL.test(text)) return {}
  const planPath = plan.startsWith('/') ? plan : `${root}/${plan}`
  if (!(await $.fs.exists(planPath))) return undefined

  const total = [...(await $.fs.read(planPath)).matchAll(TASK_HEADING)].length
  const done = new Set([...text.matchAll(TASK_DONE)].map(m => m[1])).size
  const pending = total - done
  const active = await busyAgents($, e.agentId)
  const startable = pending - active
  if (active > MAX_ACTIVE || startable < 1) return {}

  const { value: before, version } = await $.state.get(last)
  if (before?.ledger === ledger.path && (before.pending === pending || now - before.at < REPEAT_MS)) return {}
  // Compare and set: of two reports that arrive together, one shows the reminder.
  const set = await $.state.set(last, { ledger: ledger.path, pending, at: now }, { ifVersion: version })
  if (!set.isSet) return {}

  const name = (plan.split('/').pop() ?? plan).replace(/\p{Cc}/gu, '?').slice(0, 80)
  return {
    line:
      `Anthology reminder: ${active} agent(s) running, ${startable} task(s) of ${name} not started. ` +
      `Start each task whose inputs are published now, one agent per task (large-builds, Start early). ` +
      `If the rest must wait, add a line "Serial: <reason>" to ${ledger.path.slice(root.length + 1)}; this reminder then stops.`,
  }
}

/** The reminder for a session with no usable ledger, or undefined: too few reports, a busy session or too soon. */
async function idleReminder($: EngineInterface, e: AgentReportInput, count: number): Promise<string | undefined> {
  if (count < MIN_REPORTS) return undefined
  const active = await busyAgents($, e.agentId)
  if (active > MAX_ACTIVE) return undefined
  const now = await $.clock.now()
  const { value: before, version } = await $.state.get(last)
  if (before?.ledger === NO_LEDGER && now - before.at < REPEAT_MS) return undefined
  const set = await $.state.set(last, { ledger: NO_LEDGER, pending: 0, at: now }, { ifVersion: version })
  if (!set.isSet) return undefined
  return (
    `Anthology reminder: ${active} agent(s) running. If any task already has its inputs, start one agent per task ` +
    `now (large-builds, Start early). If none can start, name what each one waits on in your next report.`
  )
}

/** Counts this report; returns the session's main-session reports so far (this one included) and the reminders shown. */
async function countReport($: EngineInterface): Promise<{ n: number; fired: number }> {
  const { value, version } = await $.state.get(reports)
  const n = (value?.n ?? 0) + 1
  const fired = value?.fired ?? 0
  await $.state.set(reports, { n, fired }, { ifVersion: version })
  return { n, fired }
}

/**
 * This feature's part of the one `agent.report` hook (index.ts registers the event once, calls
 * `next` once and hands `r`, what it resolved to, to each feature). Returns `r` as it is, or `r`
 * with the reminder appended. It may throw: index.ts then keeps `r`.
 */
export async function nudgeReport($: EngineInterface, e: AgentReportInput, r: AgentReportResult): Promise<AgentReportResult> {
  if (r.consumed !== undefined || e.parentAgentId !== undefined) return r
  if (await isOff($)) return r

  const { n, fired } = await countReport($)
  if (fired >= MAX_FIRINGS) return r
  const root = (await $.session.root()).replace(/\/+$/, '')
  const ledgered = await ledgerReminder($, e, root)
  const line = ledgered === undefined ? await idleReminder($, e, n) : ledgered.line
  if (line === undefined) return r
  await $.state.set(reports, { n, fired: fired + 1 })
  return { ...r, text: `${r.text}\n\n${line}` }
}

/**
 * This feature's part of the one `prompt.submit` hook: the reminder to attach as context to a prompt
 * in which the owner asks for more parallel work, or undefined. It may throw: index.ts then lets the
 * prompt go on as typed.
 */
export async function nudgePrompt($: EngineInterface, e: PromptSubmitInput): Promise<string | undefined> {
  if (!OWNER_ORIGINS.has(e.origin.kind)) return undefined
  const asksAgents = ASKS_AGENTS.some(re => re.test(e.text))
  if (!asksAgents && !ASKS_PARALLEL.some(re => re.test(e.text))) return undefined
  if (await isOff($)) return undefined
  const active = await busyAgents($)
  if (!asksAgents && active < 1) return undefined
  return (
    `Anthology reminder: the owner asked for more parallel work, with ${active} agent(s) running. Before you reply, ` +
    `list every task whose inputs exist and start one agent for each now (large-builds, Start early); say ` +
    `which must wait and why.`
  )
}
