// Dispatch check (session audit 2, task O). Model choice is a cost: an opus `model` passed to a
// builder, or a general-purpose agent doing a job an Anthology agent is made for, costs tokens
// and the prompt rule alone did not stop it. This `tool.call` hook on the Agent tool, in the main
// session only, makes it code and spends no model tokens:
//   1. `model` opus on an Anthology agent that is not architect, researcher or product-planner:
//      rewritten to the agent's own frontmatter model, and the result carries one line why;
//   2. `model` equal to the agent's own frontmatter model: dropped (it has no effect);
//   3. `subagent_type` general-purpose, claude or omitted, when the description plainly starts
//      with an Anthology agent's job: allowed as it is, with one line naming the agent for next
//      time. Never blocked.
// `[keep model]` in the description leaves the model alone (rules 1 and 2): the owner asked for it.
// Models are compared as spelled, lower-cased: a full id that means the same as the alias is not
// seen as equal and is left as the caller wrote it (a missed saving, never a wrong rewrite).
// The frontmatter models are read from the installed agents folder (`<plugin root>/agents`) when a
// call needs them, never from a table here; the agents a job can name are the files found there.
// The checks above are for the lead's calls: a subagent's call (it carries an `agentId`) skips
// them, and so does an embedded host's (see `isEmbeddedHost`). A subagent's own dispatch has a
// guard instead (nested Haiku helpers; Claude Code ignores an `Agent(type)` allowlist inside a
// subagent, so this hook is the only enforcement): only `anthology:scout`, `anthology:ops` and the
// built-in `Explore` may start, `model` is rewritten to haiku when it is missing or is not the
// alias `haiku`, a reviewer type is refused by name (the lead runs reviews) and any other type is
// refused with the allowed list and the switch that lifts it. It is judged twice: on the Agent
// call, and on `agent.spawn` (`spawnGuard`, called by index.ts), which also sees a resume through
// SendMessage, a fork and a workflow `agent()` under a subagent. The guard holds in an embedded
// host too.
// The lead's checks fail open: any error lets the call through as it was, and there is no per-turn
// budget or throttle, so a parallel block that starts every independent helper goes out as written.
// The guard fails closed: a switch that cannot be read leaves it on, and any other error refuses
// the start.
// ANTHOLOGY_DISPATCH_CHECK=0 (or ANTHOLOGY_MODS=0) turns it all off.
import type { EngineInterface, On } from 'claude-code'
import { isEmbeddedHost } from './delegation.ts'
import { modsOff } from './util.ts'

/** The agents that plan or research, the only ones that earn opus (the lead passes it for large or open work; their own model is sonnet). */
const PLANNERS: ReadonlySet<string> = new Set(['architect', 'researcher', 'product-planner'])
/** The aliases an own model may be rewritten to: anything else is left as the caller wrote it. */
const REWRITE_TO: ReadonlySet<string> = new Set(['sonnet', 'haiku'])
/** The agent types that name no agent of ours: a note may suggest one. */
const GENERIC_TYPES: ReadonlySet<string> = new Set(['', 'general-purpose', 'claude'])
const AGENT_NAME = /^[a-z0-9][a-z0-9-]*$/
/** In a description, this keeps the model as the caller wrote it. */
const KEEP_MODEL = /\[keep model\]/i
/** A negation in the words before the verb turns the job round ("do not fix the bug"). */
const NEGATION = /\b(not|never|only|don'?t|dont)\b|n['’]t\b/i

/**
 * One plain job: the description starts with the verb (after at most two words, such as "please"),
 * and, where the verb alone is not plain, names the thing it works on. Group 1 is what came before
 * the verb, which `NEGATION` looks at.
 */
function job(verb: string, object?: string): RegExp {
  return new RegExp(`^((?:[\\w'’]+\\s+){0,2}?)(?:${verb})\\b${object === undefined ? '' : `[^.]*\\b(?:${object})\\b`}`, 'i')
}

/**
 * Plain jobs, in order; the first agent whose pattern matches the description wins. Narrow on
 * purpose: research, planning and design wording ("research a flag system", "list trade-offs",
 * "build a mental model", "merge research results", "write a marketing email") matches none, and
 * a job that no pattern plainly matches gets no note. An agent is named only when its file is
 * installed. Only the description is read, never the prompt, which can say anything.
 */
const JOBS: readonly (readonly [agent: string, pattern: RegExp])[] = [
  ['ops', job('watch|wait for', 'ci|checks|release run')],
  ['ops', job('merge', 'pr|pull request')],
  ['docs-writer', job('write|update|draft', 'readme|documentation|runbook|changelog|docs')],
  ['debugger', job('fix|debug|diagnose', 'bug|crash|failure|failing|error|regression|exception')],
  ['reviewer', job('review', 'diff|branch|pull request|pr|commit|changes')],
  ['scout', job('find|locate|grep', 'where|usages?|callers?|references?|files?|definitions?|code')],
  ['implementer', job('implement|refactor|port')],
  ['implementer', job('build', 'endpoint|feature|module|component|function|command|page')],
]

/**
 * What to change about one call: the input to pass on instead of the one given, and a line for the
 * result. `claimsRun` marks a line that says the call ran as changed, so an error result gets none.
 */
type Change = { input?: object; note?: string; claimsRun?: boolean }

function field(e: object, name: string): string {
  const v = (e as { readonly [k: string]: unknown })[name]
  return typeof v === 'string' ? v : ''
}

/** The frontmatter `model` of `agents/<name>.md`; undefined for a name or file that does not hold one. */
async function ownModel($: EngineInterface, dir: string, name: string): Promise<string | undefined> {
  if (!AGENT_NAME.test(name)) return undefined
  const text = await $.fs.read(`${dir}/${name}.md`)
  if (typeof text !== 'string') return undefined
  const block = /^---\r?\n([\s\S]*?)\r?\n---/.exec(text)?.[1]
  if (block === undefined) return undefined
  let file: string | undefined
  let model: string | undefined
  for (const line of block.split(/\r?\n/)) {
    const kv = /^([A-Za-z_-]+):\s*(.*?)\s*$/.exec(line)
    const value = kv?.[2]?.replace(/^(["'])(.*)\1$/, '$2')
    if (kv?.[1] === 'name') file = value
    if (kv?.[1] === 'model') model = value
  }
  return file === name ? model?.toLowerCase() : undefined
}

/** The names of the agents installed beside this plugin: its `agents/*.md` files. */
async function installed($: EngineInterface, dir: string): Promise<ReadonlySet<string>> {
  const names = (await $.fs.list(dir)).filter(f => f.kind === 'file' && f.name.endsWith('.md')).map(f => f.name.slice(0, -3))
  return new Set(names)
}

/** The model parameter, rewritten or dropped, for a call to `anthology:<name>`; undefined: unchanged. */
async function modelRule($: EngineInterface, e: object, name: string): Promise<Change | undefined> {
  const given = field(e, 'model').trim().toLowerCase()
  if (given === '' || KEEP_MODEL.test(field(e, 'description'))) return undefined
  const own = await ownModel($, `${$.plugin.root}/agents`, name)
  if (own === undefined) return undefined
  const copy = { ...e } as { [k: string]: unknown }
  if (given === own) {
    delete copy.model
    return { input: copy }
  }
  if (given.includes('opus') && !PLANNERS.has(name) && REWRITE_TO.has(own)) {
    copy.model = own
    return {
      input: copy,
      claimsRun: true,
      note:
        `Anthology: Opus is for large or open research, architecture and planning, so anthology:${name} ran on ${own}. ` +
        'Add [keep model] to the description if the owner asked for this model.',
    }
  }
  return undefined
}

/** The note naming the Anthology agent a general-purpose job belongs to, or undefined when none plainly does. */
async function jobNote($: EngineInterface, e: object): Promise<string | undefined> {
  const description = field(e, 'description').trim()
  const here = await installed($, `${$.plugin.root}/agents`)
  const hit = JOBS.find(([agent, pattern]) => {
    const m = here.has(agent) ? pattern.exec(description) : null
    return m !== null && !NEGATION.test(m[1] ?? '')
  })
  if (hit === undefined) return undefined
  const agent = hit[0]
  return `Anthology: this job fits anthology:${agent}; use it next time instead of a general-purpose agent (a project agent that fits comes first).`
}

/** What to change about one Agent call; undefined when nothing. Throws are the caller's to absorb. */
async function check($: EngineInterface, e: object): Promise<Change | undefined> {
  const type = field(e, 'subagent_type').trim()
  if (type.startsWith('anthology:')) return modelRule($, e, type.slice('anthology:'.length))
  if (!GENERIC_TYPES.has(type)) return undefined
  const note = await jobNote($, e)
  return note === undefined ? undefined : { note }
}

/** Whether this mod is off: its own switch or every mod's. */
async function switchedOff($: EngineInterface): Promise<boolean> {
  return (await modsOff($)) || (await $.env.get('ANTHOLOGY_DISPATCH_CHECK')) === '0'
}

/** Whether the lead's checks are off: the switches, or an embedded host (no one reads a note there). */
async function off($: EngineInterface): Promise<boolean> {
  return (await switchedOff($)) || (await isEmbeddedHost($))
}

/** The helpers a subagent may start: the Haiku lookup and test-run agents of this plugin and the built-in Explore. */
const HELPERS: ReadonlySet<string> = new Set(['anthology:scout', 'anthology:ops', 'Explore'])
const REVIEWERS: ReadonlySet<string> = new Set(['anthology:reviewer', 'anthology:ui-reviewer'])
const HELPER_LIST = 'anthology:scout, anthology:ops or Explore'
const SWITCH_NOTE = 'The lead may disable this with ANTHOLOGY_DISPATCH_CHECK=0.'
export const GUARD_FAILED = 'Anthology: the subagent guard failed, so this dispatch was refused. Do the work yourself or hand it back to the lead.'
/** A model that already is haiku: the alias, matched without case or edge spaces. A full id is rewritten to it. */
const HAIKU = /^haiku$/i

/** What the guard decides about one start of an agent under a subagent. */
type Verdict = { deny: string } | { model: 'haiku' } | undefined

/**
 * The guard for an agent a subagent starts: a reason to refuse it, `model: 'haiku'` when the model
 * must be rewritten, or undefined when it may go on as it is. The type is compared exactly as the
 * engine resolves it, so a spelling that is not a helper is refused, not repaired. A resume can
 * only be refused (the engine ignores a changed model there), so it is judged by type alone.
 */
function judge(type: string, model: string | undefined, isResume: boolean): Verdict {
  if (REVIEWERS.has(type)) {
    return { deny: `Anthology: never start a reviewer from a subagent: the lead runs reviews. A subagent may start only ${HELPER_LIST}. ${SWITCH_NOTE}` }
  }
  if (!HELPERS.has(type)) {
    return {
      deny: `Anthology: a subagent may start only ${HELPER_LIST}: Haiku helpers for lookups and test runs. Do other work yourself or hand it back to the lead. ${SWITCH_NOTE}`,
    }
  }
  if (isResume || HAIKU.test((model ?? '').trim())) return undefined
  return { model: 'haiku' }
}

/** The guard is on unless its switch reads off; a switch that cannot be read leaves it on. */
async function guardOn($: EngineInterface): Promise<boolean> {
  try {
    return !(await switchedOff($))
  } catch {
    return true
  }
}

/**
 * The part of the one `agent.spawn` hook (index.ts registers the event once) that guards a start
 * under a subagent: `agent.spawn` also sees what the Agent tool call does not (a resume through
 * SendMessage, a fork, a workflow `agent()`), each with the starter's id as `parentAgentId`. The
 * lead's own starts (no `parentAgentId`) are never touched. Returns what to answer, or the input
 * to pass on; any error refuses the start.
 */
export async function spawnGuard<T extends { parentAgentId?: string; subagentType: string; model?: string; resume?: object }>(
  $: EngineInterface,
  e: T,
): Promise<{ deny: string } | { input: T }> {
  if (e.parentAgentId === undefined) return { input: e }
  try {
    if (!(await guardOn($))) return { input: e }
    const verdict = judge(e.subagentType, e.model, e.resume !== undefined)
    if (verdict === undefined) return { input: e }
    return 'deny' in verdict ? verdict : { input: { ...e, model: verdict.model } }
  } catch {
    return { deny: GUARD_FAILED }
  }
}

export function registerDispatchCheck(on: On): void {
  on('tool.call', { tool: 'Agent' }, async ($, e, next) => {
    if (e.agentId !== undefined) {
      let verdict: Verdict
      try {
        verdict = (await guardOn($)) ? judge(field(e, 'subagent_type'), field(e, 'model'), false) : undefined
      } catch {
        return { deny: GUARD_FAILED }
      }
      if (verdict === undefined) return next(e)
      if ('deny' in verdict) return { deny: verdict.deny }
      try {
        return await next({ ...e, model: verdict.model })
      } catch {
        return { deny: GUARD_FAILED }
      }
    }
    let change: Change | undefined
    try {
      change = (await off($)) ? undefined : await check($, e)
    } catch {
      change = undefined
    }
    if (change === undefined) return next(e)
    const r = await next(change.input === undefined ? e : (change.input as unknown as typeof e))
    if (change.note === undefined || r.deny !== undefined) return r
    if (change.claimsRun === true && r.isError === true) return r
    return { ...r, context: [...(r.context ?? []), change.note] }
  }).catch(($, e, next) => (next.called || e.agentId === undefined ? next(e) : { deny: GUARD_FAILED }))
}
