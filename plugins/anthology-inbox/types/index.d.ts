// The values the inbox keeps. `InboxStore` is what `$.store` holds under the key `inbox` and
// outlives the session; `PluginState` is the session's copy the panes draw from.

/** `blocker`: the lead is stuck and says what it needs from the owner to go on. */
export type InboxKind = 'question' | 'task' | 'blocker'

/** What a blocker needs: access, a fix, a decision, or the owner's OK to skip the work. */
export type InboxNeed = 'access' | 'fix' | 'decision' | 'skip'

/** `closed`: the lead withdrew the item. An item is never deleted. */
export type InboxStatus = 'open' | 'answered' | 'closed'

export type InboxAnswer =
  | { kind: 'option'; index: number; label: string }
  | { kind: 'other'; text: string }
  | { kind: 'done'; note: string }
  | { kind: 'not-done'; note: string }
  | { kind: 'solution'; text: string }
  | { kind: 'access-granted' }
  | { kind: 'skipped' }

/**
 * Whether the answer has reached the lead's prompt. `pending`: not yet. `injected`: the next
 * `prompt.compose` after the answer added it once. `seen`: the compose after that dropped it.
 * `none`: nothing to deliver (open or closed item).
 */
export type InboxDelivery = 'none' | 'pending' | 'injected' | 'seen'

export type InboxItem = {
  /** Counts up from 1 and is never reused. */
  id: number
  kind: InboxKind
  title: string
  /** Plain-language detail. Blocker: what is stuck. */
  detail: string
  /** Question: two to four choices. Task: empty. */
  options: string[]
  /** Question: index into `options` of the recommended choice. Task: null. */
  recommended: number | null
  /** Task: the command text. Otherwise empty. */
  command: string
  /** Blocker: what was tried. Otherwise empty. */
  tried: string
  /** Blocker: what is needed. Otherwise null. */
  needs: InboxNeed | null
  /** Blocker: since when, in the lead's own words (optional). Otherwise empty. */
  since: string
  /** Blocker: which work waits on this (optional). Otherwise empty. */
  blocks: string
  status: InboxStatus
  /** Milliseconds since the epoch, UTC. */
  createdAt: number
  /** Milliseconds since the epoch, UTC; null until answered or closed. */
  closedAt: number | null
  answer: InboxAnswer | null
  /** The lead's reason, when it closed the item. */
  closeNote: string
  delivery: InboxDelivery
}

export type InboxStore = {
  /** Stored shape version. A value with another one is declined. */
  v: 1
  /** The id the next item gets. */
  nextId: number
  items: InboxItem[]
}

declare module 'claude-code' {
  interface PluginState {
    'anthology-inbox': {
      /** A copy of the stored items, kept so a drawing that reads it is redrawn on a change. */
      items: Shaped<InboxItem[]>
      isShowingAnswered: boolean
      /** True while the pane is not drawn on any surface: the band above the prompt stands in. */
      isPaneUnplaced: boolean
    }
  }
}
