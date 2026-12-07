// Reads the inbox folder and writes answers into item files. No vscode import: node's `fs` only.
import { createHash, randomBytes } from "node:crypto";
import * as fs from "node:fs";
import * as path from "node:path";
import { AnswerError, AnswerInput, applyAnswer, buildAnswer } from "./answer";
import { Item } from "./item";
import { parseItem } from "./parse";

/** An item file is a few lines of text. A bigger file is not one of ours, so it is not read. */
const MAX_BYTES = 1024 * 1024;

const ITEM_FILE = /^\d+-.*\.md$/;

export interface Loaded {
  file: string;
  name: string;
  raw: string;
  /** SHA-256 of the file as read. A write compares it with the file on disk first. */
  hash: string;
  item: Item;
}

export interface Problem {
  name: string;
  message: string;
}

/**
 * The git top-level of a folder: the nearest folder at or above it that holds `.git` (a folder,
 * or a file in a linked worktree). A folder outside any repository is its own root.
 */
export function repoRoot(start: string): string {
  for (let dir = start; ; ) {
    if (fs.existsSync(path.join(dir, ".git"))) return dir;
    const up = path.dirname(dir);
    if (up === dir) return start;
    dir = up;
  }
}

/** `<git top-level of the folder>/.anthology/inbox` */
export function inboxDir(workspaceFolder: string): string {
  return path.join(repoRoot(workspaceFolder), ".anthology", "inbox");
}

function hashOf(raw: string): string {
  return createHash("sha256").update(raw).digest("hex");
}

export function loadItem(file: string): Loaded {
  const stat = fs.statSync(file);
  if (stat.size > MAX_BYTES) throw new Error("The file is too big to be an inbox item.");
  const raw = fs.readFileSync(file, "utf8");
  const name = path.basename(file);
  return { file, name, raw, hash: hashOf(raw), item: parseItem(raw, name) };
}

/** Every item in the folder, by file name. A missing folder is an empty inbox. */
export function loadFolder(dir: string): { items: Loaded[]; problems: Problem[] } {
  let names: string[];
  try {
    names = fs.readdirSync(dir).filter((n) => ITEM_FILE.test(n));
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === "ENOENT") return { items: [], problems: [] };
    throw e;
  }
  names.sort();
  const items: Loaded[] = [];
  const problems: Problem[] = [];
  for (const name of names) {
    try {
      items.push(loadItem(path.join(dir, name)));
    } catch (e) {
      problems.push({ name, message: e instanceof Error ? e.message : String(e) });
    }
  }
  return { items, problems };
}

export type WriteResult =
  | { ok: true; loaded: Loaded }
  | { ok: false; reason: "stale"; message: string; current?: Loaded }
  | { ok: false; reason: "not-open" | "invalid"; message: string };

const CHANGED =
  "This item changed on disk after you opened it, so your answer was not saved. It has been reloaded: check it, then answer again.";
const GONE = "This item was removed from the inbox folder, so your answer was not saved.";

function readIfSame(base: Loaded): { same: true } | { same: false; current?: Loaded } {
  let raw: string;
  try {
    raw = fs.readFileSync(base.file, "utf8");
  } catch {
    return { same: false };
  }
  if (hashOf(raw) === base.hash) return { same: true };
  try {
    return { same: false, current: loadItem(base.file) };
  } catch {
    return { same: false };
  }
}

/**
 * Writes the answer into the item's file: a temp file in the same folder, then a rename, so a
 * reader never sees half a file. Refuses (and writes nothing) if the file is no longer the one
 * `base` was read from.
 */
export function writeAnswer(base: Loaded, input: AnswerInput, now: Date = new Date()): WriteResult {
  if (base.item.status !== "open") {
    return { ok: false, reason: "not-open", message: "This item is already answered or closed." };
  }
  let next: string;
  try {
    next = applyAnswer(base.raw, buildAnswer(base.item, input, now));
  } catch (e) {
    if (e instanceof AnswerError) return { ok: false, reason: "invalid", message: e.message };
    throw e;
  }

  const stale = (): WriteResult => {
    const again = readIfSame(base);
    return again.same
      ? { ok: false, reason: "stale", message: CHANGED }
      : {
          ok: false,
          reason: "stale",
          message: again.current ? CHANGED : GONE,
          current: again.current,
        };
  };

  const first = readIfSame(base);
  if (!first.same) {
    return { ok: false, reason: "stale", message: first.current ? CHANGED : GONE, current: first.current };
  }

  const dir = path.dirname(base.file);
  const temp = path.join(dir, `.${base.name}.${process.pid}.${randomBytes(4).toString("hex")}.tmp`);
  const mode = fs.statSync(base.file).mode & 0o777;
  try {
    const fd = fs.openSync(temp, "wx", mode);
    try {
      fs.writeFileSync(fd, next);
      fs.fsyncSync(fd);
    } finally {
      fs.closeSync(fd);
    }
    // Look once more right before the rename: the window left is the rename itself.
    if (!readIfSame(base).same) {
      fs.rmSync(temp, { force: true });
      return stale();
    }
    fs.renameSync(temp, base.file);
  } catch (e) {
    fs.rmSync(temp, { force: true });
    throw e;
  }
  return { ok: true, loaded: loadItem(base.file) };
}
