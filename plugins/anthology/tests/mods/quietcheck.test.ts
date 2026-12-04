// quietcheck.ts (session audit 2, task I1): on `prompt.submit`, a scheduled check prompt (the lead's
// recurring "check, and when nothing changed send no message" wakeup) is dropped, so no lead turn
// starts, when what the check watches is the same as at the last check. What it watches: the busy
// agents, the open PRs (head, merge state, check results; read with `gh`) and the newest SDD
// ledger's last line. The test's own hooks sit beneath the plugin and stand for Claude Code:
// `prompt.submit` is the engine entering the prompt (so a prompt that reaches it was not dropped),
// `agent.list` the agents, `process.run` the one `gh` call, `fs.*` the repo and `env.get` the
// environment. The prompt's `origin` is set here, as the engine sets it at each call site.
import type { On, PromptSubmitInput } from 'claude-code'
import { expect, mock, test } from 'claude-code/testing'

const T0 = Date.UTC(2026, 11, 4, 12, 0, 0)
const ROOT = '/work/repo'
const SDD = `${ROOT}/.superpowers/sdd`
const FOLDER = '2026-12-04-build'
const LEDGER = `${SDD}/${FOLDER}/progress.md`
const GH = '/usr/bin/gh'

const CHECK = 'Check the build: open PRs, CI and agents. Start what can start. When nothing changed, send no message at all.'

type Pr = {
  number: number
  headRefOid: string
  mergeable?: string
  reviewDecision?: string
  statusCheckRollup?: { name?: string; context?: string; status?: string; conclusion?: string; state?: string }[]
}

type World = {
  env?: Record<string, string>
  /** The agents `$.agent.list` shows, `[id, status]`. */
  agents?: readonly (readonly [string, string])[]
  /** What `gh pr list` prints, as the PRs it lists; `gh` is on the PATH unless `noGh`. */
  prs?: Pr[]
  noGh?: boolean
  /** How the `gh` call ends when it does not print the PRs. */
  gh?: 'fails' | 'timeout' | 'junk'
  /** The newest ledger's text; there is no SDD folder when it is undefined. */
  ledger?: string
  /** Makes `agent.list` reject. */
  isListBroken?: boolean
}

/** Stands for Claude Code beneath the plugin, and records the prompts that entered. */
function engine(on: On, w: World = {}) {
  const entered: string[] = []
  const ghRuns: (readonly string[])[] = []
  mock.clock(on, { now: T0 })
  mock.env(on, { PATH: '/usr/bin', ...w.env })
  on('prompt.submit', (_$, e) => {
    entered.push(e.text)
    return { text: e.text, context: e.context }
  })
  on('session.root', () => ({ value: ROOT }))
  on('session.cwd', () => ({ value: ROOT }))
  on('agent.list', () => {
    if (w.isListBroken) return { deny: 'agents are down' }
    return { value: (w.agents ?? []).map(([id, status]) => ({ id, status })) as never }
  })
  on('fs.exists', (_$, e) => ({ value: e.path === SDD && w.ledger !== undefined }))
  on('fs.list', () => ({
    value: [{ name: FOLDER, kind: 'dir' as const, size: 0, mtimeMs: 0, isLink: false }],
  }))
  on('fs.stat', (_$, e) => {
    if (e.path === GH && !w.noGh) return { value: { kind: 'file' as const, size: 9, mtimeMs: 0, isLink: false } }
    if (e.path === LEDGER && w.ledger !== undefined) {
      return { value: { kind: 'file' as const, size: 9, mtimeMs: T0, isLink: false } }
    }
    throw new Error(`ENOENT: ${e.path}`)
  })
  on('fs.read', (_$, e) => {
    if (e.path === LEDGER && w.ledger !== undefined) return { value: w.ledger }
    throw new Error(`ENOENT: ${e.path}`)
  })
  on('process.run', (_$, e) => {
    ghRuns.push(e.argv)
    if (w.gh === 'timeout') throw new Error('process.run timed out')
    const done = (exitCode: number, stdout: string) => ({
      value: { exitCode, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false },
    })
    if (w.gh === 'fails') return done(1, '')
    if (w.gh === 'junk') return done(0, 'not json')
    return done(0, JSON.stringify(w.prs ?? []))
  })
  return { entered, ghRuns, world: w }
}

const prompt = (over: Partial<PromptSubmitInput> = {}): PromptSubmitInput => ({
  text: CHECK,
  origin: { kind: 'scheduled-trigger' },
  wait: false,
  ...over,
})

const AGENTS = [['a1', 'running'], ['a2', 'waiting']] as const
const PR = (over: Partial<Pr> = {}): Pr => ({
  number: 7,
  headRefOid: 'a'.repeat(40),
  mergeable: 'MERGEABLE',
  statusCheckRollup: [
    { name: 'lint', status: 'COMPLETED', conclusion: 'SUCCESS' },
    { name: 'test', status: 'IN_PROGRESS' },
  ],
  ...over,
})

test('the first scheduled check enters: there is nothing to compare with', async ($, on) => {
  const { entered } = engine(on, { agents: AGENTS, prs: [PR()] })
  const r = await $.prompt.submit(prompt())
  expect(r.drop).toBeUndefined()
  expect(entered).toEqual([CHECK])
})

test('a scheduled check with the same state is dropped and never enters', async ($, on) => {
  const { entered } = engine(on, { agents: AGENTS, prs: [PR()] })
  await $.prompt.submit(prompt())
  const r = await $.prompt.submit(prompt())
  expect(r.drop).toContain('nothing changed')
  expect(r.text).toBeUndefined()
  // only the first one reached the session: no turn for the second
  expect(entered).toEqual([CHECK])
  // and it stays dropped for as long as the state holds
  expect((await $.prompt.submit(prompt())).drop).toContain('nothing changed')
  expect(entered).toEqual([CHECK])
})

test('a busy agent that starts or ends is news', async ($, on) => {
  const { entered, world } = engine(on, { agents: AGENTS, prs: [PR()] })
  await $.prompt.submit(prompt())
  world.agents = [...AGENTS, ['a3', 'running']]
  expect((await $.prompt.submit(prompt())).drop).toBeUndefined()
  expect((await $.prompt.submit(prompt())).drop).toContain('nothing changed')
  world.agents = [['a1', 'running'], ['a3', 'running']]
  expect((await $.prompt.submit(prompt())).drop).toBeUndefined()
  expect(entered).toHaveLength(3)
})

test('an agent that finished and left the list is not news by itself', async ($, on) => {
  const { world } = engine(on, { agents: [...AGENTS, ['a9', 'completed']], prs: [PR()] })
  await $.prompt.submit(prompt())
  world.agents = AGENTS
  expect((await $.prompt.submit(prompt())).drop).toContain('nothing changed')
})

test('a new PR head, a check result, a merge state or a review decision is news', async ($, on) => {
  const { world } = engine(on, { agents: AGENTS, prs: [PR()] })
  await $.prompt.submit(prompt())
  const changes: Pr[][] = [
    [PR({ headRefOid: 'b'.repeat(40) })],
    [PR({ headRefOid: 'b'.repeat(40), statusCheckRollup: [{ name: 'lint', status: 'COMPLETED', conclusion: 'FAILURE' }] })],
    [PR({ headRefOid: 'b'.repeat(40), mergeable: 'CONFLICTING', statusCheckRollup: [] })],
    [PR({ headRefOid: 'b'.repeat(40), mergeable: 'CONFLICTING', statusCheckRollup: [], reviewDecision: 'APPROVED' })],
    [],
  ]
  for (const prs of changes) {
    world.prs = prs
    expect((await $.prompt.submit(prompt())).drop).toBeUndefined()
    expect((await $.prompt.submit(prompt())).drop).toContain('nothing changed')
  }
})

test('the order of the checks and the PRs does not matter', async ($, on) => {
  const first = PR()
  const second = PR({ number: 8, headRefOid: 'c'.repeat(40) })
  const { world } = engine(on, { agents: AGENTS, prs: [first, second] })
  await $.prompt.submit(prompt())
  world.prs = [second, { ...first, statusCheckRollup: [...(first.statusCheckRollup ?? [])].reverse() }]
  expect((await $.prompt.submit(prompt())).drop).toContain('nothing changed')
})

test('a new last line in the newest ledger is news', async ($, on) => {
  const { world } = engine(on, { agents: AGENTS, prs: [PR()], ledger: '# SDD ledger\n- Task 0: complete\n' })
  await $.prompt.submit(prompt())
  expect((await $.prompt.submit(prompt())).drop).toContain('nothing changed')
  world.ledger = '# SDD ledger\n- Task 0: complete\n- Task 1: complete\n\n'
  expect((await $.prompt.submit(prompt())).drop).toBeUndefined()
  expect((await $.prompt.submit(prompt())).drop).toContain('nothing changed')
})

test('the PR call is gh pr list, read only, with a bounded wait', async ($, on) => {
  const { ghRuns } = engine(on, { agents: AGENTS, prs: [PR()] })
  await $.prompt.submit(prompt())
  expect(ghRuns).toHaveLength(1)
  expect(ghRuns[0]?.slice(0, 3)).toEqual([GH, 'pr', 'list'])
  expect(ghRuns[0]).toContain('--state')
  expect(ghRuns[0]).toContain('open')
})

test('a prompt the person typed is never dropped, whatever it says', async ($, on) => {
  const { entered } = engine(on, { agents: AGENTS, prs: [PR()] })
  await $.prompt.submit(prompt())
  for (const kind of ['composer', 'bridge', 'sdk', 'peer', 'task-notification'] as const) {
    const r = await $.prompt.submit(prompt({ origin: { kind } }))
    expect(r.drop).toBeUndefined()
  }
  expect(entered).toHaveLength(6)
})

test('a scheduled prompt that is not a "nothing changed, no message" check is never dropped', async ($, on) => {
  const { entered } = engine(on, { agents: AGENTS, prs: [PR()] })
  await $.prompt.submit(prompt())
  for (const text of ['Run the nightly report.', 'Check the build.', 'When nothing changed, say so.', 'Send no message to the team.']) {
    expect((await $.prompt.submit(prompt({ text }))).drop).toBeUndefined()
  }
  expect(entered).toHaveLength(5)
})

test('check wordings that carry both parts are recognized', async ($, on) => {
  engine(on, { agents: AGENTS, prs: [PR()] })
  await $.prompt.submit(prompt())
  for (const text of [
    'Status check. If nothing changed, send no message.',
    'Nothing has changed? Then send no message at all.',
    'check agents.\nWhen NOTHING CHANGED, SEND NO MESSAGE AT ALL.',
  ]) {
    expect((await $.prompt.submit(prompt({ text }))).drop).toContain('nothing changed')
  }
})

for (const gh of ['fails', 'timeout', 'junk'] as const) {
  test(`a gh that cannot answer (${gh}) leaves the check as it is: it enters, every time`, async ($, on) => {
    const { entered } = engine(on, { agents: AGENTS, gh })
    for (let i = 0; i < 3; i++) expect((await $.prompt.submit(prompt())).drop).toBeUndefined()
    expect(entered).toHaveLength(3)
  })
}

test('no gh on the PATH leaves the check as it is: PR news cannot be ruled out', async ($, on) => {
  const { entered, ghRuns } = engine(on, { agents: AGENTS, noGh: true })
  for (let i = 0; i < 3; i++) expect((await $.prompt.submit(prompt())).drop).toBeUndefined()
  expect(entered).toHaveLength(3)
  expect(ghRuns).toEqual([])
})

test('an error while reading the state leaves the check as it is', async ($, on) => {
  const { entered } = engine(on, { agents: AGENTS, prs: [PR()], isListBroken: true })
  for (let i = 0; i < 3; i++) expect((await $.prompt.submit(prompt())).drop).toBeUndefined()
  expect(entered).toHaveLength(3)
})

for (const [name, env] of [
  ['ANTHOLOGY_CHECK_GATE=0', { ANTHOLOGY_CHECK_GATE: '0' }],
  ['ANTHOLOGY_MODS=0', { ANTHOLOGY_MODS: '0' }],
  ['an embedded host (attended 0)', { CLAUDE_CODE_SESSION_ATTENDED: '0' }],
  ['an embedded host (sdk entrypoint)', { CLAUDE_CODE_ENTRYPOINT: 'sdk-ts' }],
] as const) {
  test(`switch_and_embedded_host_off: ${name}`, async ($, on) => {
    const { entered, ghRuns } = engine(on, { agents: AGENTS, prs: [PR()], env })
    for (let i = 0; i < 3; i++) expect((await $.prompt.submit(prompt())).drop).toBeUndefined()
    expect(entered).toHaveLength(3)
    expect(ghRuns).toEqual([])
  })
}
