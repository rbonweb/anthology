// Quiet check (session audit 2, task I1). The lead arms a recurring "check, and when nothing changed
// send no message at all" prompt (large-builds, Long runs). Written only in a prompt, that rule
// failed: 49 of 64 checks in one project still started a lead turn that said "nothing changed", at
// about a million cache-read tokens each. This part of the shared `prompt.submit` hook (index.ts
// registers the event once and hands `e` to each feature) does the test in code: it drops a
// scheduled check prompt, with `{ drop }`, when what the check watches is the same as at the last
// check. A dropped prompt never enters the session, so no turn starts and nothing is said.
//
// A check prompt is one the engine stamps `scheduled-trigger` (CronCreate, ScheduleWakeup, /loop)
// whose text holds both "nothing changed" and "no message". A prompt the person typed, a task
// notification or a scheduled prompt that is not such a check is never touched.
//
// What the check watches, hashed into one fingerprint kept in `$.state` (key `check`):
//   - the agents that hold a slot (id and status);
//   - the open PRs, read with `gh pr list`: head, merge state, review decision and each check result;
//   - the newest SDD ledger's last line (`.superpowers/sdd/<folder>/progress.md`), when there is one.
// The first check, and any check whose fingerprint differs, enters and records its fingerprint.
//
// It fails open. A `gh` that is missing, fails, times out or prints something else, or any other
// error, leaves the prompt as it is (it enters, nothing is recorded): news the mod cannot see is
// never hidden. Background shell jobs have no API for a mod, so they are not in the fingerprint; a
// job that ends sends its own notification, which is a different origin and always enters.
//
// Off: ANTHOLOGY_CHECK_GATE=0 turns this off, ANTHOLOGY_MODS=0 turns every anthology mod off, and
// an embedded host is left alone (isEmbeddedHost).
import type { EngineInterface, PromptSubmitInput } from 'claude-code'
import { isEmbeddedHost } from './delegation.ts'
import { newestLedger } from './nudge.ts'
import { modsOff, onAbsolutePath } from './util.ts'

const last = { plugin: 'anthology', key: 'check' } as const

/** `gh pr list` may take a while on a slow link; a `$` call's time is not the hook's budget. */
const GH_TIMEOUT_MS = 15_000
const MAX_PRS = 100
/** The most `gh` files on the PATH tried (one that cannot start is passed over for the next). */
const MAX_GHS = 3
const BUSY: ReadonlySet<string> = new Set(['pending', 'running', 'waiting'])

const NOTHING_CHANGED = /\bnothing (?:has |is )?(?:changed|new)\b/i
const NO_MESSAGE = /\bno message\b/i

export const DROP_REASON = 'Anthology: scheduled check skipped, nothing changed since the last one.'

/** Whether the prompt is the lead's recurring check: scheduled by the engine and worded as one. */
function isCheckPrompt(e: PromptSubmitInput): boolean {
  return e.origin.kind === 'scheduled-trigger' && NOTHING_CHANGED.test(e.text) && NO_MESSAGE.test(e.text)
}

/** A 53-bit hash of `text` (cyrb53), as hex. A match is the only thing it is used for. */
function hash(text: string): string {
  let h1 = 0xdeadbeef
  let h2 = 0x41c6ce57
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i)
    h1 = Math.imul(h1 ^ c, 2654435761)
    h2 = Math.imul(h2 ^ c, 1597334677)
  }
  h1 = Math.imul(h1 ^ (h1 >>> 16), 2246822507) ^ Math.imul(h2 ^ (h2 >>> 13), 3266489909)
  h2 = Math.imul(h2 ^ (h2 >>> 16), 2246822507) ^ Math.imul(h1 ^ (h1 >>> 13), 3266489909)
  return (4294967296 * (2097151 & h2) + (h1 >>> 0)).toString(16)
}

const text = (v: unknown): string => (typeof v === 'string' ? v : '')

/** One PR as a single line, its checks sorted so the order `gh` lists them in does not matter. */
function prLine(pr: unknown): string {
  const p = (typeof pr === 'object' && pr !== null ? pr : {}) as Record<string, unknown>
  const checks = (Array.isArray(p.statusCheckRollup) ? p.statusCheckRollup : [])
    .map(c => {
      const r = (typeof c === 'object' && c !== null ? c : {}) as Record<string, unknown>
      return `${text(r.name) || text(r.context)}=${text(r.status)}/${text(r.conclusion)}/${text(r.state)}`
    })
    .sort()
  return [String(p.number), text(p.headRefOid), text(p.mergeable), text(p.reviewDecision), ...checks].join(' ')
}

/**
 * The open PRs as sorted lines, or undefined when `gh` cannot say: not on the PATH, it cannot start,
 * times out, exits non-zero, cuts its output or prints anything but a JSON list. It is looked up on
 * the absolute PATH entries only, so a repo cannot plant one (util.ts onAbsolutePath).
 */
async function openPrs($: EngineInterface): Promise<string | undefined> {
  const gh = await onAbsolutePath($, 'gh')
  for (const bin of gh.bins.slice(0, MAX_GHS)) {
    try {
      const run = await $.process.run(
        [
          bin, 'pr', 'list', '--state', 'open', '--limit', String(MAX_PRS),
          '--json', 'number,headRefOid,mergeable,reviewDecision,statusCheckRollup',
        ],
        {
          cwd: await $.session.cwd(),
          timeoutMs: GH_TIMEOUT_MS,
          env: { PATH: gh.path, GH_PROMPT_DISABLED: '1', GH_NO_UPDATE_NOTIFIER: '1', NO_COLOR: '1' },
        },
      )
      if (run.exitCode !== 0 || run.isStdoutTruncated) return undefined
      const list: unknown = JSON.parse(run.stdout)
      return Array.isArray(list) ? list.map(prLine).sort().join('\n') : undefined
    } catch {
      // cannot start, timed out or not JSON: the next one on the PATH, then nothing
    }
  }
  return undefined
}

/** The last non-empty line of the newest ledger under `.superpowers/sdd`, or '' when there is none. */
async function ledgerTail($: EngineInterface): Promise<string> {
  const root = (await $.session.root()).replace(/\/+$/, '')
  const sdd = `${root}/.superpowers/sdd`
  if (!(await $.fs.exists(sdd))) return ''
  const ledger = await newestLedger($, sdd)
  if (ledger === undefined) return ''
  const lines = (await $.fs.read(ledger.path)).split('\n').filter(l => l.trim() !== '')
  return `${ledger.path}\n${lines[lines.length - 1] ?? ''}`
}

/** The fingerprint of what a check watches, or undefined when part of it cannot be read. */
async function fingerprint($: EngineInterface): Promise<string | undefined> {
  const prs = await openPrs($)
  if (prs === undefined) return undefined
  const agents = (await $.agent.list())
    .filter(a => BUSY.has(a.status))
    .map(a => `${a.id}=${a.status}`)
    .sort()
  return hash(`agents\n${agents.join('\n')}\nprs\n${prs}\nledger\n${await ledgerTail($)}`)
}

/**
 * This feature's part of the one `prompt.submit` hook: the reason to drop the prompt with, or
 * undefined to let it go on. It may throw: index.ts then lets the prompt go on.
 */
export async function quietCheck($: EngineInterface, e: PromptSubmitInput): Promise<string | undefined> {
  if (!isCheckPrompt(e)) return undefined
  if ((await modsOff($)) || (await $.env.get('ANTHOLOGY_CHECK_GATE')) === '0' || (await isEmbeddedHost($))) return undefined

  const now = await fingerprint($)
  if (now === undefined) return undefined
  const { value: before, version } = await $.state.get(last)
  if (before?.fingerprint === now) return DROP_REASON
  // Compare and set: of two checks that arrive together, the one that loses the race looks again.
  const set = await $.state.set(last, { fingerprint: now, at: await $.clock.now() }, { ifVersion: version })
  if (!set.isSet && (await $.state.get(last)).value?.fingerprint === now) return DROP_REASON
  return undefined
}
