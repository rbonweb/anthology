// anthology-inbox (a spike): items the lead posts with the mod's tools, a pane (or, where no pane
// is drawn, a band above the prompt) the owner answers them in, and the answer reaching the lead
// once through prompt.compose. The test's own hooks sit beneath the plugin and stand for Claude
// Code: the tool list, the toast, the status line, the pane, and the system prompt the engine
// composes. `mock.store` is the store that outlives a session, `mock.clock` the clock.
import type { On } from 'claude-code'
import { expect, mock, test } from 'claude-code/testing'
import type { Engine } from 'claude-code/testing'

const PLUGIN = 'anthology-inbox'
const SURFACES = ['terminal', 'desktop', 'vscode'] as const
const T0 = 1_700_000_000_000

const QUESTION = {
  kind: 'question',
  title: 'Merge the checkout fix now?',
  detail: 'Customers who retry a payment see a double charge. Merging now fixes it but skips Friday review.',
  options: ['Merge now', 'Wait for Friday review'],
  recommended: 0,
} as const

const TASK = {
  kind: 'task',
  title: 'Run the migration',
  detail: 'The new column must exist before the fix goes out.',
  command: './scripts/migrate.sh --prod',
} as const

const PANE = {
  plugin: PLUGIN,
  component: 'Pane',
  requestId: 'inbox',
  props: {
    title: 'Inbox',
    isFocused: false,
    bodyColumns: 60,
    placement: 'dock',
    scroll: { offset: 0, bodyRows: 20 },
    view: {},
  },
} as const

const BAND = {
  plugin: PLUGIN,
  component: 'AbovePrompt',
  props: {
    hasSurvey: false,
    isCollapsed: false,
    isWorking: false,
    maxRows: 12,
    bodyColumns: 80,
    scroll: { offset: 0, bodyRows: 12 },
    view: {},
  },
} as const

type World = { openReason?: string }

/**
 * The store that outlives a session, in memory, with the versions `$.store` keeps. A test reads
 * what the inbox stored with `peek` and plays another session with `put`.
 */
function memoryStore(on: On) {
  const held = new Map<string, { value: unknown; version: number }>()
  const write = (key: string, value: unknown) => {
    const version = (held.get(key)?.version ?? 0) + 1
    held.set(key, { value, version })
    return version
  }
  on('store.get', (_, e) => {
    const one = held.get(e.key)
    return e.isVersioned ? { value: one?.value, version: one?.version ?? 0 } : { value: one?.value }
  })
  on('store.set', (_, e) => {
    if (e.ifVersion === undefined) {
      write(e.key, e.value)
      return { value: undefined }
    }
    const at = held.get(e.key)?.version ?? 0
    if (at !== e.ifVersion) return { value: { isSet: false, version: at } }
    return { value: { isSet: true, version: write(e.key, e.value) } }
  })
  on('store.keys', () => ({ value: [...held.keys()] }))
  return {
    peek: (key: string) => held.get(key)?.value,
    put: (key: string, value: unknown) => void write(key, value),
  }
}

/** Stands for Claude Code beneath the plugin, and records what the mod asks of it. */
function engine(on: On, { openReason }: World = {}) {
  const clock = mock.clock(on, { now: T0 })
  const store = memoryStore(on)
  const seen = {
    toasts: [] as string[],
    statuses: [] as (string | undefined)[],
    opened: 0,
    commands: [] as string[],
  }
  on('session.start', (_, e) => ({ cwd: e.cwd }))
  on('tool.register', (_, e) => ({ value: { tool: `mcp__${PLUGIN}__${e.name}` } }))
  on('command.register', (_, e) => {
    seen.commands.push(e.name)
    return { value: { command: e.name } }
  })
  on('ui.open', () => {
    seen.opened += 1
    return { value: openReason === undefined ? { isPlaced: true } : { isPlaced: false, reason: openReason } }
  })
  on('ui.toast', (_, e) => {
    seen.toasts.push(e.text)
    return { value: undefined }
  })
  on('ui.status', (_, e) => {
    seen.statuses.push(e.text)
    return { value: undefined }
  })
  on('prompt.compose', () => ({ sections: [{ id: 'intro', text: 'You are Claude Code.', scope: 'shared' }] }))
  return { clock, seen, store }
}

const start = ($: Engine, surface: 'terminal' | 'desktop' | 'vscode' = 'vscode') =>
  $.session.start({ cwd: '/', surface, isInteractive: true })

type ToolName = 'inbox_add' | 'inbox_list' | 'inbox_close'

/** The lead calls one of the mod's tools; the answer is the text the lead reads. */
async function call($: Engine, name: ToolName, input: Record<string, unknown> = {}): Promise<string> {
  const r = await $.tool.call({ tool: `mcp__${PLUGIN}__${name}`, ...input } as never)
  return String((r as { result?: unknown }).result)
}

/** One compose of the system prompt: the sections the engine's own list and the inbox make. */
const compose = ($: Engine) =>
  $.prompt.compose({ model: 'claude-test', promptModel: 'claude-test', surfaces: [], tools: [], outputStyle: null, traits: [] })

/** The text the inbox added to one compose, or undefined when it added nothing. */
async function composed($: Engine): Promise<string | undefined> {
  return (await compose($)).sections.find(s => s.id === `${PLUGIN}:answers`)?.text
}

test('the lead adds two items and lists them newest first, with a count in the status line and a toast', async ($, on) => {
  const { seen } = engine(on)
  await start($)

  expect(await call($, 'inbox_add', QUESTION)).toContain('item 1')
  expect(await call($, 'inbox_add', TASK)).toContain('item 2')

  const list = await call($, 'inbox_list')
  expect(list.indexOf('#2')).toBeGreaterThan(-1)
  expect(list.indexOf('#2')).toBeLessThan(list.indexOf('#1'))
  expect(list).toContain('Run the migration')
  expect(list).toContain('./scripts/migrate.sh --prod')
  expect(list).toContain('B) Wait for Friday review')
  expect(list).toContain('A) Merge now (recommended)')
  expect(seen.statuses.at(-1)).toBe('Inbox: 2')
  expect(seen.toasts).toEqual(['Inbox: new question: Merge the checkout fix now?', 'Inbox: new to-do: Run the migration'])
})

test('an item the lead gets wrong is refused and nothing is stored', async ($, on) => {
  const { seen, store } = engine(on)
  await start($)

  expect(await call($, 'inbox_add', { ...QUESTION, options: ['Only one'] })).toContain('Not added')
  expect(await call($, 'inbox_add', { ...QUESTION, options: ['a', 'b', 'c', 'd', 'e'] })).toContain('Not added')
  expect(await call($, 'inbox_add', { ...QUESTION, recommended: 5 })).toContain('Not added')
  expect(await call($, 'inbox_add', { ...QUESTION, title: '  ' })).toContain('Not added')
  expect(await call($, 'inbox_add', { kind: 'task', title: 'x', detail: 'y', options: ['a', 'b'] })).toContain('Not added')

  expect(await call($, 'inbox_list')).toContain('empty')
  expect(store.peek('inbox')).toBeUndefined()
  expect(seen.toasts).toEqual([])
})

test('the pane lists open items first and keeps answered ones collapsed, on every surface', async ($, on) => {
  engine(on)
  await start($)
  await call($, 'inbox_add', QUESTION)
  await call($, 'inbox_add', TASK)

  for (const surface of SURFACES) {
    const ui = await $.ui.mount({ ...PANE, surface })
    expect((await ui.find({ type: 'Text', text: /2 waiting/ }))?.text).toBeDefined()
    expect(await ui.find({ type: 'Text', text: /Run the migration/ })).toBeDefined()
    expect(await ui.find({ type: 'Text', text: /\.\/scripts\/migrate\.sh --prod/ })).toBeDefined()
    expect(await ui.find({ key: 'option-1-0' })).toBeDefined()
    expect(await ui.find({ key: 'option-1-1' })).toBeDefined()
    expect(await ui.find({ key: 'other-1' })).toBeDefined()
    expect(await ui.find({ key: 'done-2' })).toBeDefined()
    expect(await ui.find({ key: 'not-done-2' })).toBeDefined()
    expect(await ui.find({ key: 'note-2' })).toBeDefined()
    // The recommended choice says so on its button.
    expect((await ui.find({ key: 'option-1-0' }))?.text).toContain('recommended')
    expect((await ui.find({ key: 'option-1-1' }))?.text).not.toContain('recommended')
    // Newest on top: the task (item 2) is drawn before the question (item 1).
    const drawn = JSON.stringify(await ui.drawn())
    expect(drawn.indexOf('Run the migration')).toBeLessThan(drawn.indexOf('Merge the checkout fix now?'))
    await ui.unmount()
  }
})

test('the owner answers a question with an option', async ($, on) => {
  const { seen } = engine(on)
  await start($)
  await call($, 'inbox_add', QUESTION)
  await call($, 'inbox_add', TASK)

  const ui = await $.ui.mount({ ...PANE, surface: 'vscode' })
  await ui.press({ key: 'option-1-1' })

  const list = await call($, 'inbox_list')
  expect(list).toContain('#1 [question, answered]')
  expect(list).toContain('Answer: option B, Wait for Friday review')
  expect(seen.statuses.at(-1)).toBe('Inbox: 1')
  // Answered items are collapsed: the title is gone until the owner opens the list.
  expect(await ui.find({ type: 'Text', text: /Merge the checkout fix now\?/ })).toBeUndefined()
  expect((await ui.find({ key: 'answered-toggle' }))?.text).toContain('Answered (1)')
  await ui.press({ key: 'answered-toggle' })
  expect(await ui.find({ type: 'Text', text: /Merge the checkout fix now\?/ })).toBeDefined()
  expect(await ui.find({ type: 'Text', text: /Wait for Friday review/ })).toBeDefined()
  await ui.unmount()
})

test('the owner answers a question in their own words with Other', async ($, on) => {
  const { seen } = engine(on)
  await start($)
  await call($, 'inbox_add', QUESTION)

  const ui = await $.ui.mount({ ...PANE, surface: 'desktop' })
  // Enter on an empty field answers nothing.
  await ui.input({ key: 'other-1', text: '   ' })
  expect(seen.statuses.at(-1)).toBe('Inbox: 1')

  await ui.input({ key: 'other-1', text: 'Merge, but only the API half' })

  const list = await call($, 'inbox_list')
  expect(list).toContain('#1 [question, answered]')
  expect(list).toContain('Answer: own words: Merge, but only the API half')
  expect(seen.statuses.at(-1)).toBe('Inbox: 0')
  await ui.unmount()
})

test('the owner marks a to-do Not done with a note, and another Done with none', async ($, on) => {
  engine(on)
  await start($)
  await call($, 'inbox_add', TASK)
  await call($, 'inbox_add', { ...TASK, title: 'Tag the release' })

  const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
  await ui.input({ key: 'note-1', text: 'Staging is down', kind: 'change' })
  await ui.press({ key: 'not-done-1' })
  await ui.press({ key: 'done-2' })

  const list = await call($, 'inbox_list')
  expect(list).toContain('#1 [task, answered]')
  expect(list).toContain('Answer: Not done. Note: Staging is down')
  expect(list).toContain('#2 [task, answered]')
  expect(list).toContain('Answer: Done.')
  await ui.unmount()
})

test('items and answers outlive a reload: the store holds them, an old shape is declined', async ($, on) => {
  const { store } = engine(on)
  await start($)
  await call($, 'inbox_add', QUESTION)
  const ui = await $.ui.mount({ ...PANE, surface: 'vscode' })
  await ui.press({ key: 'option-1-0' })
  await ui.unmount()

  // The store holds the items, answers included, and the next id; nothing is deleted.
  expect(store.peek('inbox')).toEqual({
    v: 1,
    nextId: 2,
    items: [
      {
        id: 1,
        kind: 'question',
        title: QUESTION.title,
        detail: QUESTION.detail,
        options: [...QUESTION.options],
        recommended: 0,
        command: '',
        tried: '',
        needs: null,
        since: '',
        blocks: '',
        status: 'answered',
        createdAt: T0,
        closedAt: T0,
        answer: { kind: 'option', index: 0, label: 'Merge now' },
        closeNote: '',
        delivery: 'pending',
      },
    ],
  })

  // A reload runs session.start again: the pane draws what the store holds, and the next id goes on.
  await start($)
  expect(await call($, 'inbox_list')).toContain('Answer: option A, Merge now')
  expect(await call($, 'inbox_add', TASK)).toContain('item 2')
})

test('a new session reads what an earlier one stored', async ($, on) => {
  const { store } = engine(on)
  // What an earlier session left: one open task.
  store.put('inbox', {
    v: 1,
    nextId: 8,
    items: [
      {
        id: 3,
        kind: 'task',
        title: 'Rotate the key',
        detail: 'd',
        options: [],
        recommended: null,
        command: 'rotate --now',
        tried: '',
        needs: null,
        since: '',
        blocks: '',
        status: 'open',
        createdAt: T0 - 5000,
        closedAt: null,
        answer: null,
        closeNote: '',
        delivery: 'none',
      },
    ],
  })
  await start($)

  const ui = await $.ui.mount({ ...PANE, surface: 'vscode' })
  expect(await ui.find({ type: 'Text', text: /Rotate the key/ })).toBeDefined()
  await ui.unmount()
  expect(await call($, 'inbox_add', QUESTION)).toContain('item 8')

  // A value of another shape is declined, never crashed on, and kept aside rather than lost.
  store.put('inbox', { v: 99, items: 'nope' })
  await start($)
  expect(await call($, 'inbox_list')).toContain('empty')
  expect(await call($, 'inbox_add', QUESTION)).toContain('item 1')
  expect(store.peek('inbox-declined')).toEqual({ v: 99, items: 'nope' })
})

test('an answer goes into the next prompt once, and is dropped the compose after', async ($, on) => {
  engine(on)
  await start($)
  await call($, 'inbox_add', QUESTION)
  await call($, 'inbox_add', TASK)

  // Nothing is answered yet: the engine's sections come back as they were.
  expect(await composed($)).toBeUndefined()

  const ui = await $.ui.mount({ ...PANE, surface: 'vscode' })
  await ui.press({ key: 'option-1-1' })
  await ui.input({ key: 'note-2', text: 'Ran it by hand', kind: 'change' })
  await ui.press({ key: 'done-2' })
  await ui.unmount()

  const first = await compose($)
  // The engine's own section stays first; the inbox's is added after it.
  expect(first.sections.map(s => s.id)).toEqual(['intro', `${PLUGIN}:answers`])
  const text = first.sections[1]?.text
  expect(text).toContain('Owner answered inbox item 1: option B (Wait for Friday review)')
  expect(text).toContain('Owner answered inbox item 2: Done / note: Ran it by hand')

  // The compose after it marks the answers seen and adds nothing, and so does every one later.
  expect((await compose($)).sections.map(s => s.id)).toEqual(['intro'])
  expect(await composed($)).toBeUndefined()
})

test('a later answer is injected once on its own', async ($, on) => {
  engine(on)
  await start($)
  await call($, 'inbox_add', QUESTION)
  await call($, 'inbox_add', TASK)
  const ui = await $.ui.mount({ ...PANE, surface: 'vscode' })

  await ui.press({ key: 'option-1-0' })
  expect(await composed($)).toContain('item 1')
  expect(await composed($)).toBeUndefined()

  await ui.press({ key: 'done-2' })
  const next = await composed($)
  expect(next).toContain('item 2')
  expect(next).not.toContain('item 1')
  expect(await composed($)).toBeUndefined()
  await ui.unmount()
})

const BLOCKER = {
  kind: 'blocker',
  title: 'Cannot reach the staging database',
  detail: 'The checkout tests need the staging database, and it refuses our login.',
  tried: 'Retried twice and checked that the DB_URL variable is set.',
  needs: 'access',
  since: 'since this morning',
  blocks: 'The payment retry fix and its tests',
} as const

test('a blocker is posted, answered with pasted text or a button, and each answer is injected once', async ($, on) => {
  const { seen } = engine(on)
  await start($)

  expect(await call($, 'inbox_add', BLOCKER)).toContain('item 1')
  expect(await call($, 'inbox_add', { ...BLOCKER, title: 'No deploy key', needs: 'skip' })).toContain('item 2')
  // A blocker names what it needs from a fixed list.
  expect(await call($, 'inbox_add', { ...BLOCKER, needs: 'luck' })).toContain('Not added')
  expect(await call($, 'inbox_add', { ...BLOCKER, tried: ' ' })).toContain('Not added')
  expect(seen.toasts[0]).toBe('Inbox: new blocker: Cannot reach the staging database')

  const list = await call($, 'inbox_list')
  expect(list).toContain('#1 [blocker, open] Cannot reach the staging database')
  expect(list).toContain('Tried: Retried twice and checked that the DB_URL variable is set.')
  expect(list).toContain('Needs: access')
  expect(list).toContain('Stuck since: since this morning')
  expect(list).toContain('Waiting on this: The payment retry fix and its tests')

  const ui = await $.ui.mount({ ...PANE, surface: 'vscode' })
  expect(await ui.find({ key: 'access-1' })).toBeDefined()
  expect(await ui.find({ key: 'skip-1' })).toBeDefined()
  expect(await ui.find({ key: 'solution-1' })).toBeDefined()
  await ui.input({ key: 'solution-1', text: 'Use the replica at db-replica.internal; ops will send the read login.' })
  await ui.press({ key: 'access-2' })
  await ui.unmount()

  const after = await call($, 'inbox_list')
  expect(after).toContain('Answer: solution: Use the replica at db-replica.internal; ops will send the read login.')
  expect(after).toContain('Answer: access granted')

  const first = await composed($)
  expect(first).toContain('Owner answered inbox item 1: solution: "Use the replica at db-replica.internal; ops will send the read login."')
  expect(first).toContain('Owner answered inbox item 2: access granted')
  expect(await composed($)).toBeUndefined()
  expect(await composed($)).toBeUndefined()

  // The other button: skip it.
  await call($, 'inbox_add', { ...BLOCKER, title: 'Flaky linter' })
  const again = await $.ui.mount({ ...PANE, surface: 'terminal' })
  await again.press({ key: 'skip-3' })
  await again.unmount()
  expect(await composed($)).toContain('Owner answered inbox item 3: skip it, do not wait for this')
})

test('the lead closes an item that no longer matters; it stays in the list and is never deleted', async ($, on) => {
  const { seen } = engine(on)
  await start($)
  await call($, 'inbox_add', QUESTION)
  await call($, 'inbox_add', TASK)

  expect(await call($, 'inbox_close', { id: 1, note: 'Fixed another way' })).toContain('Closed item 1')
  expect(seen.statuses.at(-1)).toBe('Inbox: 1')
  const list = await call($, 'inbox_list')
  expect(list).toContain('#1 [question, closed]')
  expect(list).toContain('Closed by the lead: Fixed another way')
  // A closed item is not sent back to the lead as an answer.
  expect(await composed($)).toBeUndefined()

  // An answered item cannot be closed, and an unknown one says so.
  const ui = await $.ui.mount({ ...PANE, surface: 'vscode' })
  await ui.press({ key: 'done-2' })
  await ui.unmount()
  expect(await call($, 'inbox_close', { id: 2 })).toContain('already answered')
  expect(await call($, 'inbox_close', { id: 9 })).toContain('No item 9')
  expect(await call($, 'inbox_list')).toContain('#2 [task, answered]')
})

test('the pane is opened at session start and by /inbox', async ($, on) => {
  const { seen } = engine(on)
  on('command.run', () => ({ text: 'engine' }))
  await start($)
  expect(seen.opened).toBe(1)
  expect(seen.commands).toEqual(['inbox'])

  const r = await $.command.run({ command: 'inbox', args: '' } as never)
  expect(String((r as { text?: string }).text)).toContain('Inbox')
  expect(seen.opened).toBe(2)
})

test('an item another session added shows up, with a toast, within a few seconds', async ($, on) => {
  const { clock, seen, store } = engine(on)
  await start($)
  expect(seen.statuses.at(-1)).toBe('Inbox: 0')

  // Another session writes the shared store.
  store.put('inbox', {
    v: 1,
    nextId: 5,
    items: [
      {
        id: 4,
        kind: 'task',
        title: 'Approve the invoice',
        detail: 'd',
        options: [],
        recommended: null,
        command: 'approve 77',
        tried: '',
        needs: null,
        since: '',
        blocks: '',
        status: 'open',
        createdAt: T0,
        closedAt: null,
        answer: null,
        closeNote: '',
        delivery: 'none',
      },
    ],
  })
  await clock.advance(6000)

  expect(seen.statuses.at(-1)).toBe('Inbox: 1')
  expect(seen.toasts).toEqual(['Inbox: new to-do: Approve the invoice'])
  const ui = await $.ui.mount({ ...PANE, surface: 'vscode' })
  expect(await ui.find({ type: 'Text', text: /Approve the invoice/ })).toBeDefined()
  await ui.unmount()

  // The same item is not announced twice.
  await clock.advance(6000)
  expect(seen.toasts).toHaveLength(1)
})

test('where no pane is drawn, a band above the prompt carries the newest item and its buttons', async ($, on) => {
  const { seen } = engine(on, { openReason: 'no-surface' })
  await start($)
  await call($, 'inbox_add', QUESTION)
  await call($, 'inbox_add', TASK)

  const ui = await $.ui.mount({ ...BAND, surface: 'vscode' })
  expect(await ui.find({ type: 'Text', text: /Run the migration/ })).toBeDefined()
  expect(await ui.find({ type: 'Text', text: /1 more waiting/ })).toBeDefined()
  await ui.input({ key: 'note-2', text: 'Done on prod', kind: 'change' })
  await ui.press({ key: 'done-2' })

  // The band moved to the next item, and the answer is the same one the pane would take.
  expect(await ui.find({ type: 'Text', text: /Merge the checkout fix now\?/ })).toBeDefined()
  expect(await call($, 'inbox_list')).toContain('Answer: Done. Note: Done on prod')
  await ui.press({ key: 'option-1-0' })
  expect(seen.statuses.at(-1)).toBe('Inbox: 0')
  // Nothing is waiting, so the band leaves the prompt alone.
  expect(await ui.keepsBeneath()).toBe(true)
  await ui.unmount()
})

test('a pane that is drawn after all retires the band', async ($, on) => {
  const { clock } = engine(on, { openReason: 'no-surface' })
  await start($)
  await call($, 'inbox_add', QUESTION)

  const band = await $.ui.mount({ ...BAND, surface: 'vscode' })
  expect(await band.find({ type: 'Text', text: /Merge the checkout fix now\?/ })).toBeDefined()

  // A surface attaches and draws the pane: from then on the band says nothing.
  const pane = await $.ui.mount({ ...PANE, surface: 'vscode' })
  await clock.advance(1)
  expect(await band.keepsBeneath()).toBe(true)
  await pane.unmount()
  await band.unmount()
})

test('where the pane is drawn, the band leaves the prompt alone', async ($, on) => {
  engine(on)
  await start($)
  await call($, 'inbox_add', QUESTION)

  const ui = await $.ui.mount({ ...BAND, surface: 'vscode' })
  expect(await ui.keepsBeneath()).toBe(true)
  expect(await ui.find({ type: 'Text', text: /Merge the checkout fix now\?/ })).toBeUndefined()
  await ui.unmount()
})
