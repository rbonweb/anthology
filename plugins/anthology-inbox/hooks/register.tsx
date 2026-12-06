// anthology-inbox (a spike). The lead posts questions and to-dos for the owner with three tools.
// They stay in a pane beside the chat (or, where no pane is drawn, in a band above the prompt)
// until the owner answers. Items live in `$.store`, so they outlive a reload and a new session;
// `$.state` holds a copy that the drawings read, so they redraw on a change. An answer reaches the
// lead once, in the system prompt of its next compose.
import { atom, read, update } from 'claude-code'
import type { ElementTable, EngineInterface, Register, Timer } from 'claude-code'

import type { InboxAnswer, InboxItem, InboxStore } from '../types'
import {
  DECLINED_KEY,
  STORE_KEY,
  addItem,
  answerItem,
  checkNewItem,
  closeItem,
  deliver,
  blockerFacts,
  describeAnswer,
  emptyStore,
  formatDelivery,
  formatList,
  kindWord,
  openItems,
  optionLabel,
  parseStore,
  settledItems,
} from './model'
import type { Checked } from './model'

const PANE = 'inbox'
const POLL_MS = 5000
const SECTION = 'anthology-inbox:answers'
const ADD = 'mcp__anthology-inbox__inbox_add'
const LIST = 'mcp__anthology-inbox__inbox_list'
const CLOSE = 'mcp__anthology-inbox__inbox_close'

// Change the tag when an item's fields change: it declines what an earlier version kept.
const items = atom({ plugin: 'anthology-inbox', key: 'items' } as const, [], { shape: 'items-1' })
const isShowingAnswered = atom({ plugin: 'anthology-inbox', key: 'isShowingAnswered' } as const, false)
const isPaneUnplaced = atom({ plugin: 'anthology-inbox', key: 'isPaneUnplaced' } as const, false)

const TOOLS = [
  {
    name: 'inbox_add',
    title: 'Inbox: add',
    description:
      'Post something the owner must decide or do, so it stays in their Inbox pane until they answer. ' +
      'Use it for anything that needs the owner and must not be lost: a decision, an approval, a command only they can run. ' +
      'Do not ask in chat for these: chat scrolls away and the question is missed. ' +
      'Write for someone who has not followed the work. Describe the situation in customer terms (what a customer or user would see or lose), ' +
      'give two outcomes, and say which one you recommend and why. ' +
      'kind "question": give 2 to 4 options and "recommended", the position of your pick (0 is the first option); the owner can also type their own answer. ' +
      'kind "task": a to-do for the owner, with the exact command in "command" (for example: merge PR 12, then run ./deploy.sh); the owner marks it Done or Not done and may add a note. ' +
      'kind "blocker": you are stuck and need something from the owner. Put what is stuck in "detail", what you tried in "tried", ' +
      'what you need in "needs" (access, fix, decision or skip), and optionally since when ("since") and which work waits ("blocks"). ' +
      'The owner can paste a solution, press "Access granted", or press "Skip it". ' +
      'Never put a secret in any field (no password, key, token or connection string): name the variable or file you need, not its value. ' +
      'Returns the item number. The owner\'s answer reaches you in your next prompt, and inbox_list shows it at any time.',
    inputSchema: {
      type: 'object',
      properties: {
        kind: { type: 'string', enum: ['question', 'task', 'blocker'] },
        title: { type: 'string', description: 'One short line the owner reads first.' },
        detail: {
          type: 'string',
          description: 'Plain words, no jargon: what is going on and what each outcome means for customers.',
        },
        options: {
          type: 'array',
          items: { type: 'string' },
          minItems: 2,
          maxItems: 4,
          description: 'Question only. Two to four short choices.',
        },
        recommended: {
          type: 'integer',
          minimum: 0,
          maximum: 3,
          description: 'Question only. The position of the recommended option; 0 is the first.',
        },
        command: { type: 'string', description: 'To-do only. The exact command or step the owner should run.' },
        tried: { type: 'string', description: 'Blocker only. What you already tried, in plain words.' },
        needs: {
          type: 'string',
          enum: ['access', 'fix', 'decision', 'skip'],
          description: 'Blocker only. What would unblock you. For access, name the variable or file, never its value.',
        },
        since: { type: 'string', description: 'Blocker only, optional. Since when it has been stuck, in plain words.' },
        blocks: { type: 'string', description: 'Blocker only, optional. Which work waits on this.' },
      },
      required: ['kind', 'title', 'detail'],
    },
  },
  {
    name: 'inbox_list',
    title: 'Inbox: list',
    description:
      'Read the owner\'s Inbox: the open items first, then the answered and closed ones with the owner\'s answers. ' +
      'Use it before you carry on with work that waits on the owner, to see whether they have answered. ' +
      'An answer also arrives once in your next prompt.',
    inputSchema: {
      type: 'object',
      properties: { status: { type: 'string', enum: ['all', 'open', 'answered', 'closed'], description: 'Default: all.' } },
    },
  },
  {
    name: 'inbox_close',
    title: 'Inbox: close',
    description:
      'Close an open Inbox item that no longer matters (the work changed, or you found the answer yourself). ' +
      'It stays in the list marked closed; nothing is deleted. Give a short note saying why. ' +
      'An item the owner already answered cannot be closed.',
    inputSchema: {
      type: 'object',
      properties: {
        id: { type: 'integer', description: 'The item number.' },
        note: { type: 'string', description: 'Why it no longer matters, in a few words.' },
      },
      required: ['id'],
    },
  },
] as const

// What this running copy of the module knows. A reload starts these over, which is harmless: the
// store is the truth, and a first look after a reload announces nothing.
let seenVersion = -1
let known = new Set<number>()
let ticker: Timer | undefined
/** Text the owner has typed but not sent, by the Input's key. A reload drops it. */
const drafts = new Map<string, string>()

/** Runs a step whose failure must not stop the ones after it. */
async function soft(step: () => Promise<unknown>): Promise<void> {
  try {
    await step()
  } catch {
    // The hook goes on without it.
  }
}

/** Shows `store` in the copies the drawings read and in the status line. */
async function show($: EngineInterface, store: InboxStore, version: number, isAnnounced: boolean): Promise<void> {
  const fresh = openItems(store.items).filter(i => !known.has(i.id))
  known = new Set(store.items.map(i => i.id))
  seenVersion = version
  await update($, items, () => store.items)
  $.ui.status(`Inbox: ${openItems(store.items).length}`)
  if (isAnnounced) {
    for (const i of fresh) $.ui.toast(`Inbox: new ${kindWord(i.kind)}: ${i.title}`)
  }
}

/** The stored inbox: an unknown shape reads as empty. */
async function load($: EngineInterface) {
  const held = await $.store.get(STORE_KEY, { isVersioned: true })
  const parsed = parseStore(held.value)
  return { store: parsed ?? emptyStore(), version: held.version, isDeclined: parsed === undefined && held.value !== undefined, raw: held.value }
}

/**
 * Reads the store, lets `fn` change it, and writes it back only if no other session wrote in
 * between (else reads again). A refusal from `fn` shows what the store holds now. The answer of
 * `fn` that hands back the same store writes nothing.
 */
async function change<T>(
  $: EngineInterface,
  fn: (store: InboxStore, now: number) => Checked<{ store: InboxStore; value: T }>,
): Promise<Checked<T>> {
  for (let attempt = 0; attempt < 5; attempt++) {
    const held = await load($)
    const r = fn(held.store, await $.clock.now())
    if (!r.ok) {
      await show($, held.store, held.version, true)
      return r
    }
    if (r.value.store === held.store) return { ok: true, value: r.value.value }
    // A value of a shape this code does not know is kept aside before it is written over.
    if (held.isDeclined) await $.store.set(DECLINED_KEY, held.raw)
    const wrote = await $.store.set(STORE_KEY, r.value.store, { ifVersion: held.version })
    if (wrote.isSet) {
      await show($, r.value.store, wrote.version, true)
      return { ok: true, value: r.value.value }
    }
  }
  return { ok: false, reason: 'The inbox is busy. Try again.' }
}

/** Picks up what another session stored: the copies, the status line, a toast for each new item. */
async function refresh($: EngineInterface): Promise<void> {
  const held = await load($)
  if (held.version !== seenVersion) await show($, held.store, held.version, true)
}

/** Opens the pane and notes whether any surface draws it; if none does, the band stands in. */
async function placePane($: EngineInterface): Promise<void> {
  const opened = await $.ui.open({ id: PANE, title: 'Inbox' })
  await update($, isPaneUnplaced, () => !opened.isPlaced)
}

/** The owner's answer from a button or a field. Said back in a toast when it cannot be taken. */
async function answer($: EngineInterface, id: number, a: InboxAnswer): Promise<void> {
  try {
    const r = await change($, (store, now) => {
      const checked = answerItem(store, id, a, now)
      return checked.ok ? { ok: true, value: { store: checked.value, value: undefined } } : checked
    })
    for (const key of ['other', 'note', 'solution']) drafts.delete(`${key}-${id}`)
    if (!r.ok) $.ui.toast(r.reason)
  } catch {
    $.ui.toast('The inbox could not save that answer. Try again.')
  }
}

type Els = ElementTable

const HEADING = { question: 'Question', task: 'To do', blocker: 'Blocked' } as const

/** One open item with the controls that answer it. The pane and the band draw the same card. */
function card({ Box, Text, Button, Input }: Els, $: EngineInterface, i: InboxItem) {
  const draft = (key: string) => drafts.get(key) ?? ''
  const field = (key: string, label: string, placeholder: string, submitLabel: string, onSubmit: (text: string) => unknown) => (
    <Input
      key={key}
      label={label}
      placeholder={placeholder}
      submitLabel={submitLabel}
      value={draft(key)}
      onInput={text => void drafts.set(key, text)}
      onSubmit={text => void onSubmit(text)}
    />
  )
  const send = (kind: 'other' | 'solution') => (text: string) =>
    text.trim() === '' ? $.ui.toast('Type your answer first.') : answer($, i.id, { kind, text: text.trim() })

  return (
    <Box flexDirection="column" marginBottom={1}>
      <Text bold>{`${HEADING[i.kind]} #${i.id}: ${i.title}`}</Text>
      {i.detail !== '' && <Text>{i.detail}</Text>}
      {blockerFacts(i).map(([label, text]) => (
        <Text>{`${label}: ${text}`}</Text>
      ))}
      {i.kind === 'task' && i.command !== '' && <Text dimColor>Run this:</Text>}
      {i.kind === 'task' && i.command !== '' && <Text mono>{i.command}</Text>}
      {i.options.map((o, n) => {
        const isRecommended = n === i.recommended
        return (
          <Button
            key={`option-${i.id}-${n}`}
            label={`${optionLabel(n, o)}${isRecommended ? ' (recommended)' : ''}`}
            variant={isRecommended ? 'primary' : 'secondary'}
            onPress={() => answer($, i.id, { kind: 'option', index: n, label: o })}
          />
        )
      })}
      {i.kind === 'question' && field(`other-${i.id}`, 'Other:', 'Type your own answer, then press Enter', 'send', send('other'))}
      {i.kind === 'task' && (
        <Box flexDirection="row" gap={1}>
          <Button
            key={`done-${i.id}`}
            label="Done"
            variant="primary"
            onPress={() => answer($, i.id, { kind: 'done', note: draft(`note-${i.id}`).trim() })}
          />
          <Button
            key={`not-done-${i.id}`}
            label="Not done"
            variant="secondary"
            onPress={() => answer($, i.id, { kind: 'not-done', note: draft(`note-${i.id}`).trim() })}
          />
        </Box>
      )}
      {i.kind === 'task' &&
        field(`note-${i.id}`, 'Note:', 'Optional. Then press Done or Not done', 'keep', text => drafts.set(`note-${i.id}`, text))}
      {i.kind === 'blocker' &&
        field(
          `solution-${i.id}`,
          'Your answer:',
          'Paste the fix or the steps. No passwords or keys: say where to find them.',
          'send',
          send('solution'),
        )}
      {i.kind === 'blocker' && (
        <Box flexDirection="row" gap={1}>
          <Button key={`access-${i.id}`} label="Access granted" variant="primary" onPress={() => answer($, i.id, { kind: 'access-granted' })} />
          <Button key={`skip-${i.id}`} label="Skip it" variant="secondary" onPress={() => answer($, i.id, { kind: 'skipped' })} />
        </Box>
      )}
    </Box>
  )
}

const settledLine = (i: InboxItem): string =>
  i.status === 'closed'
    ? `#${i.id} ${i.title}: closed by the lead${i.closeNote === '' ? '' : `, ${i.closeNote}`}`
    : `#${i.id} ${i.title}: ${i.answer === null ? 'answered' : describeAnswer(i.answer)}`

/** The text of a tool's input, as the lead gave it. */
const fields = (e: object): Record<string, unknown> => e as Record<string, unknown>

async function runTool($: EngineInterface, tool: string, input: Record<string, unknown>): Promise<string> {
  if (tool === ADD) {
    const checked = checkNewItem(input)
    if (!checked.ok) return `Not added: ${checked.reason}`
    const r = await change($, (store, now) => {
      const added = addItem(store, checked.value, now)
      return { ok: true, value: { store: added.store, value: added.id } }
    })
    if (!r.ok) return `Not added: ${r.reason}`
    return `Added ${kindWord(checked.value.kind)} as item ${r.value}. It stays in the owner's Inbox until they answer; their answer will reach you in your next prompt, and inbox_list shows it.`
  }
  if (tool === LIST) {
    const status = input.status
    const filter = status === 'open' || status === 'answered' || status === 'closed' ? status : 'all'
    return formatList((await load($)).store.items, filter)
  }
  const id = Number(input.id)
  const note = typeof input.note === 'string' ? input.note : ''
  if (!Number.isInteger(id)) return 'Not closed: give the item number as "id".'
  const r = await change($, (store, now) => {
    const closed = closeItem(store, id, note, now)
    return closed.ok ? { ok: true, value: { store: closed.value, value: undefined } } : closed
  })
  return r.ok ? `Closed item ${id}. It stays in the list, marked closed.` : `Not closed: ${r.reason}`
}

export const register: Register = on => {
  on('session.start', async ($, e, next) => {
    for (const spec of TOOLS) await soft(() => $.tool.register({ ...spec, isDeferred: false }))
    await soft(() =>
      $.command.register({ name: 'inbox', description: 'Open the inbox: questions and to-dos waiting for you' }),
    )
    await soft(async () => {
      const held = await load($)
      known = new Set()
      await show($, held.store, held.version, false)
    })
    ticker?.cancel()
    ticker = $.clock.every(POLL_MS, () => void soft(() => refresh($)))
    await soft(() => placePane($))

    return next(e)
  })

  on('session.attach', async ($, e, next) => {
    await soft(() => placePane($))

    return next(e)
  })

  on('command.run', { command: 'inbox' }, async $ => {
    await soft(() => placePane($))
    const open = openItems((await load($)).store.items).length

    return { text: `Inbox opened. ${open} waiting for you.` }
  })

  // The lead's three tools are answered here, ahead of the permission check: they only touch the
  // inbox, and a prompt for each post would be one more thing for the owner to answer.
  on('tool.call', { tool: [ADD, LIST, CLOSE] }, async ($, e) => ({
    result: await runTool($, e.tool, fields(e)),
  })).catch(() => ({ result: 'The inbox could not do that. Try again.' }))

  // The answers the owner gave since the last compose go in once, and are marked seen on the next.
  on('prompt.compose', async ($, e, next) => {
    const r = await next(e)
    try {
      const done = await change($, store => {
        const d = deliver(store)
        return { ok: true, value: { store: d.store, value: d.answered } }
      })
      if (!done.ok || done.value.length === 0) return r
      return { sections: [...r.sections, { id: SECTION, text: formatDelivery(done.value), scope: 'session' }] }
    } catch {
      return r
    }
  })

  on('ui.render', { component: 'Pane', requestId: PANE }, async ($, e) => {
    const els = $.ui.resolve(e)
    const { Box, Text, Button } = els
    const list = await read($, items)
    const isShowing = await read($, isShowingAnswered)
    const open = openItems(list)
    const settled = settledItems(list)

    // A pane that is being drawn is placed: the band has nothing left to stand in for.
    if (await read($, isPaneUnplaced)) $.clock.after(0, () => void soft(() => update($, isPaneUnplaced, () => false)))

    return (
      <Box flexDirection="column">
        <Text bold>{open.length === 0 ? 'Nothing is waiting for you.' : `${open.length} waiting for you`}</Text>
        {open.map(i => card(els, $, i))}
        {settled.length > 0 && (
          <Button
            key="answered-toggle"
            label={`Answered (${settled.length}) - ${isShowing ? 'hide' : 'show'}`}
            plain
            onPress={() => update($, isShowingAnswered, shown => !shown)}
          />
        )}
        {isShowing && settled.map(i => <Text dimColor>{settledLine(i)}</Text>)}
      </Box>
    )
  })

  // Where no surface draws the pane (not known until one attaches), the band above the prompt
  // carries the newest open item, with the same buttons. The pane and the band are never both up.
  on('ui.render', { component: 'AbovePrompt' }, async ($, e, next) => {
    const open = openItems(await read($, items))
    if (e.props.hasSurvey || open.length === 0 || !(await read($, isPaneUnplaced))) return next(e)

    const els = $.ui.resolve(e)
    const { Box, Text } = els
    const [newest] = open

    return (
      <Box flexDirection="column">
        {newest !== undefined && card(els, $, newest)}
        {open.length > 1 && <Text dimColor>{`${open.length - 1} more waiting. Answer this one to see the next.`}</Text>}
      </Box>
    )
  })
}
