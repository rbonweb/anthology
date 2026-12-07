// inbox.ts: on `prompt.submit` the lead is given the owner's new answers, as context beside the
// prompt. The test's own hooks sit beneath the plugin and stand for Claude Code: `process.run` is the
// installed binary (it prints what `anthology inbox hook` would), `fs.*` and `env.get` are the
// session, `session.root` is the project folder.
import type { On, PromptSubmitInput } from 'claude-code'
import { expect, test } from 'claude-code/testing'

const HOME = '/home/dev'
const ROOT = '/work/repo'
const LOCK = '{"version": "0.1.1", "tag": "anthology-bin--v0.1.1", "repo": "rbonweb/anthology", "sha256": {}}'
const LINE = 'Owner answered inbox item 3 (question "Ship it?"): option 1 "Ship now"'

type World = {
  env?: { readonly [name: string]: string }
  /** whether `<root>/.anthology/inbox` exists; by default it does */
  noInbox?: boolean
  /** no binary installed: the shim's files are not there */
  noBinary?: boolean
  /** what the binary prints, and its exit code */
  stdout?: string
  exitCode?: number
  isTruncated?: boolean
  /** the binary cannot start, or times out */
  isBroken?: boolean
}

type Seen = { runs: { argv: readonly string[]; stdin: string | undefined }[]; exists: string[] }

function engine(on: On, world: World = {}): Seen {
  const seen: Seen = { runs: [], exists: [] }
  const env = { HOME, ...world.env } as { readonly [name: string]: string }
  on('env.get', (_$, e) => ({ value: env[e.name] }))
  on('prompt.submit', (_$, e) => ({ text: e.text, context: e.context }))
  on('session.root', () => ({ value: ROOT }))
  on('fs.exists', (_$, e) => {
    seen.exists.push(e.path)
    return { value: !world.noInbox && e.path === `${ROOT}/.anthology/inbox` }
  })
  on('fs.read', (_$, e) => {
    if (e.path.endsWith('/anthology.lock')) return { value: LOCK }
    throw new Error(`ENOENT: ${e.path}`)
  })
  on('fs.stat', (_$, e) => {
    const ah = `${HOME}/.claude/anthology`
    const known: { [path: string]: { kind: 'dir' | 'file'; size: number } } = {
      [`${ah}/bin`]: { kind: 'dir', size: 0 },
      [`${ah}/bin/0.1.1`]: { kind: 'dir', size: 0 },
      [`${ah}/bin/0.1.1/anthology`]: { kind: 'file', size: 100 },
      [`${ah}/bin/0.1.1/.sha256`]: { kind: 'file', size: 65 },
    }
    const s = world.noBinary ? undefined : known[e.path]
    if (s === undefined) throw new Error(`ENOENT: ${e.path}`)
    return { value: { ...s, mtimeMs: 0, isLink: false } }
  })
  on('process.run', (_$, e) => {
    seen.runs.push({ argv: e.argv.slice(1), stdin: e.init?.stdin })
    if (world.isBroken) throw new Error('timed out')
    return {
      value: {
        exitCode: world.exitCode ?? 0,
        stdout: world.stdout ?? `${LINE}\n`,
        stderr: '',
        isStdoutTruncated: world.isTruncated ?? false,
        isStderrTruncated: false,
      },
    }
  })
  return seen
}

const submit = (text: string, over: Partial<PromptSubmitInput> = {}): PromptSubmitInput => ({
  text,
  origin: { kind: 'composer' },
  wait: false,
  ...over,
})

test('an_answer_rides_beside_the_prompt', async ($, on) => {
  const seen = engine(on)
  const r = await $.prompt.submit(submit('go on'))
  expect(r.text).toBe('go on')
  expect(r.context).toEqual([LINE])
  expect(seen.runs).toEqual([{ argv: ['inbox', 'hook', '--cwd', ROOT], stdin: '' }])
})

test('nothing_to_say_adds_no_context', async ($, on) => {
  engine(on, { stdout: '\n' })
  const r = await $.prompt.submit(submit('go on'))
  expect(r.context).toBeUndefined()
  expect(r.text).toBe('go on')
})

test('no_inbox_folder_starts_no_process', async ($, on) => {
  const seen = engine(on, { noInbox: true })
  const r = await $.prompt.submit(submit('go on'))
  expect(r.context).toBeUndefined()
  expect(seen.runs).toHaveLength(0)
})

test('the_lead_turns_count_and_other_origins_do_not', async ($, on) => {
  const seen = engine(on)
  for (const kind of ['composer', 'bridge', 'sdk', 'scheduled-trigger', 'task-notification'] as const) {
    expect((await $.prompt.submit(submit('x', { origin: { kind } }))).context).toEqual([LINE])
  }
  const before = seen.runs.length
  const quiet: PromptSubmitInput['origin'][] = [{ kind: 'peer' }, { kind: 'coordinator' }, { kind: 'plugin', name: 'other' }]
  for (const origin of quiet) {
    expect((await $.prompt.submit(submit('x', { origin }))).context).toBeUndefined()
  }
  expect(seen.runs).toHaveLength(before)
})

test('the_answer_joins_context_already_there', async ($, on) => {
  engine(on)
  const r = await $.prompt.submit(submit('go on', { context: ['earlier'] }))
  expect(r.context).toEqual(['earlier', LINE])
})

for (const [name, env] of [
  ['ANTHOLOGY_MODS=0', { ANTHOLOGY_MODS: '0' }],
  ['an embedded host (attended 0)', { CLAUDE_CODE_SESSION_ATTENDED: '0' }],
] as const) {
  test(`switch_and_embedded_host_off: ${name}`, async ($, on) => {
    const seen = engine(on, { env })
    const r = await $.prompt.submit(submit('go on'))
    expect(r.context).toBeUndefined()
    expect(seen.runs).toHaveLength(0)
  })
}

for (const [name, world] of [
  ['no binary installed', { noBinary: true }],
  ['a binary that fails', { exitCode: 1 }],
  ['a binary that cannot start', { isBroken: true }],
  ['output that was cut', { isTruncated: true }],
] as const satisfies readonly (readonly [string, World])[]) {
  test(`fails_open: ${name}`, async ($, on) => {
    engine(on, world)
    const r = await $.prompt.submit(submit('go on'))
    expect(r.text).toBe('go on')
    expect(r.context).toBeUndefined()
  })
}
