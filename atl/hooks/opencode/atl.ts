import { execFile } from "node:child_process"
import { existsSync, statSync } from "node:fs"
import { homedir } from "node:os"
import { basename, delimiter, dirname, isAbsolute, join } from "node:path"

// ATL OpenCode plugin — rewrites commands to use atl for token savings.
//
// This is a thin compat shim: all rewrite and permission logic lives in
// `atl hook opencode`, which is the single source of truth
// (src/discover/registry.rs). It judges the command against OpenCode's own
// permission rules and answers `{}` whenever the rewrite would change what
// those rules decide — OpenCode evaluates the final command itself, so a
// rewrite ATL does return never lifts a deny, silences an ask, or blocks an
// allow (#4195). To add or change rewrite rules, edit the Rust registry — not
// this file.
//
// This file only carries the transport: it must run wherever OpenCode runs, so
// it uses `node:child_process.execFile` and PATH discovery rather than Bun's
// `$` shell helper (`TypeError: $ is not a function` under OpenCode Desktop /
// Electron) and `which` (absent on Windows).

type Answer = { command?: string }

let cachedAtlPath: string | null = null
let probedBin: { bin: string; capable: boolean } | null = null

export function _resetCachedAtlPath(): void {
  cachedAtlPath = null
  probedBin = null
}

function probeDirsForAtl(dirs: string[], exts: string[]): string | null {
  for (const dir of dirs) {
    for (const ext of exts) {
      const fullPath = join(dir, `atl${ext}`)
      try {
        if (existsSync(fullPath) && !statSync(fullPath).isDirectory()) {
          return fullPath
        }
      } catch {
        continue
      }
    }
  }
  return null
}

/**
 * Whether the shell reaches `bin` as a bare `atl` once `dirname(bin)` is
 * appended to its PATH: an absolute path (a relative one would be resolved
 * against the shell's working directory) to a file named `atl`.
 */
function reachableAsAtl(bin: string, exts: string[]): boolean {
  const fold = (s: string) => (process.platform === "win32" ? s.toLowerCase() : s)
  const name = fold(basename(bin))
  if (!isAbsolute(bin) || !exts.some((ext) => name === fold(`atl${ext}`))) return false
  try {
    return existsSync(bin) && !statSync(bin).isDirectory()
  } catch {
    return false
  }
}

/**
 * Resolves the atl binary that OpenCode's shell will run.
 *
 * The rewrite stays a bare `atl …` and the shell hooks only append atl's
 * directory to the shell's PATH, so an atl already on PATH is the one every
 * rewritten command runs. It is therefore checked first (PATHEXT on Windows,
 * #1993): probing and judging the command with any other atl would let the
 * binary that judged it and the one that runs it disagree. Without one,
 * ATL_BIN is used when the shell can reach it as `atl`, then the standard
 * install directories: ~/.cargo/bin, ~/.local/bin, /opt/homebrew/bin,
 * /usr/local/bin, /usr/bin, and Windows local app data / program files. Those
 * are where an atl sits when OpenCode is launched from a desktop GUI (macOS
 * Dock, a Linux desktop entry) that does not source the shell profile (#4462).
 *
 * A directory named `atl` is skipped rather than returned.
 */
export function resolveAtlPath(): string | null {
  if (cachedAtlPath && existsSync(cachedAtlPath)) return cachedAtlPath

  const exts = process.platform === "win32"
    ? (process.env.PATHEXT ?? ".EXE;.CMD;.BAT;.COM").split(";")
    : [""]
  const atlBinEnv = process.env.ATL_BIN

  // 1. System PATH
  const pathDirs = (process.env.PATH ?? "").split(delimiter).filter(Boolean)
  const pathMatch = probeDirsForAtl(pathDirs, exts)
  if (pathMatch) {
    if (atlBinEnv && atlBinEnv !== pathMatch) {
      console.warn(`[atl] ATL_BIN=${atlBinEnv} ignored: ${pathMatch} is on PATH, so it is the atl OpenCode's shell runs`)
    }
    return (cachedAtlPath = pathMatch)
  }

  // 2. ATL_BIN
  if (atlBinEnv) {
    if (reachableAsAtl(atlBinEnv, exts)) return (cachedAtlPath = atlBinEnv)
    console.warn(`[atl] ATL_BIN=${atlBinEnv} ignored: it must be an absolute path to a file named atl`)
  }

  // 3. Candidate directories outside system PATH (#4462)
  const candidateMatch = probeDirsForAtl(candidateAtlDirs(), exts)
  if (candidateMatch) return (cachedAtlPath = candidateMatch)

  return (cachedAtlPath = null)
}

/** Install directories probed when atl is on neither `PATH` nor `ATL_BIN`. */
export function candidateAtlDirs(): string[] {
  const home = homedir()
  const dirs: string[] = [
    join(home, ".cargo", "bin"),
    join(home, ".local", "bin"), // install.sh's default INSTALL_DIR
    "/opt/homebrew/bin",
    "/usr/local/bin",
    "/usr/bin",
  ]

  if (process.platform === "win32") {
    if (process.env.LOCALAPPDATA) dirs.push(join(process.env.LOCALAPPDATA, "cargo", "bin"))
    if (process.env.ProgramFiles) dirs.push(join(process.env.ProgramFiles, "atl"))
    if (process.env["ProgramFiles(x86)"]) dirs.push(join(process.env["ProgramFiles(x86)"], "atl"))
  }
  return dirs
}

/**
 * Appends the atl directory to the spawned shell's PATH if not already present.
 *
 * Appending rather than prepending keeps every command that already resolves
 * on PATH resolving to the same binary.
 */
export function appendAtlDirToPath(env: Record<string, any>, atlDir: string): void {
  // Windows names it `Path` and matches it case-insensitively. Reuse the key the
  // environment already has, so `{ ...process.env, ...env }` carries one PATH
  // rather than two that differ only in case.
  const isPathKey = (k: string) => (process.platform === "win32" ? k.toUpperCase() === "PATH" : k === "PATH")
  const pathKey = Object.keys(env).find(isPathKey) ?? Object.keys(process.env).find(isPathKey) ?? "PATH"
  const currentPath = env[pathKey] ?? process.env[pathKey] ?? ""
  if (currentPath) {
    const parts = currentPath.split(delimiter)
    if (!parts.includes(atlDir)) {
      env[pathKey] = `${currentPath}${delimiter}${atlDir}`
    }
  } else {
    env[pathKey] = atlDir
  }
}

/**
 * Probes for the `atl hook opencode` subcommand, and nothing else.
 *
 * Not a version number: a develop build reports `atl 0.49.0` (release-please
 * only bumps Cargo.toml on master) and so does the pre-#4349 release that
 * lacks the subcommand entirely — the two are indistinguishable by banner, and
 * a version floor also disabled the plugin on the very binary that installed
 * it. `hook opencode --help` separates them: exit 0 with the subcommand, exit 2
 * without it, and a broken or wrong-arch binary fails to spawn at all. One
 * call, and it subsumes the "does this binary even run" check.
 *
 * Cached per binary — this runs once per OpenCode session, not per tool call.
 */
export function probeAtlHookOpencode(atlBin: string): Promise<boolean> {
  if (probedBin?.bin === atlBin) return Promise.resolve(probedBin.capable)
  return new Promise((resolve) => {
    execFile(
      atlBin,
      ["hook", "opencode", "--help"],
      { encoding: "utf8", timeout: 3000, windowsHide: true },
      (error) => {
        if (error) return resolve(false)
        probedBin = { bin: atlBin, capable: true }
        resolve(true)
      }
    )
  })
}

/**
 * Invokes `atl hook opencode [--agent <name>] <command>` and returns the
 * answered rewrite.
 *
 * `agent` is OpenCode 2.x's `event.agent`; atl reads `agent.<name>.permission`
 * on top of the root rules, which is what OpenCode itself applies. Without it
 * an agent-scoped ask on `ls *` would be silenced by the rewrite and an
 * agent-scoped deny on `ls -la` would never see the command. OpenCode 1.x sends
 * no agent field, so the V1 path stays root-only.
 *
 * The answer is `{}` whenever the rewrite would change the verdict OpenCode's
 * own permission rules give, and that empty answer means the command runs as
 * typed. Anything unusable — non-zero exit, timeout, non-JSON stdout — also
 * resolves to null, so a broken atl passes the command through instead of
 * blocking the tool call.
 */
export function runHookOpencode(
  atlBin: string,
  command: string,
  agent?: string,
  timeoutMs = 3000
): Promise<string | null> {
  const argv = ["hook", "opencode"]
  if (agent) argv.push("--agent", agent)
  argv.push(command)

  return new Promise((resolve) => {
    execFile(atlBin, argv, { encoding: "utf8", timeout: timeoutMs, windowsHide: true }, (error, stdout) => {
      if (error) return resolve(null)

      let answer: Answer
      try {
        answer = JSON.parse(String(stdout ?? "").trim() || "{}")
      } catch {
        return resolve(null)
      }

      const rewritten = typeof answer?.command === "string" ? answer.command.trim() : ""
      resolve(rewritten && rewritten !== command ? rewritten : null)
    })
  })
}

export async function tryRewriteCommand(
  toolName: string,
  command: unknown,
  agent?: string
): Promise<string | null> {
  const tool = String(toolName ?? "").toLowerCase()
  if ((tool !== "bash" && tool !== "shell") || typeof command !== "string" || !command.trim()) {
    return null
  }

  // ATL_DISABLED is two different things and only one of them is checked here.
  // The per-command form (`ATL_DISABLED=1 git status`) is an env prefix inside
  // the command string, and the Rust rewrite engine handles it — this plugin
  // passes the string through untouched, so that one already works. What is
  // checked here is the OpenCode process environment, which switches rewriting
  // off for the whole session. hooks/pi/atl.ts:124 checks the same var.
  //
  // Per call rather than at setup: the variable is inherited from whatever
  // launched OpenCode, so it is not known until a hook fires.
  if (process.env.ATL_DISABLED === "1") return null

  const atlBin = resolveAtlPath()
  if (!atlBin) return null

  try {
    return await runHookOpencode(atlBin, command, agent)
  } catch {
    return null
  }
}

async function handleToolHook(tool: unknown, container: any, agent?: string) {
  if (!container || typeof container !== "object") return
  const rewritten = await tryRewriteCommand(String(tool ?? ""), container.command, agent)
  if (rewritten) container.command = rewritten
}

/**
 * Registers hooks only against an atl that carries `atl hook opencode`.
 */
async function ensureAtlUsable(): Promise<string | null> {
  const atlBin = resolveAtlPath()
  if (!atlBin) {
    console.warn("[atl] atl binary not found (checked PATH, ATL_BIN and the standard install directories) — plugin disabled")
    return null
  }
  if (!(await probeAtlHookOpencode(atlBin))) {
    console.warn(`[atl] ${atlBin} has no \`atl hook opencode\` subcommand — plugin disabled`)
    return null
  }
  return atlBin
}

/**
 * OpenCode 2.x and 1.x (>= 1.18.29) plugin for ATL.
 *
 * A plain object, because the 2.x loader schema-validates `default` against
 * `typeof === "object"` — a callable with `id`/`setup` bolted on fails
 * validation, so the V2 branch would never activate.
 * The `server()` method is the documented 1.x dual-shape entrypoint.
 *
 * 1.18.29 is the floor OpenCode's own V2 plugin docs put on the object form:
 * https://opencode.ai/v2/docs/build/plugins#support-v1. Below it
 * `atl init -g --opencode` installs nothing when it can read
 * `opencode --version`, and names the version it found.
 */
const AtlOpenCodePlugin = {
  id: "atl",

  // OpenCode 2.x entrypoint: `{tool, sessionID, agent, messageID, id, input}`.
  async setup(ctx: any) {
    const atlBin = await ensureAtlUsable()
    if (!atlBin) return
    const atlDir = dirname(atlBin)

    await ctx?.shell?.hook?.("create.before", (e: any) => {
      if (!e) return
      if (!e.env) e.env = {}
      appendAtlDirToPath(e.env, atlDir)
    })

    await ctx?.tool?.hook?.("execute.before", (e: any) =>
      handleToolHook(e?.tool, e?.input, typeof e?.agent === "string" ? e.agent : undefined)
    )
  },

  // OpenCode 1.x entrypoint: `{tool, sessionID, callID}` — no agent field, so
  // an agent-scoped ask stays silenced here.
  async server() {
    const atlBin = await ensureAtlUsable()
    if (!atlBin) return {}
    const atlDir = dirname(atlBin)

    return {
      "shell.env": (input: any, output: any) => {
        if (!output) return
        if (!output.env) output.env = {}
        appendAtlDirToPath(output.env, atlDir)
      },
      "tool.execute.before": (input: any, output: any) =>
        handleToolHook(input?.tool, output?.args),
    }
  },
}

export default AtlOpenCodePlugin
export { AtlOpenCodePlugin }
