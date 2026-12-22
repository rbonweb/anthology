// Automatic after-work check (post-release mods design §4). When a writing anthology agent
// reports to the lead, string checks name what the report does not say, and the findings are
// appended below the agent's own text, which is never rewritten or cut. No model call and no
// spawned agent: the check reads the report, plus at most one `git status` (see worktreeState),
// one `git rev-parse` of the lead's HEAD (see leadHead) and one `anthology slop check` (see
// slopGaps).
//
// A block is raised only by a real gap, so that a block is worth reading:
//   - no commit (a sha next to commit or HEAD wording, a lettered sha, or the word "committed");
//   - no test evidence (a test word, with "not run" and "skipped" counted as none);
//   - attribution lines in the report;
//   - uncommitted files in the agent's own worktree (from git);
//   - AI tells, and slop waivers or ignore regions, in the agent's changes (from `anthology slop
//     check --since`, see slopGaps). This finds text a PreToolUse gate never saw, as files written
//     through the shell.
// Two items are reminders, never gaps. They ride in a block a gap raised and never raise one:
//   - the project map, when the report names a new, removed or renamed piece and does not deal
//     with the map (a map line for the lead to apply, updated it, "map not needed", or "no map" /
//     "map is missing" when the map file is really absent in the agent's folder, which
//     `$.fs.exists` tells);
//   - leftovers, when the report starts containers, volumes or temp files and does not say they
//     were removed. Never for the docs-writer.
// A report with no gap is delivered as written, with no block.
// The commit and test gaps do not apply when every path the report edited is outside a git repo
// (see editsOnlyOutsideRepo): a settings file in the home folder has nothing to commit or test.
// They are news only when git does not answer them: an agent whose own linked worktree is clean,
// and whose report names no path outside it, has nothing left to commit; one whose clean worktree is
// still at the lead's HEAD changed nothing, so it has nothing to test either (a diagnosis, a review,
// a proposal). A notice costs the lead a turn.
//
// Off: ANTHOLOGY_AFTERWORK=0 turns this check off, ANTHOLOGY_MODS=0 turns every anthology mod off,
// and ANTHOLOGY_SLOP_GATE=0 turns off its slop part (and the slop gate itself).
import type { AgentReportInput, AgentReportResult, EngineInterface, ProcessRunResult } from 'claude-code'
import { modsOff, onAbsolutePath, runAnthology } from './util.ts'

/** The agent types that write, as `agent.report` names them. Reviewer and scout only read. */
const WRITERS: ReadonlySet<string> = new Set([
  'anthology:implementer',
  'anthology:debugger',
  'anthology:docs-writer',
  'anthology:ui-designer',
  'anthology:code-simplifier',
])

/** The one git call must end well inside the hook's 10 s budget. */
const GIT_TIMEOUT_MS = 2000

/** The most gits on the PATH tried when one cannot start: 3 x 2 s stays inside the 10 s budget. */
const MAX_GITS = 3

/** The most folders mapIsThere looks in, from the agent's cwd upward. */
const MAX_WALK = 32

/** Reading the lead's HEAD, and the `anthology slop check` run (see slopGaps), each killed after this. */
const REV_TIMEOUT_MS = 1500
const SLOP_TIMEOUT_MS = 4000

// Commit. A lettered sha stands alone; an all-digit one only beside commit, HEAD or sha wording.
const SHA = /\b(?=[0-9a-f]*[0-9])(?=[0-9a-f]*[a-f])[0-9a-f]{7,40}\b/
const SHA_WORDED = /\b(?:commit(?:ted)?|head|sha)\b[^\n]{0,20}?\b[0-9a-f]{7,40}\b/i
const NOT_COMMITTED = /\b(?:not|never|nothing|no)\s+committed\b/gi
const COMMITTED = /\bcommitted\b/i

// Test evidence: any way a report says it checked its work, not only a test word. A research, docs
// or UI report has no test run, but it says "verified", "hash matched", "curl 200", "screenshot
// checked". The bare nouns "check" and "verification" are not evidence (a report heading or a
// feature name), the past tense is. The negations are cut out first, so word order does not matter.
const TESTED = new RegExp(
  [
    // a test or a checker by name
    String.raw`\b(?:tests?|tested|testing|pytest|jest|vitest|clippy|lint\w*|tsc|validat\w+)\b`,
    // the act of checking, run or compared
    String.raw`\b(?:verif(?:y|ied|ies|ying)|checked|confirmed|compared|re-?ran|ran|re-?run|smoke)\b`,
    // a hash, checksum or digest that matched, in either order
    String.raw`\b(?:hash\w*|checksums?|sha-?\d+|digests?)\b[^.\n]{0,40}\b(?:match\w*|equal|identical|agree\w*|check\w*|compar\w*|ok)\b`,
    String.raw`\b(?:match(?:ed|es)|identical)\b[^.\n]{0,40}\b(?:hash\w*|checksums?|sha-?\d+|digests?)\b`,
    // a service answered: curl with a status, HTTP 200, status code 204, 200 OK
    String.raw`\bcurl(?:ed)?\b[^.\n]{0,60}\b[1-5]\d\d\b`,
    String.raw`\bhttp(?:/[\d.]+)?\s*[1-5]\d\d\b`,
    String.raw`\bstatus(?:\s+code)?\s*[:=]?\s*[1-5]\d\d\b`,
    String.raw`\b[1-5]\d\d\s+ok\b`,
    // a screenshot looked at, in either order
    String.raw`\bscreenshots?\b[^.\n]{0,40}\b(?:inspected|reviewed|viewed|looks?|looked|matches|matched)\b`,
    String.raw`\b(?:inspected|reviewed|viewed|looked at)\b[^.\n]{0,40}\bscreenshots?\b`,
    // a count or a state that passed: "12 passed", "all green", "build ok", "exit code 0"
    String.raw`\b\d+\s+(?:\w+\s+)?(?:passed|passing)\b`,
    String.raw`\b(?:all|ci|checks?|build)\s+(?:green|passed|passing|pass|ok)\b`,
    String.raw`\b(?:builds?|built)\s+(?:clean\w*|successfully)\b|\bcompiles\b`,
    String.raw`\bexit(?:ed)?(?:\s+code)?\s+0\b`,
  ].join('|'),
  'i',
)
const DID_NOT = String.raw`(?:\b(?:not|never|no|without|nothing|unable\s+to)|n't)`
const NOT_TESTED: readonly RegExp[] = [
  /\b(?:not|never|no|without)\s+(?:\w+\s+){0,2}(?:tests?|tested|testing)\b/gi,
  /\btests?\b[^.\n]{0,20}\b(?:not|never)\s+(?:run|ran|executed)\b/gi,
  /\btests?\s*[:-]?\s*(?:none|n\/a|skipped|not run)\b/gi,
  /\b(?:skipped|skipping)\s+(?:the\s+)?tests?\b/gi,
  /\btests?\b[^.\n]{0,20}\b(?:were|was|are|is)\s+skipped\b/gi,
  // "not verified", "did not check anything", "couldn't run it", "nothing was checked"
  new RegExp(
    String.raw`${DID_NOT}\s+(?:\w+\s+){0,2}(?:verif(?:y|ied|ying)|check(?:ed|ing)?|confirm(?:ed)?|compared?|re-?ran|re-?run|ran|run)\b`,
    'gi',
  ),
]

const ATTRIBUTION = /^[\s>*\-\u{1F916}]*(?:co-authored-by:|generated with\b)[^\n]*(?:claude|anthropic)/imu

// Map reminder: a named piece changed, and the map not dealt with.
const REWIRED =
  /\b(?:new|added|created|removed|deleted|renamed|moved|rewired)\b[^.\n]{0,40}?(?:\b(?:modules?|commands?|hooks?|agents?|crates?|scripts?|skills?|mods?)\b|[\w/-]+\.(?:ts|tsx|js|jsx|rs|py|sh|md|json|toml|ya?ml)\b)/i
const MAP_DEALT_WITH =
  /project[- ]map|reference-project-map|\bmap\b[^.\n]{0,20}\b(?:not needed|unneeded|updated|exists)\b/i
// Ruling (2026-12-02): agents no longer edit the map file. They give the exact map line under "Worth
// remembering" and the lead applies it after the merge, so a map line (or entry, or row) in the
// report meets the duty, whatever the report also claims about the file.
const MAP_LINE = /\bmap (?:line|entry|row)s?\b/i
// A claim that the map is not there: "no map yet", "the project map is missing", or the Read error an
// agent quotes ("reference-project-map.md: not found", "... failed: File does not exist", ENOENT).
// Where it matches anywhere, only the file decides (see mapIsThere): the words around it, which
// often name the project map themselves, never stand for dealing with it. A word spans a sentence
// at most 20 characters and never crosses a `.`; the file name carries its own `.md`.
const MAP_WORD = String.raw`(?:project[- ])?map\b`
const MAP_NAMED = String.raw`reference-project-map(?:\.md)?\b`
const MAP_GONE = String.raw`(?:missing|absent|not found|not there|(?:does|do|did)\s+not\s+exist|(?:doesn't|don't|didn't)\s+exist|no such file|ENOENT)`
const MAP_ABSENT = new RegExp(
  [
    String.raw`\bno (?:project[- ])?map\b`,
    String.raw`\b${MAP_WORD}[^.\n]{0,20}\b${MAP_GONE}`,
    String.raw`\b${MAP_GONE}\b[^.\n]{0,20}\b${MAP_WORD}`,
    String.raw`${MAP_NAMED}[^.\n]{0,25}\b${MAP_GONE}`,
    String.raw`\b(?:ENOENT|no such file)\b[^\n]{0,80}?${MAP_NAMED}`,
    String.raw`${MAP_NAMED}[:\s]{0,3}(?:read\s+)?failed\b`,
  ].join('|'),
  'i',
)
const MAP_FILE = '.claude/memory/reference-project-map.md'

// Leftover reminder: something was started, and no removal said.
const STARTED =
  /\bdocker (?:run|compose|build)\b|\b(?:started|spun up|created|launched|ran|used|built)\b[^.\n]{0,60}\b(?:containers?|volumes?|temp(?:orary)? (?:files?|dirs?|folders?)|tmp)\b/i
const THING = '(?:containers?|volumes?|images?|temp(?:orary)?|tmp|scratch|leftovers?|worktrees?)'
const DID = '(?:remov|delet|clean|prun|stopp)'
const CLEANED = new RegExp(
  `\\b${DID}\\w*[^.\\n]{0,80}\\b${THING}\\b|\\b${THING}\\b[^.\\n]{0,80}\\b${DID}|\\bno (?:leftovers|temp)|\\bnothing (?:was )?(?:left|to clean)|\\bleft nothing\\b`,
  'i',
)

// The two gaps the report's words raise, which git may show to be no news (see afterworkReport).
const NO_COMMIT = 'no commit sha or "committed" in the report'
const NO_TEST = 'nothing about what was tested'

// A commit the report says was pushed, in either word order, and a pull request it names. CI tests a
// push or a PR, so "what was tested" is not news for them; it is still news for unverified local work.
const SHA_PUSHED = /\b(?:push(?:ed|ing)?|force[- ]?push(?:ed|ing)?)\b[^.\n]{0,60}?\b([0-9a-f]{7,40})\b/gi
const PUSHED_SHA = /\b([0-9a-f]{7,40})\b[^.\n]{0,60}?\bpush(?:ed)?\b/gi
const PUSHED_PR =
  /\b(?:push(?:ed|ing)?|open(?:ed|ing)?|creat(?:ed|ing)|fil(?:ed|ing)|rais(?:ed|ing)|submit(?:ted|ting)|merg(?:ed|ing))\b[^.\n]{0,60}?\b(?:pr|pull request)s?\b/i
const PR_REFERENCE = /\b(?:pr|pull request)s?\s*#?\s*\d+\b/i

/** A sha the report calls pushed, or undefined; a number alone is not a sha (see `SHA`). */
function pushedSha(text: string): string | undefined {
  for (const re of [SHA_PUSHED, PUSHED_SHA]) {
    for (const m of text.matchAll(re)) {
      const sha = m[1]
      if (sha !== undefined && SHA.test(sha)) return sha.toLowerCase()
    }
  }
  return undefined
}

/** True when the report names a pushed commit or a pull request: CI checks both. */
function pushedOrPr(text: string): boolean {
  return pushedSha(text) !== undefined || PUSHED_PR.test(text) || PR_REFERENCE.test(text)
}

/** Whether a full worktree HEAD and a pushed sha name the same commit (either may be abbreviated). */
function sameCommit(head: string, sha: string): boolean {
  const a = head.toLowerCase()
  const b = sha.toLowerCase()
  return a.startsWith(b) || b.startsWith(a)
}

// The engine's note when an agent owed a `SubagentHandback` call and made none. Its final text is
// not in the note, so the `turn.complete` hook stores it (see captureFinalText) for delivery here.
const NO_HANDBACK = /subagent ended without delivering a report through SubagentHandback/i
/** The store key of one agent's unsent final text; the store is this plugin's own. */
const handbackKey = (agentId: string) => `handback:${agentId}`

/** Stores a subagent's final text so a report that owes a handback can still deliver it. */
export async function captureFinalText($: EngineInterface, agentId: string, answer: string): Promise<void> {
  if (agentId === '' || answer.trim() === '') return
  await $.store.set(handbackKey(agentId), answer)
}

function without(text: string, res: readonly RegExp[]): string {
  return res.reduce((t, re) => t.replace(re, ' '), text)
}

/**
 * What the report text says about itself. `gaps` raise the block; `reminders` ride in it. `kind` is
 * the agent type, which decides whether leftovers are asked about at all. `mapExists` is whether the
 * map file is in the agent's folder: only `false` lets a "map missing" claim count; `undefined`
 * (not known) does not. `outsideRepo` is true when every path the report edited is outside a git
 * repo (see editsOnlyOutsideRepo): there is nothing to commit and no test to run, so the commit
 * and test gaps do not apply.
 */
export function check(
  text: string,
  kind: string,
  mapExists?: boolean,
  outsideRepo = false,
): { gaps: string[]; reminders: string[] } {
  const gaps: string[] = []
  const reminders: string[] = []
  const commitText = without(text, [NOT_COMMITTED])
  if (!outsideRepo && !SHA.test(commitText) && !SHA_WORDED.test(commitText) && !COMMITTED.test(commitText)) {
    gaps.push(NO_COMMIT)
  }
  // A pushed commit or a PR is checked by CI: no test evidence in the report is not news then.
  if (!outsideRepo && !pushedOrPr(text) && !TESTED.test(without(text, NOT_TESTED))) gaps.push(NO_TEST)
  if (ATTRIBUTION.test(text)) {
    gaps.push('the report carries attribution lines (Co-Authored-By / Generated with); commits and PRs must not')
  }
  // A map line in the report meets the duty. Otherwise a claim that the map is absent is judged by
  // the file alone, never by leftover mentions of the map: it deals with the map only when the file
  // is known to be absent.
  const mapDealt =
    MAP_LINE.test(text) || (MAP_ABSENT.test(text) ? mapExists === false : MAP_DEALT_WITH.test(text))
  if (REWIRED.test(text) && !mapDealt) {
    reminders.push(
      'the report names new, removed or renamed pieces: give the project map line under Worth remembering, or say the map needs none',
    )
  }
  if (kind !== 'anthology:docs-writer' && STARTED.test(text) && !CLEANED.test(text)) {
    reminders.push('the report mentions containers, volumes or temp files but not their removal: say what was removed')
  }
  return { gaps, reminders }
}

/** Where a path really lands (links followed), else the path itself; no trailing slash. */
async function real($: EngineInterface, path: string): Promise<string> {
  const stat = await $.fs.stat(path, { resolve: true }).catch(() => undefined)
  return (stat?.realPath ?? path).replace(/\/+$/, '')
}

/**
 * The agent's own folder, by real path, or undefined when it is not known. The event carries no
 * path, so the folder comes from `$.agent.list()` for the event's `agentId`, and only when it is not
 * the session's own folder (by real path, against both the session's cwd and its root): there the
 * files are the lead's, not the agent's. It may throw: each caller keeps its own text-only result.
 */
async function agentFolder($: EngineInterface, agentId: string): Promise<string | undefined> {
  const agent = (await $.agent.list()).find(a => a.id === agentId)
  if (!agent?.cwd) return undefined
  const dir = await real($, agent.cwd)
  const session = await Promise.all([$.session.cwd(), $.session.root()].map(async p => real($, await p)))
  return session.includes(dir) ? undefined : dir
}

/**
 * The top of the linked worktree that holds `dir`: the first folder at or above it whose `.git` is
 * a regular file (`git worktree add` writes one). Undefined when that first `.git` is a folder (a
 * main checkout, which may be the lead's), a link, or there is none within MAX_WALK folders.
 */
async function linkedWorktreeTop($: EngineInterface, dir: string): Promise<string | undefined> {
  let here = dir
  for (let depth = 0; depth < MAX_WALK && here !== ''; depth++) {
    const stat = await $.fs.stat(`${here}/.git`).catch(() => undefined)
    if (stat !== undefined) return stat.kind === 'file' && !stat.isLink ? here : undefined
    here = here.slice(0, Math.max(0, here.lastIndexOf('/')))
  }
  return undefined
}

/**
 * The agent's own worktree as git sees it: `dirty`, what it holds uncommitted as a phrase (undefined
 * when nothing); `top`, the linked worktree that holds the agent folder `dir` (undefined when the
 * folder is not in one, see linkedWorktreeTop); and `head`, that worktree's HEAD commit, given only
 * when `top` is known (a main checkout's HEAD is the lead's by nature and proves nothing).
 * Undefined as a whole when it is not known. The folder is `agentFolder`'s. One `git status
 * --porcelain=v2 --branch -unormal` (untracked files shown whatever `status.showUntrackedFiles`
 * says), no shell, killed after GIT_TIMEOUT_MS. In a linked worktree it may refresh the index, which
 * is that worktree's own file, since a fresh worktree's racy index otherwise costs a full re-read
 * on every report; anywhere else it runs with `--no-optional-locks`, so it never writes the index of
 * a checkout the lead may be using. The pathspecs are taken from the repo top,
 * so a subfolder cwd sees the whole tree, and leave out `.claude/agent-memory`, which agents are
 * told to leave for the lead. Output cut at the cap reads as "many". Any failure (no agent in the
 * list, a timeout, a git error, a non-zero exit) is undefined, so the text-only check stands.
 * Takes `$`, so it is a top-level function of this file.
 */
async function worktreeState(
  $: EngineInterface,
  agentId: string,
): Promise<{ dir: string; top?: string; dirty?: string; head?: string } | undefined> {
  try {
    const dir = await agentFolder($, agentId)
    if (dir === undefined) return undefined
    const top = await linkedWorktreeTop($, dir)
    const locks = top === undefined ? ['--no-optional-locks'] : []
    // The worktree is the agent's own, so git is looked up on the absolute PATH entries only: a
    // `.` or empty entry would run a `git` planted in it. The child gets that PATH too.
    // A git that cannot start (not executable, as `$.fs.stat` cannot tell) is passed over for the
    // next on the PATH, as the shell does; a few at most, so the hook's budget holds.
    const git = await onAbsolutePath($, 'git')
    let run: ProcessRunResult | undefined
    for (const bin of git.bins.slice(0, MAX_GITS)) {
      try {
        run = await $.process.run(
          [
            bin, '-c', 'core.fsmonitor=false', ...locks, 'status', '--porcelain=v2', '--branch', '-unormal',
            '--', ':(top)', ':(top,exclude).claude/agent-memory',
          ],
          { cwd: dir, timeoutMs: GIT_TIMEOUT_MS, env: { PATH: git.path } },
        )
        break
      } catch {
        // cannot start, or timed out: the next one
      }
    }
    if (run === undefined || run.exitCode !== 0) return undefined
    // Header lines start `# ` (`# branch.oid <sha>`); every other line is one change.
    const lines = run.stdout.split('\n').filter(l => l.trim() !== '')
    const oid = lines.find(l => l.startsWith('# branch.oid '))?.slice('# branch.oid '.length).trim() ?? ''
    const head = top !== undefined && GIT_HEAD.test(oid) ? oid : undefined
    const n = lines.filter(l => !l.startsWith('# ')).length
    if (run.isStdoutTruncated) return { dir, top, dirty: 'many uncommitted changes in the agent\'s worktree (git status)', head }
    if (n === 0) return { dir, top, head }
    return { dir, top, dirty: `${n} uncommitted change${n === 1 ? '' : 's'} in the agent's worktree (git status)`, head }
  } catch {
    return undefined
  }
}

/** The lead's HEAD, read at most once per report: the slop part and the commit check share it. */
type LeadHead = { sha?: Promise<string | undefined> }

/**
 * The full sha of HEAD in the lead's folder (the session cwd), or undefined when there is no git,
 * an error or anything but a full hex object name (so it can never read as an option). Rejects when
 * git times out or cannot start; each caller catches.
 */
function leadHead($: EngineInterface, lead: LeadHead): Promise<string | undefined> {
  lead.sha ??= (async () => {
    const git = await onAbsolutePath($, 'git')
    if (git.bins[0] === undefined) return undefined
    const run = await $.process.run([git.bins[0], 'rev-parse', 'HEAD'], {
      cwd: await $.session.cwd(),
      timeoutMs: REV_TIMEOUT_MS,
      env: { PATH: git.path },
    })
    const sha = run.stdout.trim()
    return run.exitCode === 0 && GIT_HEAD.test(sha) ? sha : undefined
  })()
  return lead.sha
}

// The lines of `anthology slop check` (the CLI contract): one per unwaived finding, then one per
// waiver or ignore region in the new text. Anything else on stdout is not counted. The path is
// everything before the line's own `:<digits>:` that a rule follows: a path may hold colons.
const SLOP_FINDING = /^(.+):(\d+): ([a-z]+\.[a-z0-9-]+): "/
const SLOP_WAIVER = /^(.+):(\d+): slop-(?:ok ([a-z]+\.[a-z0-9-]+):|ignore region)/
const GIT_HEAD = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/

/** One unwaived tell: the file it is in, the line and the rule. */
type Tell = { readonly file: string; readonly line: string; readonly rule: string }

/**
 * Every tell in one line, grouped by file and then by rule, with each rule's lines: `docs/a.md:
 * text.ai-vocab (lines 3, 9), text.hype-cta (line 12); src/Hero.tsx: ui.gradient-text (line 4)`.
 * The whole list is what a send-back needs: a gap that showed only a few tells cost the agent a
 * rewrite round for each round of them, and the same rule often fires on many lines at once. The
 * excerpt is left to the gate's own message, so a file with many tells still reads in one line.
 * Files keep the order the check printed them in, and so do rules; a rule's lines are sorted.
 */
function tellsByFile(tells: readonly Tell[]): string {
  const order: string[] = []
  const byFile = new Map<string, Map<string, string[]>>()
  for (const tell of tells) {
    let rules = byFile.get(tell.file)
    if (rules === undefined) {
      rules = new Map()
      byFile.set(tell.file, rules)
      order.push(tell.file)
    }
    const lines = rules.get(tell.rule) ?? []
    if (!lines.includes(tell.line)) lines.push(tell.line)
    rules.set(tell.rule, lines)
  }
  return order
    .map(file => {
      const rules = byFile.get(file) as Map<string, string[]>
      const parts = [...rules].map(([rule, lines]) => {
        const sorted = [...lines].sort((a, b) => Number(a) - Number(b))
        return `${rule} (${sorted.length === 1 ? 'line' : 'lines'} ${sorted.join(', ')})`
      })
      return `${file}: ${parts.join(', ')}`
    })
    .join('; ')
}

/**
 * Gaps from `anthology slop check --since <the lead's HEAD>` run in the agent's own worktree: at
 * most two, one for AI tells the agent's changes hold and one for slop waivers and ignore regions it
 * added. This is where text that reached a file by another route than Write, Edit or MultiEdit (a
 * scaffolder, `sed`) is seen; the PreToolUse gate never sees it. The agent's changes are those
 * since the merge-base of the lead's HEAD, which the binary works out. The sha must be a full hex
 * object name, so it can never read as an option. The tell gap names every tell, grouped by file
 * and rule, so one send-back carries the whole list and the agent rewrites each passage once; the
 * waiver gap names every waiver and region, with its reason. Control characters in those lines are
 * turned into spaces: they carry text from the agent's files.
 * `[]` on any failure, so the rest of the check stands: the switch `ANTHOLOGY_SLOP_GATE=0`, no
 * folder of the agent's own, no git, no HEAD, no installed binary (nothing is downloaded), a
 * timeout, and any exit code but 0 (nothing unwaived) and 1 (some). Takes `$`, so it is a top-level
 * function of this file.
 */
async function slopGaps($: EngineInterface, agentId: string, lead: LeadHead): Promise<string[]> {
  try {
    if ((await $.env.get('ANTHOLOGY_SLOP_GATE')) === '0') return []
    const dir = await agentFolder($, agentId)
    if (dir === undefined) return []
    const sha = await leadHead($, lead)
    if (sha === undefined) return []
    const run = await runAnthology($, ['slop', 'check', '--root', dir, '--since', sha], '', SLOP_TIMEOUT_MS)
    if (run === undefined || (run.exitCode !== 0 && run.exitCode !== 1)) return []
    const tells: Tell[] = []
    const waivers: string[] = []
    for (const raw of run.stdout.split('\n')) {
      const line = raw.replace(/\p{Cc}/gu, ' ')
      const waiver = SLOP_WAIVER.exec(line)
      if (waiver !== null) waivers.push(line)
      else {
        const tell = SLOP_FINDING.exec(line)
        if (tell !== null) tells.push({ file: tell[1] as string, line: tell[2] as string, rule: tell[3] as string })
      }
    }
    const gaps: string[] = []
    if (tells.length > 0) {
      const n = tells.length
      gaps.push(
        `the agent's changes hold ${n} AI ${n === 1 ? 'tell' : 'tells'} (anthology slop check): ${tellsByFile(tells)}; ` +
          `send it back once with all of them and have it rewrite each passage in plain, specific words (a synonym swap is not a fix)`,
      )
    }
    if (waivers.length > 0) {
      const m = waivers.length
      const what = m === 1 ? 'waiver or ignore region' : 'waivers or ignore regions'
      gaps.push(`the agent added ${m} slop ${what}: ${waivers.join('; ')}; confirm the user asked for that wording`)
    }
    return gaps
  } catch {
    return []
  }
}

/**
 * Whether the project map file is in the agent's own folder, asked only when the report names a
 * piece and claims the map is not there (nothing else needs the answer). The folder comes from
 * `$.agent.list()` as in worktreeState; it may be the session folder, which is then the agent's. An
 * agent working in a subfolder of its repo has the map above it, so the folders are walked upward
 * from the cwd, up to and including the first one that holds `.git` (a folder or, in a worktree, a
 * file); the map is there if any of them has it. Not known (no such agent, no folder, a failing
 * lookup) is undefined, which leaves the claim unproven.
 */
async function mapIsThere($: EngineInterface, agentId: string, text: string): Promise<boolean | undefined> {
  if (!REWIRED.test(text) || !MAP_ABSENT.test(text) || MAP_LINE.test(text)) return undefined
  try {
    const agent = (await $.agent.list()).find(a => a.id === agentId)
    if (!agent?.cwd) return undefined
    let dir = agent.cwd.replace(/\/+$/, '')
    for (let depth = 0; depth < MAX_WALK && dir !== ''; depth++) {
      if (await $.fs.exists(`${dir}/${MAP_FILE}`)) return true
      if (await $.fs.exists(`${dir}/.git`)) return false
      dir = dir.slice(0, Math.max(0, dir.lastIndexOf('/')))
    }
    return false
  } catch {
    return undefined
  }
}

// Edited paths, as the report names them: absolute (`/a/b`, two folders at least, so `/plugin` and
// `/anthology:setup` are not paths), `~/x`, and relative ones (`./x`, `../x`, or a name ending in a
// source or config extension). A URL is none: a path never starts right after `:`, `/`, `.` or a word.
const SEG = String.raw`[\w.@+%-]+`
const NOT_AFTER = String.raw`(?<![\w:/.~@+%-])`
const PATH_TOKENS: readonly RegExp[] = [
  new RegExp(String.raw`${NOT_AFTER}~?(?:/${SEG})+`, 'g'),
  new RegExp(String.raw`${NOT_AFTER}(?:\.{1,2}/)?(?:${SEG}/)*${SEG}\.(?:tsx?|jsx?|rs|py|sh|md|json|toml|ya?ml)\b`, 'g'),
  new RegExp(String.raw`${NOT_AFTER}\.{1,2}/${SEG}(?:/${SEG})*`, 'g'),
]

/** The most distinct paths looked at; a report that names more keeps the checks. */
const MAX_PATHS = 20

function pathsIn(text: string): string[] {
  const found = new Set<string>()
  for (const re of PATH_TOKENS) {
    for (const m of text.matchAll(re)) {
      const p = m[0].replace(/[.,;:]+$/, '')
      const folders = p.split('/').filter(s => s !== '').length
      if (p.startsWith('/') ? folders >= 2 : true) found.add(p)
    }
  }
  return [...found]
}

/** `a/./b//c/../d` as `a/b/d`, for an absolute path. */
function normalize(path: string): string {
  const out: string[] = []
  for (const s of path.split('/')) {
    if (s === '' || s === '.') continue
    if (s === '..') out.pop()
    else out.push(s)
  }
  return `/${out.join('/')}`
}

/** Whether the path, or a folder above it, holds `.git` (a folder or, in a worktree, a file). */
async function inGitRepo($: EngineInterface, path: string): Promise<boolean> {
  let dir = path
  for (let depth = 0; depth < MAX_WALK; depth++) {
    if (await $.fs.exists(`${dir === '/' ? '' : dir}/.git`)) return true
    if (dir === '/') return false
    dir = dir.slice(0, Math.max(1, dir.lastIndexOf('/')))
  }
  return true // too deep to tell: keep the checks
}

/**
 * True when the report names edited paths and every one is outside a git repo, as for
 * `~/.claude/settings.json`: there is nothing to commit and no test to run. A relative path is
 * taken from the agent's folder (`$.agent.list()`), a `~` path from HOME. A report that names no
 * path, a path in a repo, or one that cannot be placed (no agent folder, no HOME, a failing
 * lookup, more than MAX_PATHS paths) is false, so the checks stay. A mixed report is false too:
 * the checks then speak for the in-repo paths.
 */
async function editsOnlyOutsideRepo($: EngineInterface, agentId: string, text: string): Promise<boolean> {
  const paths = pathsIn(text)
  if (paths.length === 0 || paths.length > MAX_PATHS) return false
  try {
    const home = (await $.env.get('HOME'))?.replace(/\/+$/, '')
    let cwd: string | undefined
    for (const p of paths) {
      let abs: string
      if (p.startsWith('/')) abs = p
      else if (p.startsWith('~/')) {
        if (!home?.startsWith('/')) return false
        abs = `${home}${p.slice(1)}`
      } else {
        cwd ??= (await $.agent.list()).find(a => a.id === agentId)?.cwd
        if (!cwd?.startsWith('/')) return false
        abs = `${cwd}/${p}`
      }
      if (await inGitRepo($, normalize(abs))) return false
    }
    return true
  } catch {
    return false
  }
}

/**
 * True when every path the report names lies inside the agent's own worktree `top`, or the report
 * names none: only then does a clean worktree speak for everything the agent changed. A worktree
 * agent can also write the lead's checkout or another repo by absolute path. A relative path is
 * taken from the agent folder `dir`, a `~` path from HOME. A path that cannot be placed, or more
 * than MAX_PATHS paths, is false, so the words-only result stands.
 */
async function namesOnlyInside($: EngineInterface, text: string, top: string, dir: string): Promise<boolean> {
  const paths = pathsIn(text)
  if (paths.length > MAX_PATHS) return false
  try {
    for (const p of paths) {
      let abs: string
      if (p.startsWith('/')) abs = p
      else if (p.startsWith('~/')) {
        const home = (await $.env.get('HOME'))?.replace(/\/+$/, '')
        if (!home?.startsWith('/')) return false
        abs = `${home}${p.slice(1)}`
      } else abs = `${dir}/${p}`
      const path = normalize(abs)
      if (path !== top && !path.startsWith(`${top}/`)) return false
    }
    return true
  } catch {
    return false
  }
}

/**
 * This feature's part of the one `agent.report` hook (index.ts registers the event once, calls
 * `next` once and hands `r`, what it resolved to, to each feature). Returns `r` as it is, or `r`
 * with the block appended. It may throw: index.ts then keeps `r`.
 */
export async function afterworkReport($: EngineInterface, e: AgentReportInput, r: AgentReportResult): Promise<AgentReportResult> {
  if (r.consumed !== undefined) return r
  if (e.parentAgentId !== undefined || e.status !== 'completed' || !WRITERS.has(e.subagentType)) return r
  if (r.text.trim() === '') return r
  if ((await modsOff($)) || (await $.env.get('ANTHOLOGY_AFTERWORK')) === '0') return r

  // An agent that made no SubagentHandback call gets the engine's note instead of a report, and its
  // final text is not shown. Put the text we kept at `turn.complete` in the channel the parent reads
  // (the delivered report), so the work is not lost, and raise a gap so the lead knows it happened.
  let text = r.text
  const missingHandback = NO_HANDBACK.test(r.text)
  let hadUnsent = false
  if (missingHandback) {
    const key = handbackKey(e.agentId)
    const held = await $.store.get(key)
    await $.store.delete(key)
    if (typeof held === 'string' && held.trim() !== '') {
      hadUnsent = true
      text = `${text}\n\n${held}`
    }
  }

  const mapExists = await mapIsThere($, e.agentId, text)
  let result = check(text, e.subagentType, mapExists)
  // Asked only when a gap stands: edits outside any git repo have no commit and no test to report.
  if (result.gaps.length > 0 && (await editsOnlyOutsideRepo($, e.agentId, text))) {
    result = check(text, e.subagentType, mapExists, true)
  }
  const { reminders } = result
  let { gaps } = result
  if (missingHandback) {
    gaps.push(
      hadUnsent
        ? 'the agent ended without SubagentHandback: its unsent final text is delivered below'
        : 'the agent ended without SubagentHandback: no report was delivered; ask it to deliver its report',
    )
  }
  const lead: LeadHead = {}
  const [tree, slop] = await Promise.all([worktreeState($, e.agentId), slopGaps($, e.agentId, lead)])
  if (tree?.dirty !== undefined) {
    // A pushed commit is the deliverable: leftover changes under it are not a gap. An unpushed HEAD
    // leaves the dirty-files gap standing, since the lead still has to get those changes in.
    const pushed = pushedSha(text)
    if (pushed === undefined || tree.head === undefined || !sameCommit(tree.head, pushed)) gaps.push(tree.dirty)
  } else if (
    tree?.head !== undefined &&
    tree.top !== undefined &&
    (gaps.includes(NO_COMMIT) || gaps.includes(NO_TEST)) &&
    (await namesOnlyInside($, text, tree.top, tree.dir))
  ) {
    // A clean linked worktree of the agent's own, and the report names nothing outside it: nothing
    // is left to commit. Still at the lead's HEAD: nothing changed, so nothing to test. Not known
    // (no HEAD on either side, not a linked worktree, a path elsewhere): the words decide, as before.
    const sha = await leadHead($, lead).catch(() => undefined)
    if (sha !== undefined) gaps = gaps.filter(g => g !== NO_COMMIT && (g !== NO_TEST || tree.head !== sha))
  }
  gaps.push(...slop)
  if (gaps.length === 0) return r
  const block = [
    'After-work check (anthology; string checks on the report above, which is unchanged):',
    ...gaps.map(g => `- ${g}`),
    ...reminders.map(m => `Reminder: ${m}`),
  ].join('\n')
  // Keep core's review and warning: they describe the report as the agent wrote it.
  return { ...r, text: `${text}\n\n${block}` }
}
