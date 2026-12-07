// Owner inbox (docs/inbox.md). What needs the owner lives as Markdown files under
// `<repo>/.anthology/inbox/`; the owner answers them in the VS Code extension or with
// `anthology inbox answer`. This part of the shared `prompt.submit` hook (index.ts registers the
// event once and hands `e` to each feature) gives the lead the answers it has not seen: it asks
// `anthology inbox hook`, which prints one line per new answer, marks each seen and so says it
// once. The text rides beside the prompt as context. The binary speaks only for a repo approved in
// /anthology:setup.
//
// A repo with no inbox folder costs one `$.fs.exists`: no process starts. A prompt the lead's own
// turn comes from (the owner, a scheduled check, an agent's finished task) counts; another origin
// (a peer, a plugin) does not, so a helper never takes the answer. It fails open: an error or a
// missing binary leaves the prompt as it was.
//
// Off: ANTHOLOGY_MODS=0 turns every anthology mod off, and an embedded host is left alone.
import type { EngineInterface, PromptSubmitInput } from 'claude-code'
import { isEmbeddedHost } from './delegation.ts'
import { modsOff, runAnthology } from './util.ts'

const LEAD_ORIGINS: ReadonlySet<string> = new Set([
  'composer', 'bridge', 'sdk', 'channel', 'slack-ping', 'unclassified', 'scheduled-trigger', 'task-notification',
])

const TIMEOUT_MS = 5_000

/**
 * This feature's part of the one `prompt.submit` hook: the answers to give the lead as context, or
 * undefined. It may throw: index.ts then lets the prompt go on as it was.
 */
export async function inboxPrompt($: EngineInterface, e: PromptSubmitInput): Promise<string | undefined> {
  if (!LEAD_ORIGINS.has(e.origin.kind)) return undefined
  if ((await modsOff($)) || (await isEmbeddedHost($))) return undefined
  const root = (await $.session.root()).replace(/\/+$/, '')
  if (!(await $.fs.exists(`${root}/.anthology/inbox`))) return undefined
  const run = await runAnthology($, ['inbox', 'hook', '--cwd', root], '', TIMEOUT_MS)
  if (run === undefined || run.exitCode !== 0 || run.isStdoutTruncated) return undefined
  const text = run.stdout.trim()
  return text === '' ? undefined : text
}
