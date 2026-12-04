// Dispatch check (session audit 2, task O). Model choice is a cost: an opus `model` passed to a
// builder, or a general-purpose agent doing a job an Anthology agent is made for, costs tokens
// and the prompt rule alone did not stop it. This `tool.call` hook on the Agent tool, in the main
// session only, makes it code and spends no model tokens:
//   1. `model` opus on an Anthology agent that is not architect, researcher or product-planner:
//      rewritten to the agent's own frontmatter model, and the result carries one line why;
//   2. `model` equal to the agent's own frontmatter model: dropped (it has no effect);
//   3. `subagent_type` general-purpose, claude or omitted, when the description or the start of
//      the prompt plainly matches an Anthology agent's job: allowed as it is, with one line naming
//      the agent for next time. Never blocked.
// The frontmatter models are read from the installed agents folder (`<plugin root>/agents`) when a
// call needs them, never from a table here; the agents a job can name are the files found there.
// A subagent's call (it carries an `agentId`) is never touched, nor an embedded host's (see
// `isEmbeddedHost`). Every hook fails open: any error lets the call through as it was.
// ANTHOLOGY_DISPATCH_CHECK=0 (or ANTHOLOGY_MODS=0) turns it off.
import type { EngineInterface, On } from 'claude-code'
import { isEmbeddedHost } from './delegation.ts'
import { modsOff } from './util.ts'

/** The agents that plan or research, the only ones that earn opus. */
const PLANNERS: ReadonlySet<string> = new Set(['architect', 'researcher', 'product-planner'])
/** The aliases an own model may be rewritten to: anything else is left as the caller wrote it. */
const REWRITE_TO: ReadonlySet<string> = new Set(['sonnet', 'haiku'])
/** The agent types that name no agent of ours: a note may suggest one. */
const GENERIC_TYPES: ReadonlySet<string> = new Set(['', 'general-purpose', 'claude'])
/** How much of a prompt is read for the job: the start says what the job is. */
const PROMPT_HEAD = 300
const AGENT_NAME = /^[a-z0-9][a-z0-9-]*$/

/**
 * Plain jobs, in order; the first agent whose pattern matches wins. Narrow on purpose: a job that
 * no pattern plainly matches gets no note. An agent is named only when its file is installed.
 */
const JOBS: readonly (readonly [agent: string, pattern: RegExp])[] = [
  ['ops', /\b(watch|wait for)\b[^.]*\b(ci|checks|release run)\b|^merge\b[^.]*\b(pr|pull request)\b/i],
  ['docs-writer', /\b(write|update|draft|document)\b[^.]*\b(readme|docs?|documentation|runbook|changelog|guide)\b/i],
  ['debugger', /\b(fix|debug|diagnose)\b[^.]*\b(bug|crash|failure|failing|error|regression|exception)\b/i],
  ['reviewer', /^review\b|\breview\b[^.]*\b(diff|branch|pr|pull request|changes|commit)s?\b/i],
  ['scout', /^(find|locate|look up|list|grep)\b/i],
  ['implementer', /^(implement|build|refactor|port|migrate)\b|\badd\b[^.]*\b(feature|endpoint|test|function|flag)s?\b/i],
]

/** What to change about one call: the input to pass on instead of the one given, a line for the result, or both. */
type Change = { input?: object; note?: string }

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
  if (given === '') return undefined
  const own = await ownModel($, `${$.plugin.root}/agents`, name)
  if (own === undefined) return undefined
  const copy = { ...e } as { [k: string]: unknown }
  if (given === own) {
    delete copy.model
    return { input: copy }
  }
  if (given.includes('opus') && !PLANNERS.has(name) && REWRITE_TO.has(own)) {
    copy.model = own
    return { input: copy, note: `Anthology: Opus is for planning and research, so anthology:${name} ran on ${own}.` }
  }
  return undefined
}

/** The note naming the Anthology agent a general-purpose job belongs to, or undefined when none plainly does. */
async function jobNote($: EngineInterface, e: object): Promise<string | undefined> {
  const texts = [field(e, 'description'), field(e, 'prompt').trim().slice(0, PROMPT_HEAD)]
  const here = await installed($, `${$.plugin.root}/agents`)
  for (const text of texts) {
    for (const [agent, pattern] of JOBS) {
      if (here.has(agent) && pattern.test(text.trim())) {
        return `Anthology: this job fits anthology:${agent}; use it next time instead of a general-purpose agent (a project agent that fits comes first).`
      }
    }
  }
  return undefined
}

/** What to change about one Agent call; undefined when nothing. Throws are the caller's to absorb. */
async function check($: EngineInterface, e: object): Promise<Change | undefined> {
  const type = field(e, 'subagent_type').trim()
  if (type.startsWith('anthology:')) return modelRule($, e, type.slice('anthology:'.length))
  if (!GENERIC_TYPES.has(type)) return undefined
  const note = await jobNote($, e)
  return note === undefined ? undefined : { note }
}

/** Whether this mod is off: its own switch, every mod's, or an embedded host (no one reads a note there). */
async function off($: EngineInterface): Promise<boolean> {
  return (await modsOff($)) || (await $.env.get('ANTHOLOGY_DISPATCH_CHECK')) === '0' || (await isEmbeddedHost($))
}

export function registerDispatchCheck(on: On): void {
  on('tool.call', { tool: 'Agent' }, async ($, e, next) => {
    if (e.agentId !== undefined) return next(e)
    let change: Change | undefined
    try {
      change = (await off($)) ? undefined : await check($, e)
    } catch {
      change = undefined
    }
    if (change === undefined) return next(e)
    const r = await next(change.input === undefined ? e : (change.input as unknown as typeof e))
    if (change.note === undefined || r.deny !== undefined) return r
    return { ...r, context: [...(r.context ?? []), change.note] }
  }).catch(($, e, next) => next(e))
}
