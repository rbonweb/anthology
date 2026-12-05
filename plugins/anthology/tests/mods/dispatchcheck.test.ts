// dispatchcheck.ts (session audit 2, task O): a `tool.call` hook on the Agent tool in the main session
// that costs no model tokens. An opus `model` on an agent that is not a planner is rewritten to the
// agent's own model; a `model` equal to the agent's own is dropped; a general-purpose dispatch for a
// job an Anthology agent does gets a one-line note and is never blocked. A subagent's own dispatch
// is guarded instead, on the Agent call and again on `agent.spawn` (which also sees a resume, a fork
// and a workflow agent): only scout, ops and Explore, always on haiku. The test's own hooks sit
// beneath the plugin and stand for Claude Code: `tool.call` is the Agent tool and `agent.spawn` the
// start of an agent (each records the input it was given), `fs.list` and `fs.read` are the installed
// agents folder, `env.get` the environment.
import type { On } from 'claude-code'
import { type Engine, expect, test } from 'claude-code/testing'

/** The agents folder as installed: name to its frontmatter `model`. */
const AGENTS: { readonly [name: string]: string } = {
  architect: 'sonnet',
  researcher: 'sonnet',
  'product-planner': 'sonnet',
  implementer: 'sonnet',
  debugger: 'sonnet',
  reviewer: 'sonnet',
  scout: 'haiku',
  'docs-writer': 'haiku',
}

const DESCRIPTIONS: { readonly [name: string]: string } = {
  implementer: 'Use when there is a clear plan or spec to build.',
  debugger: 'Use when a reproducible bug needs a root cause and a fix.',
  scout: 'Use when you need fast, mechanical lookups: find code, run tests and report.',
  'docs-writer': 'Use when documentation must be written or updated.',
  reviewer: 'Use when a diff, branch or release needs a review.',
}

type World = {
  env?: { readonly [name: string]: string }
  /** the agents folder: name to frontmatter model; unset, `AGENTS` */
  agents?: { readonly [name: string]: string }
  /** events whose hook beneath the plugin throws, to see the mod fail open */
  fails?: readonly ('env.get' | 'fs.list' | 'fs.read')[]
  /** the text every agent file holds instead of a frontmatter block */
  rawFile?: string
  /** the Agent tool answers `{ deny }` beneath the plugin (another plugin's refusal) */
  denied?: boolean
  /** the reminders the Agent tool attaches to its own result */
  context?: readonly string[]
  /** the Agent tool answers with an error result */
  isError?: boolean
  /** the Agent tool and the spawn throw beneath the plugin */
  throws?: boolean
}

type Seen = {
  /** the input each Agent call reached the tool with */
  inputs: { readonly [key: string]: unknown }[]
  /** the input each agent.spawn reached the engine with */
  spawns: { readonly [key: string]: unknown }[]
  /** the agent files read */
  reads: string[]
  lists: number
}

const boom = (): never => {
  throw new Error('boom')
}

function frontmatter(name: string, model: string): string {
  const description = DESCRIPTIONS[name] ?? 'Use for a job.'
  return `---\nname: ${name}\ndescription: "${description}"\nmodel: ${model}\ntools: Read, Bash\n---\n\nBody.\n`
}

/** Stands for Claude Code beneath the plugin. Returns what the tool and the file reads were asked. */
function engine(on: On, world: World = {}): Seen {
  const seen: Seen = { inputs: [], spawns: [], reads: [], lists: 0 }
  const agents = world.agents ?? AGENTS
  const fails = new Set<string>(world.fails)
  on('env.get', fails.has('env.get') ? boom : (_$, e) => ({ value: world.env?.[e.name] }))
  on(
    'fs.list',
    fails.has('fs.list')
      ? boom
      : (_$, e) => {
          if (!e.path.endsWith('/agents')) throw new Error(`ENOENT: ${e.path}`)
          seen.lists += 1
          return {
            value: Object.keys(agents).map(name => ({ name: `${name}.md`, kind: 'file' as const, size: 100, mtimeMs: 0, isLink: false })),
          }
        },
  )
  on(
    'fs.read',
    fails.has('fs.read')
      ? boom
      : (_$, e) => {
          const hit = /\/agents\/([^/]+)\.md$/.exec(e.path)
          const name = hit?.[1]
          const model = name === undefined ? undefined : agents[name]
          if (name === undefined || model === undefined) throw new Error(`ENOENT: ${e.path}`)
          seen.reads.push(name)
          return { value: world.rawFile ?? frontmatter(name, model) }
        },
  )
  on('agent.spawn', (_$, e) => {
    seen.spawns.push({ ...e })
    if (world.throws) throw new Error('boom')
    if (world.denied) return { deny: 'blocked beneath' }
    return { model: e.model ?? 'inherited', agentId: 'n1' }
  })
  on('tool.call', (_$, e) => {
    seen.inputs.push({ ...e })
    if (world.throws) throw new Error('boom')
    if (world.denied) return { deny: 'blocked beneath' }
    if (world.isError) return { result: 'no such agent', isError: true as const }
    return world.context === undefined ? { result: 'launched' } : { result: 'launched', context: world.context }
  })
  return seen
}

type Dispatch = {
  subagent_type?: string
  model?: string
  description?: string
  prompt?: string
  agentId?: string
  /** other Agent fields the call carries, which a rewrite must keep */
  extra?: object
}

function dispatch($: Engine, d: Dispatch) {
  const { agentId, extra, ...rest } = d
  return $.tool.call({
    tool: 'Agent',
    description: 'Do the thing',
    prompt: 'Please do the thing.',
    ...rest,
    ...extra,
    ...(agentId === undefined ? {} : { agentId }),
  })
}

const OPUS_NOTE = 'Opus is for large or open research, architecture and planning'

test('opus on a builder is rewritten to its own model and the result says why', async ($, on) => {
  const seen = engine(on)
  const r = await dispatch($, { subagent_type: 'anthology:implementer', model: 'opus' })
  expect(seen.inputs).toHaveLength(1)
  expect(seen.inputs[0]?.model).toBe('sonnet')
  expect(r.deny).toBeUndefined()
  expect(r.context).toHaveLength(1)
  expect(r.context?.[0]).toContain(OPUS_NOTE)
  expect(r.context?.[0]).toContain('sonnet')
})

const OTHER_FIELDS = { run_in_background: true, isolation: 'worktree', name: 'builder' }

test('a rewrite keeps every other field of the call', async ($, on) => {
  const seen = engine(on)
  await dispatch($, { subagent_type: 'anthology:implementer', model: 'opus', extra: OTHER_FIELDS })
  expect(seen.inputs[0]).toMatchObject({ ...OTHER_FIELDS, model: 'sonnet', subagent_type: 'anthology:implementer', prompt: 'Please do the thing.' })
})

test('a drop keeps every other field of the call', async ($, on) => {
  const seen = engine(on)
  await dispatch($, { subagent_type: 'anthology:implementer', model: 'sonnet', extra: OTHER_FIELDS })
  expect(seen.inputs[0]).toMatchObject({ ...OTHER_FIELDS, subagent_type: 'anthology:implementer', prompt: 'Please do the thing.' })
  expect('model' in (seen.inputs[0] ?? {})).toBe(false)
})

test('[keep model] in the description leaves opus on a builder alone', async ($, on) => {
  const seen = engine(on)
  const r = await dispatch($, { subagent_type: 'anthology:implementer', model: 'opus', description: 'Port the parser [keep model]' })
  expect(seen.inputs[0]?.model).toBe('opus')
  expect(r.context).toBeUndefined()
})

test('[keep model] also keeps a model equal to the agent own, whatever its case', async ($, on) => {
  const seen = engine(on)
  await dispatch($, { subagent_type: 'anthology:implementer', model: 'sonnet', description: 'Port the parser [Keep Model]' })
  expect(seen.inputs[0]?.model).toBe('sonnet')
})

test('the rewrite note names the marker that keeps a model', async ($, on) => {
  engine(on)
  const r = await dispatch($, { subagent_type: 'anthology:implementer', model: 'opus' })
  expect(r.context?.[0]).toContain('[keep model]')
  expect(r.context?.[0]).toContain('if the owner asked for this model')
})

test('a rewrite that ended in an error says nothing about what ran', async ($, on) => {
  const seen = engine(on, { isError: true })
  const r = await dispatch($, { subagent_type: 'anthology:implementer', model: 'opus' })
  expect(seen.inputs[0]?.model).toBe('sonnet')
  expect(r.isError).toBe(true)
  expect(r.context).toBeUndefined()
})

test('opus on a haiku agent is rewritten to haiku', async ($, on) => {
  const seen = engine(on)
  await dispatch($, { subagent_type: 'anthology:docs-writer', model: 'opus' })
  expect(seen.inputs[0]?.model).toBe('haiku')
})

test('a full opus id counts as opus', async ($, on) => {
  const seen = engine(on)
  await dispatch($, { subagent_type: 'anthology:debugger', model: 'claude-opus-4-7' })
  expect(seen.inputs[0]?.model).toBe('sonnet')
})

for (const name of ['architect', 'researcher', 'product-planner']) {
  test(`opus on the ${name} passes through as written, with no note: the lead passes it for large or open work`, async ($, on) => {
    const seen = engine(on)
    const r = await dispatch($, { subagent_type: `anthology:${name}`, model: 'opus' })
    expect(seen.inputs[0]?.model).toBe('opus')
    expect(r.context).toBeUndefined()
  })
}

test('a model equal to the agent own model is dropped with no note', async ($, on) => {
  const seen = engine(on)
  const r = await dispatch($, { subagent_type: 'anthology:implementer', model: 'sonnet' })
  expect(seen.inputs).toHaveLength(1)
  expect('model' in (seen.inputs[0] ?? {})).toBe(false)
  expect(seen.inputs[0]?.prompt).toBe('Please do the thing.')
  expect(r.context).toBeUndefined()
})

test('an opus model equal to a reviewer that still runs opus is dropped, not called a rewrite', async ($, on) => {
  const seen = engine(on, { agents: { ...AGENTS, reviewer: 'opus' } })
  const r = await dispatch($, { subagent_type: 'anthology:reviewer', model: 'opus' })
  expect('model' in (seen.inputs[0] ?? {})).toBe(false)
  expect(r.context).toBeUndefined()
})

test('a cheaper model than the agent own is left alone: small work may run on haiku', async ($, on) => {
  const seen = engine(on)
  const r = await dispatch($, { subagent_type: 'anthology:implementer', model: 'haiku' })
  expect(seen.inputs[0]?.model).toBe('haiku')
  expect(r.context).toBeUndefined()
})

test('a different model than the planner own is left alone', async ($, on) => {
  const seen = engine(on)
  await dispatch($, { subagent_type: 'anthology:architect', model: 'haiku' })
  expect(seen.inputs[0]?.model).toBe('haiku')
})

test('no model on an Anthology agent changes nothing and reads no file', async ($, on) => {
  const seen = engine(on)
  const r = await dispatch($, { subagent_type: 'anthology:implementer' })
  expect(seen.inputs).toHaveLength(1)
  expect('model' in (seen.inputs[0] ?? {})).toBe(false)
  expect(r.context).toBeUndefined()
  expect(seen.reads).toEqual([])
  expect(seen.lists).toBe(0)
})

test('a model on an agent that is not Anthology is left alone', async ($, on) => {
  const seen = engine(on)
  for (const type of ['Explore', 'my-own-agent', 'other:implementer']) {
    await dispatch($, { subagent_type: type, model: 'opus' })
  }
  expect(seen.inputs.map(i => i.model)).toEqual(['opus', 'opus', 'opus'])
  expect(seen.reads).toEqual([])
})

test('general-purpose opus is left alone: it has no own model to fall back to', async ($, on) => {
  const seen = engine(on)
  await dispatch($, { subagent_type: 'general-purpose', model: 'opus', description: 'Plan the migration' })
  expect(seen.inputs[0]?.model).toBe('opus')
})

// A subagent's own dispatch (the call carries an `agentId`) is guarded, not checked like the lead's:
// only the Haiku helpers and the built-in Explore may start, and always on Haiku. No agent file or
// folder is read for it.
const HELPERS = ['anthology:scout', 'anthology:ops', 'Explore']
const ALLOWED_LIST = 'anthology:scout, anthology:ops or Explore'
const SWITCH_NOTE = 'The lead may disable this with ANTHOLOGY_DISPATCH_CHECK=0'

for (const type of HELPERS) {
  test(`a subagent may start ${type}, and a missing model becomes haiku`, async ($, on) => {
    const seen = engine(on)
    const r = await dispatch($, { subagent_type: type, agentId: 'a1', extra: OTHER_FIELDS })
    expect(r.deny).toBeUndefined()
    expect(seen.inputs).toHaveLength(1)
    expect(seen.inputs[0]).toMatchObject({ ...OTHER_FIELDS, model: 'haiku', subagent_type: type, prompt: 'Please do the thing.' })
    expect(r.context).toBeUndefined()
    expect(seen.reads).toEqual([])
    expect(seen.lists).toBe(0)
  })

  for (const model of ['sonnet', 'opus', 'inherit', 'haikuish']) {
    test(`a subagent's ${type} on model ${model} runs on haiku`, async ($, on) => {
      const seen = engine(on)
      await dispatch($, { subagent_type: type, model, agentId: 'a1' })
      expect(seen.inputs[0]?.model).toBe('haiku')
    })
  }
}

test('a subagent helper already on haiku is passed on untouched', async ($, on) => {
  const seen = engine(on)
  await dispatch($, { subagent_type: 'anthology:scout', model: 'haiku', agentId: 'a1', extra: OTHER_FIELDS })
  expect(seen.inputs[0]).toMatchObject({ ...OTHER_FIELDS, model: 'haiku', subagent_type: 'anthology:scout' })
})

// Only the alias counts as haiku, matched without case or edge spaces; a full id is rewritten to it.
test('a subagent helper on haiku spelled with case and spaces is passed on as written', async ($, on) => {
  const seen = engine(on)
  await dispatch($, { subagent_type: 'anthology:ops', model: 'HAIKU ', agentId: 'a1' })
  expect(seen.inputs[0]?.model).toBe('HAIKU ')
})

test('a subagent helper on a full haiku id is rewritten to the alias', async ($, on) => {
  const seen = engine(on)
  await dispatch($, { subagent_type: 'anthology:ops', model: 'claude-haiku-5-5', agentId: 'a1' })
  expect(seen.inputs[0]?.model).toBe('haiku')
})

test('an empty agentId still marks a subagent call', async ($, on) => {
  const seen = engine(on)
  const r = await dispatch($, { subagent_type: 'anthology:implementer', model: 'opus', agentId: '' })
  expect(seen.inputs).toEqual([])
  expect(r.deny).toContain(ALLOWED_LIST)
})

for (const type of ['anthology:reviewer', 'anthology:ui-reviewer']) {
  test(`a subagent may never start ${type}: the lead runs reviews`, async ($, on) => {
    const seen = engine(on)
    const r = await dispatch($, { subagent_type: type, model: 'haiku', agentId: 'a1' })
    expect(seen.inputs).toEqual([])
    expect(r.deny).toContain('never start a reviewer')
    expect(r.deny).toContain('the lead runs reviews')
    expect(r.deny).toContain(ALLOWED_LIST)
    expect(r.deny).toContain(SWITCH_NOTE)
  })
}

// docs-writer works in its own worktree, so an edit it makes never lands in the caller's tree.
const NOT_HELPERS = [
  'anthology:docs-writer',
  'anthology:implementer',
  'anthology:debugger',
  'anthology:specialist',
  'anthology:ui-designer',
  'anthology:marketer',
  'anthology:blog-writer',
  'anthology:architect',
  'anthology:researcher',
  'anthology:product-planner',
  'general-purpose',
  'claude',
  'Plan',
  'my-own-agent',
  'other:scout',
  'scout',
  'anthology:Scout',
  ' anthology:scout',
  'anthology:scout ',
  'anthology:../hooks/x',
  '',
]
for (const type of NOT_HELPERS) {
  test(`a subagent may not start ${JSON.stringify(type)}`, async ($, on) => {
    const seen = engine(on)
    const r = await dispatch($, { subagent_type: type, model: 'haiku', agentId: 'a1' })
    expect(seen.inputs).toEqual([])
    expect(r.deny).toContain(ALLOWED_LIST)
    expect(r.deny).toContain(SWITCH_NOTE)
    expect(r.deny).not.toContain('reviewer')
  })
}

test('a subagent call with no subagent_type at all is refused', async ($, on) => {
  const seen = engine(on)
  const r = await $.tool.call({ tool: 'Agent', description: 'Do the thing', prompt: 'Please.', agentId: 'a1' })
  expect(seen.inputs).toEqual([])
  expect(r.deny).toContain(ALLOWED_LIST)
})

test('the lead keeps the same calls: only the subagent is guarded', async ($, on) => {
  const seen = engine(on)
  for (const type of ['anthology:reviewer', 'general-purpose', 'anthology:implementer']) {
    const r = await dispatch($, { subagent_type: type, model: 'haiku' })
    expect(r.deny).toBeUndefined()
  }
  expect(seen.inputs.map(i => i.subagent_type)).toEqual(['anthology:reviewer', 'general-purpose', 'anthology:implementer'])
})

test('a refusal from below on a subagent helper is returned as it is', async ($, on) => {
  engine(on, { denied: true })
  const r = await dispatch($, { subagent_type: 'anthology:scout', agentId: 'a1' })
  expect(r.deny).toBe('blocked beneath')
})

for (const [name, env] of [
  ['ANTHOLOGY_DISPATCH_CHECK=0', { ANTHOLOGY_DISPATCH_CHECK: '0' }],
  ['ANTHOLOGY_MODS=0', { ANTHOLOGY_MODS: '0' }],
] as const) {
  test(`${name} lifts the subagent guard`, async ($, on) => {
    const seen = engine(on, { env })
    const r = await dispatch($, { subagent_type: 'anthology:implementer', model: 'opus', agentId: 'a1' })
    expect(r.deny).toBeUndefined()
    expect(seen.inputs[0]).toMatchObject({ subagent_type: 'anthology:implementer', model: 'opus' })
  })
}

// An embedded host skips the lead's checks (no one reads a note there), but the guard is a
// refusal and the agents no longer drop the Agent tool: it holds there too.
test('an embedded host is guarded too', async ($, on) => {
  const seen = engine(on, { env: { CLAUDE_CODE_SESSION_ATTENDED: '0' } })
  const denied = await dispatch($, { subagent_type: 'anthology:implementer', agentId: 'a1' })
  const helper = await dispatch($, { subagent_type: 'anthology:scout', model: 'sonnet', agentId: 'a1' })
  expect(denied.deny).toContain(ALLOWED_LIST)
  expect(helper.deny).toBeUndefined()
  expect(seen.inputs.map(i => i.model)).toEqual(['haiku'])
})

// The guard is a refusal, so it fails closed: a switch that cannot be read counts as on, and an
// error on the way never passes the input as the subagent wrote it.
test('fails closed: a broken env.get leaves the guard on for a subagent call', async ($, on) => {
  const seen = engine(on, { fails: ['env.get'] })
  const r = await dispatch($, { subagent_type: 'anthology:implementer', model: 'opus', agentId: 'a1' })
  expect(seen.inputs).toEqual([])
  expect(r.deny).toContain(ALLOWED_LIST)
})

test('fails closed: a broken env.get still lets a helper start, on haiku', async ($, on) => {
  const seen = engine(on, { fails: ['env.get'] })
  const r = await dispatch($, { subagent_type: 'anthology:scout', model: 'opus', agentId: 'a1' })
  expect(r.deny).toBeUndefined()
  expect(seen.inputs[0]?.model).toBe('haiku')
})

test('fails closed: an error beneath the guard denies the call with a short reason', async ($, on) => {
  const seen = engine(on, { throws: true })
  const r = await dispatch($, { subagent_type: 'anthology:scout', agentId: 'a1' })
  expect(seen.inputs).toHaveLength(1)
  expect(seen.inputs[0]?.model).toBe('haiku')
  expect(r.deny).toContain('guard failed')
})

// agent.spawn sees every start of an agent under a subagent, not only an Agent tool call: a resume
// through SendMessage, a fork and a workflow agent() (measured on 2.1.332: SendMessage to a
// finished helper raises agent.spawn with `resume` and the caller's id as `parentAgentId`, and no
// Agent tool call).
const CORE = { plugin: 'engine', tier: 'core' } as const

type Spawn = {
  subagentType: string
  model?: string
  parentAgentId?: string
  fork?: boolean
  resume?: { agentId: string }
  workflow?: { runId: string; agentIndex: number }
}

function spawn($: Engine, s: Spawn) {
  return $.agent.spawn({
    tool_use_id: 'toolu_1',
    prompt: 'do it',
    description: 'Do the thing',
    provider: CORE,
    parentModel: 'sonnet',
    background: false,
    fork: false,
    ...s,
  })
}

for (const type of HELPERS) {
  test(`spawn: a subagent may start ${type}, and a missing model becomes haiku`, async ($, on) => {
    const seen = engine(on)
    const r = await spawn($, { subagentType: type, parentAgentId: 'a1' })
    expect(r.deny).toBeUndefined()
    expect(seen.spawns).toHaveLength(1)
    expect(seen.spawns[0]).toMatchObject({ subagentType: type, model: 'haiku', parentAgentId: 'a1', prompt: 'do it' })
  })

  test(`spawn: a subagent's ${type} on opus runs on haiku`, async ($, on) => {
    const seen = engine(on)
    await spawn($, { subagentType: type, model: 'opus', parentAgentId: 'a1' })
    expect(seen.spawns[0]?.model).toBe('haiku')
  })
}

test('spawn: a helper on haiku is passed on untouched', async ($, on) => {
  const seen = engine(on)
  await spawn($, { subagentType: 'anthology:scout', model: 'Haiku', parentAgentId: 'a1' })
  expect(seen.spawns[0]?.model).toBe('Haiku')
})

test('spawn: a resumed helper is let through with its model as it was', async ($, on) => {
  const seen = engine(on)
  const r = await spawn($, { subagentType: 'anthology:scout', parentAgentId: 'a1', resume: { agentId: 'h1' } })
  expect(r.deny).toBeUndefined()
  expect('model' in (seen.spawns[0] ?? {})).toBe(false)
})

for (const [name, s] of [
  ['a resume of an implementer', { subagentType: 'anthology:implementer', parentAgentId: 'a1', resume: { agentId: 'i1' } }],
  ['a resume of a reviewer', { subagentType: 'anthology:reviewer', parentAgentId: 'a1', resume: { agentId: 'r1' } }],
  ['a fork', { subagentType: 'fork', parentAgentId: 'a1', fork: true }],
  ['a workflow agent', { subagentType: 'general-purpose', parentAgentId: 'a1', workflow: { runId: 'wf_1', agentIndex: 1 } }],
  ['docs-writer', { subagentType: 'anthology:docs-writer', parentAgentId: 'a1' }],
  ['a general-purpose agent', { subagentType: 'general-purpose', parentAgentId: 'a1' }],
  ['an empty parent id', { subagentType: 'anthology:implementer', parentAgentId: '' }],
] as const) {
  test(`spawn: a subagent may not start ${name}`, async ($, on) => {
    const seen = engine(on)
    const r = await spawn($, s)
    expect(seen.spawns).toEqual([])
    expect(r.deny).toContain(ALLOWED_LIST)
    expect(r.deny).toContain(SWITCH_NOTE)
  })
}

test('spawn: a reviewer is refused by name', async ($, on) => {
  const seen = engine(on)
  const r = await spawn($, { subagentType: 'anthology:ui-reviewer', parentAgentId: 'a1' })
  expect(seen.spawns).toEqual([])
  expect(r.deny).toContain('never start a reviewer')
})

test('spawn: the lead starts and resumes anything', async ($, on) => {
  const seen = engine(on)
  for (const s of [
    { subagentType: 'anthology:reviewer', model: 'opus' },
    { subagentType: 'anthology:implementer', resume: { agentId: 'i1' } },
    { subagentType: 'fork', fork: true },
  ]) {
    const r = await spawn($, s)
    expect(r.deny).toBeUndefined()
  }
  expect(seen.spawns.map(s => s.model)).toEqual(['opus', undefined, undefined])
})

test('spawn: a refusal from below on a helper is returned as it is', async ($, on) => {
  engine(on, { denied: true })
  const r = await spawn($, { subagentType: 'anthology:scout', parentAgentId: 'a1' })
  expect(r.deny).toBe('blocked beneath')
})

for (const [name, env] of [
  ['ANTHOLOGY_DISPATCH_CHECK=0', { ANTHOLOGY_DISPATCH_CHECK: '0' }],
  ['ANTHOLOGY_MODS=0', { ANTHOLOGY_MODS: '0' }],
] as const) {
  test(`spawn: ${name} lifts the guard`, async ($, on) => {
    const seen = engine(on, { env })
    const r = await spawn($, { subagentType: 'anthology:implementer', model: 'opus', parentAgentId: 'a1' })
    expect(r.deny).toBeUndefined()
    expect(seen.spawns[0]).toMatchObject({ subagentType: 'anthology:implementer', model: 'opus' })
  })
}

test('spawn: an embedded host is guarded too', async ($, on) => {
  engine(on, { env: { CLAUDE_CODE_SESSION_ATTENDED: '0' } })
  const r = await spawn($, { subagentType: 'anthology:implementer', parentAgentId: 'a1' })
  expect(r.deny).toContain(ALLOWED_LIST)
})

test('spawn: fails closed when env.get is broken', async ($, on) => {
  const seen = engine(on, { fails: ['env.get'] })
  const r = await spawn($, { subagentType: 'anthology:implementer', parentAgentId: 'a1' })
  expect(seen.spawns).toEqual([])
  expect(r.deny).toContain(ALLOWED_LIST)
})

test('spawn: fails closed when the engine throws beneath the guard', async ($, on) => {
  engine(on, { throws: true })
  const r = await spawn($, { subagentType: 'anthology:scout', parentAgentId: 'a1' })
  expect(r.deny).toContain('guard failed')
})

test('a path in the agent type cannot reach another file', async ($, on) => {
  const seen = engine(on)
  const r = await dispatch($, { subagent_type: 'anthology:../hooks/x', model: 'opus' })
  expect(seen.inputs[0]?.model).toBe('opus')
  expect(r.context).toBeUndefined()
  expect(seen.reads).toEqual([])
})

test('general-purpose for a bug fix is allowed with a note naming the debugger', async ($, on) => {
  const seen = engine(on)
  const r = await dispatch($, { subagent_type: 'general-purpose', description: 'Fix the failing login bug' })
  expect(r.deny).toBeUndefined()
  expect(seen.inputs[0]?.subagent_type).toBe('general-purpose')
  expect(r.context).toHaveLength(1)
  expect(r.context?.[0]).toContain('anthology:debugger')
})

test('an omitted type and claude are checked like general-purpose', async ($, on) => {
  const seen = engine(on)
  const none = await dispatch($, { description: 'Implement the export endpoint' })
  const claude = await dispatch($, { subagent_type: 'claude', description: 'Implement the export endpoint' })
  expect(seen.inputs).toHaveLength(2)
  expect(none.context?.[0]).toContain('anthology:implementer')
  expect(claude.context?.[0]).toContain('anthology:implementer')
})

test('the prompt is never read for the job: only the description says what it is', async ($, on) => {
  engine(on)
  const r = await dispatch($, {
    subagent_type: 'general-purpose',
    description: 'Task',
    prompt: 'Write the README section for the new install flow.',
  })
  expect(r.context).toBeUndefined()
})

// What the reviewer found misfiring: wording about research, planning and design that only shares a
// verb or a noun with a job. Each stays quiet. The marketer line is for docs-writer only: a
// marketing email is the marketer's, never the docs-writer's.
const NOT_JOBS = [
  'Research a feature flag system',
  'Review architecture options',
  'List trade-offs',
  'Build a mental model',
  'Write a marketing email',
  'Merge research results',
  'Do not fix the login bug',
  'Do not update the docs',
  "Don't review the diff",
  'Only find where the retry is configured',
  'Please do not implement the endpoint',
  'The login bug fix',
]
for (const description of NOT_JOBS) {
  test(`no note for: ${description}`, async ($, on) => {
    engine(on, { agents: { ...AGENTS, ops: 'haiku', marketer: 'sonnet' } })
    const r = await dispatch($, { subagent_type: 'general-purpose', description })
    expect(r.context).toBeUndefined()
  })
}

test('a polite word before the verb still names the job', async ($, on) => {
  engine(on)
  const r = await dispatch($, { subagent_type: 'general-purpose', description: 'Please fix the failing login bug' })
  expect(r.context?.[0]).toContain('anthology:debugger')
})

test('each plain job names its agent', async ($, on) => {
  engine(on)
  const jobs: readonly (readonly [string, string])[] = [
    ['Find where the retry is configured', 'anthology:scout'],
    ['Review the diff on this branch', 'anthology:reviewer'],
    ['Update the runbook', 'anthology:docs-writer'],
    ['Refactor the parser module', 'anthology:implementer'],
  ]
  for (const [description, agent] of jobs) {
    const r = await dispatch($, { subagent_type: 'general-purpose', description })
    expect(r.context?.[0]).toContain(agent)
  }
})

test('a general-purpose job no Anthology agent plainly does gets no note', async ($, on) => {
  const seen = engine(on)
  const r = await dispatch($, { subagent_type: 'general-purpose', description: 'Weigh the two options', prompt: 'Think about it.' })
  expect(seen.inputs).toHaveLength(1)
  expect(r.context).toBeUndefined()
})

test('an ops job names the ops agent when it is installed', async ($, on) => {
  engine(on, { agents: { ...AGENTS, ops: 'haiku' } })
  const r = await dispatch($, { subagent_type: 'general-purpose', description: 'Watch CI until the release run is done' })
  expect(r.context?.[0]).toContain('anthology:ops')
})

test('a job whose agent is not installed gets no note', async ($, on) => {
  engine(on, { agents: { architect: 'opus' } })
  const r = await dispatch($, { subagent_type: 'general-purpose', description: 'Fix the failing login bug' })
  expect(r.context).toBeUndefined()
})

test('the note is added after the result a tool below already attached', async ($, on) => {
  engine(on, { context: ['from below'] })
  const r = await dispatch($, { subagent_type: 'general-purpose', description: 'Fix the failing login bug' })
  expect(r.context?.[0]).toBe('from below')
  expect(r.context?.[1]).toContain('anthology:debugger')
})

test('a refusal from below is returned as it is, with no note', async ($, on) => {
  engine(on, { denied: true })
  const r = await dispatch($, { subagent_type: 'anthology:implementer', model: 'opus' })
  expect(r.deny).toBe('blocked beneath')
  expect(r.context).toBeUndefined()
})

test('other tools are not looked at', async ($, on) => {
  const seen = engine(on)
  const r = await $.tool.call({ tool: 'Read', file_path: '/x' })
  expect(r.deny).toBeUndefined()
  expect(seen.reads).toEqual([])
  expect(seen.lists).toBe(0)
})

test('ANTHOLOGY_DISPATCH_CHECK=0 turns it off', async ($, on) => {
  const seen = engine(on, { env: { ANTHOLOGY_DISPATCH_CHECK: '0' } })
  const r = await dispatch($, { subagent_type: 'anthology:implementer', model: 'opus' })
  expect(seen.inputs[0]?.model).toBe('opus')
  expect(r.context).toBeUndefined()
})

test('ANTHOLOGY_MODS=0 turns it off', async ($, on) => {
  const seen = engine(on, { env: { ANTHOLOGY_MODS: '0' } })
  const r = await dispatch($, { subagent_type: 'general-purpose', description: 'Fix the failing login bug' })
  expect(seen.inputs).toHaveLength(1)
  expect(r.context).toBeUndefined()
})

test('an embedded host is not touched', async ($, on) => {
  const seen = engine(on, { env: { CLAUDE_CODE_SESSION_ATTENDED: '0' } })
  await dispatch($, { subagent_type: 'anthology:implementer', model: 'opus' })
  expect(seen.inputs[0]?.model).toBe('opus')
})

// The folder listing only serves the job note: the model rule never lists it, so it still applies.
const BROKEN: readonly (readonly [fail: 'env.get' | 'fs.list' | 'fs.read', model: string, noted: boolean])[] = [
  ['env.get', 'opus', false],
  ['fs.read', 'opus', true],
  ['fs.list', 'sonnet', false],
]
for (const [fail, model, noted] of BROKEN) {
  test(`fails open: a broken ${fail} lets the call through`, async ($, on) => {
    const seen = engine(on, { fails: [fail] })
    const r = await dispatch($, { subagent_type: 'anthology:implementer', model: 'opus' })
    const g = await dispatch($, { subagent_type: 'general-purpose', description: 'Fix the failing login bug' })
    expect(r.deny).toBeUndefined()
    expect(g.deny).toBeUndefined()
    expect(seen.inputs).toHaveLength(2)
    expect(seen.inputs[0]?.model).toBe(model)
    expect(g.context !== undefined).toBe(noted)
  })
}

test('fails open: an agent file with no frontmatter leaves the model as it was', async ($, on) => {
  const seen = engine(on, { rawFile: 'no frontmatter here\n' })
  const r = await dispatch($, { subagent_type: 'anthology:implementer', model: 'opus' })
  expect(seen.inputs[0]?.model).toBe('opus')
  expect(r.context).toBeUndefined()
})

test('fails open: a frontmatter model that is no known alias leaves the model as it was', async ($, on) => {
  const seen = engine(on, { agents: { ...AGENTS, implementer: 'inherit' } })
  await dispatch($, { subagent_type: 'anthology:implementer', model: 'opus' })
  expect(seen.inputs[0]?.model).toBe('opus')
})
