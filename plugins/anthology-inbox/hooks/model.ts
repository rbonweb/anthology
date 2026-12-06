// The inbox's rules, with no engine in them: what a stored value must look like, what an item
// the lead posts must hold, how an answer or a close changes the list, and the plain text the lead
// reads. register.tsx wires these to the store, the tools and the panes.
import type { InboxAnswer, InboxDelivery, InboxItem, InboxNeed, InboxStore } from '../types'

export const STORE_KEY = 'inbox'
/** Where a stored value of another shape is kept before the inbox writes over it. */
export const DECLINED_KEY = 'inbox-declined'
export const LETTERS = ['A', 'B', 'C', 'D'] as const

export const emptyStore = (): InboxStore => ({ v: 1, nextId: 1, items: [] })

const isRecord = (x: unknown): x is Record<string, unknown> => typeof x === 'object' && x !== null && !Array.isArray(x)

const isAnswer = (x: unknown): x is InboxAnswer => {
  if (!isRecord(x)) return false
  switch (x.kind) {
    case 'option':
      return Number.isInteger(x.index) && typeof x.label === 'string'
    case 'other':
      return typeof x.text === 'string'
    case 'done':
    case 'not-done':
      return typeof x.note === 'string'
    case 'solution':
      return typeof x.text === 'string'
    case 'access-granted':
    case 'skipped':
      return true
    default:
      return false
  }
}

/** What a blocker can need, and how it reads to the owner. */
export const NEEDS: Record<InboxNeed, string> = {
  access: 'access',
  fix: 'a fix',
  decision: 'a decision',
  skip: 'your OK to skip it',
}

const isNeed = (x: unknown): x is InboxNeed => typeof x === 'string' && Object.hasOwn(NEEDS, x)

const isItem = (x: unknown): x is InboxItem =>
  isRecord(x) &&
  Number.isInteger(x.id) &&
  (x.kind === 'question' || x.kind === 'task' || x.kind === 'blocker') &&
  typeof x.title === 'string' &&
  typeof x.detail === 'string' &&
  Array.isArray(x.options) &&
  x.options.every(o => typeof o === 'string') &&
  (x.recommended === null || Number.isInteger(x.recommended)) &&
  typeof x.command === 'string' &&
  typeof x.tried === 'string' &&
  (x.needs === null || isNeed(x.needs)) &&
  typeof x.since === 'string' &&
  typeof x.blocks === 'string' &&
  (x.status === 'open' || x.status === 'answered' || x.status === 'closed') &&
  typeof x.createdAt === 'number' &&
  (x.closedAt === null || typeof x.closedAt === 'number') &&
  (x.answer === null || isAnswer(x.answer)) &&
  typeof x.closeNote === 'string' &&
  ['none', 'pending', 'injected', 'seen'].includes(x.delivery as InboxDelivery)

/** The stored value if this code knows its shape, else undefined: it is declined, never guessed at. */
export function parseStore(raw: unknown): InboxStore | undefined {
  if (!isRecord(raw) || raw.v !== 1) return undefined
  if (!Number.isInteger(raw.nextId) || !Array.isArray(raw.items) || !raw.items.every(isItem)) return undefined
  return { v: 1, nextId: raw.nextId as number, items: raw.items }
}

export type Failure = { ok: false; reason: string }
export type Checked<T> = { ok: true; value: T } | Failure
const fail = (reason: string): Failure => ({ ok: false, reason })

const text = (x: unknown): string | undefined => (typeof x === 'string' ? x.trim() : undefined)

export type NewItem = Omit<InboxItem, 'id' | 'status' | 'createdAt' | 'closedAt' | 'answer' | 'closeNote' | 'delivery'>

/** The fields only a blocker uses, empty on the other kinds. */
const NO_BLOCKER = { tried: '', needs: null, since: '', blocks: '' } as const

/** What `inbox_add` was given, held to the rules; the reason is written for the lead to fix. */
export function checkNewItem(input: Record<string, unknown>): Checked<NewItem> {
  const title = text(input.title)
  if (title === undefined || title === '') return fail('give the item a title.')
  const detail = input.detail === undefined ? '' : text(input.detail)
  if (detail === undefined) return fail('detail must be text.')
  const hasOptions = input.options !== undefined && !(Array.isArray(input.options) && input.options.length === 0)

  if (input.kind === 'task') {
    if (hasOptions) return fail('a to-do takes no options. Use kind "question" to offer choices.')
    const command = input.command === undefined ? '' : text(input.command)
    if (command === undefined) return fail('command must be text.')
    return { ok: true, value: { kind: 'task', title, detail, options: [], recommended: null, command, ...NO_BLOCKER } }
  }

  if (input.kind === 'blocker') {
    if (hasOptions) return fail('a blocker takes no options. Use kind "question" to offer choices.')
    if (detail === '') return fail('say in "detail" what is stuck.')
    const tried = text(input.tried)
    if (tried === undefined || tried === '') return fail('say in "tried" what was tried.')
    if (!isNeed(input.needs)) return fail(`"needs" must be one of: ${Object.keys(NEEDS).join(', ')}.`)
    const since = input.since === undefined ? '' : text(input.since)
    const blocks = input.blocks === undefined ? '' : text(input.blocks)
    if (since === undefined || blocks === undefined) return fail('"since" and "blocks" must be text.')
    const value: NewItem = { kind: 'blocker', title, detail, options: [], recommended: null, command: '', tried, needs: input.needs, since, blocks }
    return { ok: true, value }
  }

  if (input.kind !== 'question') return fail('kind must be "question", "task" or "blocker".')
  const raw = input.options
  const options = Array.isArray(raw) ? raw.map(text) : []
  if (options.length < 2 || options.length > 4) return fail('a question needs 2 to 4 options.')
  if (!options.every((o): o is string => o !== undefined && o !== '')) return fail('every option needs text.')
  const recommended = input.recommended
  if (typeof recommended !== 'number' || !Number.isInteger(recommended) || recommended < 0 || recommended >= options.length) {
    return fail(`recommended must be the position of one option, from 0 to ${options.length - 1}.`)
  }
  return { ok: true, value: { kind: 'question', title, detail, options, recommended, command: '', ...NO_BLOCKER } }
}

/** The next id and the new item, open. */
export function addItem(store: InboxStore, item: NewItem, now: number): { store: InboxStore; id: number } {
  const id = store.nextId
  const full: InboxItem = {
    ...item,
    id,
    status: 'open',
    createdAt: now,
    closedAt: null,
    answer: null,
    closeNote: '',
    delivery: 'none',
  }
  return { store: { ...store, nextId: id + 1, items: [...store.items, full] }, id }
}

/**
 * The owner's answer on an open item. It must fit the kind: an option or own words for a question,
 * Done or Not done for a to-do, a pasted solution, access granted or skip for a blocker. The answer
 * waits (`pending`) to be added to the lead's next prompt.
 */
export function answerItem(store: InboxStore, id: number, answer: InboxAnswer, now: number): Checked<InboxStore> {
  const item = store.items.find(i => i.id === id)
  if (item === undefined) return fail(`No item ${id}.`)
  if (item.status !== 'open') return fail(`Item ${id} is already ${item.status}.`)
  const fits = {
    question: answer.kind === 'other' || (answer.kind === 'option' && item.options[answer.index] !== undefined),
    task: answer.kind === 'done' || answer.kind === 'not-done',
    blocker: answer.kind === 'solution' || answer.kind === 'access-granted' || answer.kind === 'skipped',
  }[item.kind]
  if (!fits) return fail(`That answer does not fit item ${id}.`)
  const next: InboxItem = { ...item, status: 'answered', closedAt: now, answer, delivery: 'pending' }
  return { ok: true, value: { ...store, items: store.items.map(i => (i.id === id ? next : i)) } }
}

/** The lead withdraws an open item. It stays in the list; nothing is delivered for it. */
export function closeItem(store: InboxStore, id: number, note: string, now: number): Checked<InboxStore> {
  const item = store.items.find(i => i.id === id)
  if (item === undefined) return fail(`No item ${id}.`)
  if (item.status !== 'open') return fail(`Item ${id} is already ${item.status}.`)
  const next: InboxItem = { ...item, status: 'closed', closedAt: now, closeNote: note.trim() }
  return { ok: true, value: { ...store, items: store.items.map(i => (i.id === id ? next : i)) } }
}

/**
 * One compose of the system prompt. Answers still `pending` are returned to be written in and move
 * to `injected`; answers already `injected` move to `seen` and are not written again.
 */
export function deliver(store: InboxStore): { store: InboxStore; answered: InboxItem[] } {
  const answered = store.items.filter(i => i.delivery === 'pending')
  if (answered.length === 0 && !store.items.some(i => i.delivery === 'injected')) return { store, answered }
  const items = store.items.map((i): InboxItem => {
    if (i.delivery === 'pending') return { ...i, delivery: 'injected' }
    if (i.delivery === 'injected') return { ...i, delivery: 'seen' }
    return i
  })
  return { store: { ...store, items }, answered }
}

export const openItems = (items: readonly InboxItem[]): InboxItem[] =>
  items.filter(i => i.status === 'open').sort((a, b) => b.id - a.id)

export const settledItems = (items: readonly InboxItem[]): InboxItem[] =>
  items.filter(i => i.status !== 'open').sort((a, b) => b.id - a.id)

export const optionLabel = (index: number, option: string): string => `${LETTERS[index] ?? String(index + 1)}) ${option}`

/** The owner's answer in a short line, for the pane and the list. */
export function describeAnswer(a: InboxAnswer): string {
  switch (a.kind) {
    case 'option':
      return `option ${LETTERS[a.index] ?? a.index + 1}, ${a.label}`
    case 'other':
      return `own words: ${a.text}`
    case 'done':
      return a.note === '' ? 'Done.' : `Done. Note: ${a.note}`
    case 'not-done':
      return a.note === '' ? 'Not done.' : `Not done. Note: ${a.note}`
    case 'solution':
      return `solution: ${a.text}`
    case 'access-granted':
      return 'access granted'
    case 'skipped':
      return SKIPPED
  }
}

const SKIPPED = 'skip it, do not wait for this'

/** What a kind is called in a toast and a heading. */
export const kindWord = (kind: InboxItem['kind']): string => ({ question: 'question', task: 'to-do', blocker: 'blocker' })[kind]

/** The facts a blocker adds to its card, as label and text, for the list and the panes. */
export function blockerFacts(i: InboxItem): [label: string, text: string][] {
  if (i.kind !== 'blocker') return []
  const facts: [string, string][] = [['Tried', i.tried], ['Needs', i.needs === null ? '' : NEEDS[i.needs]]]
  if (i.since !== '') facts.push(['Stuck since', i.since])
  if (i.blocks !== '') facts.push(['Waiting on this', i.blocks])
  return facts.filter(([, text]) => text !== '')
}

function describeItem(i: InboxItem): string[] {
  const lines = [`#${i.id} [${i.kind}, ${i.status}] ${i.title}`]
  if (i.detail !== '') lines.push(`  ${i.detail}`)
  for (const [label, text] of blockerFacts(i)) lines.push(`  ${label}: ${text}`)
  if (i.command !== '') lines.push(`  Command: ${i.command}`)
  i.options.forEach((o, n) => lines.push(`  ${optionLabel(n, o)}${n === i.recommended ? ' (recommended)' : ''}`))
  if (i.answer !== null) lines.push(`  Answer: ${describeAnswer(i.answer)}`)
  if (i.status === 'closed') lines.push(`  Closed by the lead${i.closeNote === '' ? '.' : `: ${i.closeNote}`}`)
  return lines
}

/** What `inbox_list` tells the lead: open items first, then the answered and closed ones, newest first. */
export function formatList(items: readonly InboxItem[], filter: 'all' | InboxItem['status']): string {
  const shown = [...openItems(items), ...settledItems(items)].filter(i => filter === 'all' || i.status === filter)
  if (shown.length === 0) return 'The inbox is empty.'
  const count = (s: InboxItem['status']) => items.filter(i => i.status === s).length
  const head = `Inbox: ${count('open')} open, ${count('answered')} answered, ${count('closed')} closed.`
  return [head, ...shown.flatMap(describeItem)].join('\n')
}

/** The lines written into the lead's prompt for answers the owner gave since. */
export function formatDelivery(answered: readonly InboxItem[]): string {
  const lines = answered.flatMap(i => {
    const a = i.answer
    if (a === null) return []
    return [`Owner answered inbox item ${i.id}: ${describeDelivered(a)}`, `  Item: ${i.title}`]
  })
  return ['The owner answered these inbox items. Act on them; no need to ask again.', ...lines].join('\n')
}

function describeDelivered(a: InboxAnswer): string {
  switch (a.kind) {
    case 'other':
      return `own words: "${a.text}"`
    case 'done':
      return a.note === '' ? 'Done' : `Done / note: ${a.note}`
    case 'not-done':
      return a.note === '' ? 'Not done' : `Not done / note: ${a.note}`
    case 'option':
      return `option ${LETTERS[a.index] ?? a.index + 1} (${a.label})`
    case 'solution':
      return `solution: "${a.text}"`
    case 'access-granted':
      return 'access granted'
    case 'skipped':
      return SKIPPED
  }
}
