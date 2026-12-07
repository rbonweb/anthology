import { test } from "node:test";
import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { inboxDir, loadFolder, loadItem, repoRoot, writeAnswer } from "../src/core/store";

const question = `---
id: 12
kind: question
status: open
created: 2026-12-06T10:00:00Z
recommended: 2
---
# Which color?

## Options
1. Keep gray
2. Make it green
`;

function tmp(): string {
  return fs.mkdtempSync(path.join(os.tmpdir(), "inbox-test-"));
}

test("the inbox folder is under the git top-level of the workspace folder", () => {
  const root = fs.realpathSync(tmp());
  fs.mkdirSync(path.join(root, ".git"));
  const sub = path.join(root, "packages", "app");
  fs.mkdirSync(sub, { recursive: true });
  assert.equal(repoRoot(root), root);
  assert.equal(repoRoot(sub), root);
  assert.equal(inboxDir(sub), path.join(root, ".anthology", "inbox"));
});

test("a linked worktree (.git is a file) is its own top-level", () => {
  const root = fs.realpathSync(tmp());
  fs.mkdirSync(path.join(root, ".git"));
  const wt = path.join(root, "wt");
  fs.mkdirSync(path.join(wt, "src"), { recursive: true });
  fs.writeFileSync(path.join(wt, ".git"), "gitdir: ../.git/worktrees/wt\n");
  assert.equal(repoRoot(path.join(wt, "src")), wt);
});

test("a folder outside any git repository is its own root", () => {
  const dir = fs.realpathSync(tmp());
  assert.equal(repoRoot(dir), dir);
  assert.equal(inboxDir(dir), path.join(dir, ".anthology", "inbox"));
});

test("loadFolder lists items, skips other files and reports unreadable ones", () => {
  const dir = tmp();
  fs.writeFileSync(path.join(dir, "0012-q.md"), question);
  fs.writeFileSync(path.join(dir, "0013-bad.md"), "no front matter");
  fs.writeFileSync(path.join(dir, "notes.txt"), "x");
  fs.writeFileSync(path.join(dir, ".0014-q.md.123.tmp"), "x");
  const { items, problems } = loadFolder(dir);
  assert.deepEqual(items.map((l) => l.item.id), [12]);
  assert.equal(problems.length, 1);
  assert.equal(problems[0].name, "0013-bad.md");
});

test("loadFolder on a missing folder is empty, not an error", () => {
  const { items, problems } = loadFolder(path.join(tmp(), "nope"));
  assert.deepEqual([items, problems], [[], []]);
});

test("writeAnswer replaces the file and leaves no temp file behind", () => {
  const dir = tmp();
  const file = path.join(dir, "0012-q.md");
  fs.writeFileSync(file, question);
  fs.chmodSync(file, 0o640);
  const res = writeAnswer(loadItem(file), { choice: "2" }, new Date("2026-12-06T13:00:00Z"));
  assert.equal(res.ok, true);
  const text = fs.readFileSync(file, "utf8");
  assert.ok(text.includes("status: answered"));
  assert.ok(text.endsWith("## Answer\nchoice: 2\nanswered: 2026-12-06T13:00:00.000Z\n"));
  assert.deepEqual(fs.readdirSync(dir), ["0012-q.md"]);
  assert.equal(fs.statSync(file).mode & 0o777, 0o640);
  if (res.ok) assert.equal(res.loaded.item.status, "answered");
});

test("writeAnswer goes through a temp file in the same folder and a rename", () => {
  const dir = tmp();
  const file = path.join(dir, "0012-q.md");
  fs.writeFileSync(file, question);
  const inode = fs.statSync(file).ino;
  writeAnswer(loadItem(file), { choice: "1" });
  // A rename puts a new file in place; an in-place write would keep the inode.
  assert.notEqual(fs.statSync(file).ino, inode);
});

test("writeAnswer refuses when the file changed after it was read", () => {
  const dir = tmp();
  const file = path.join(dir, "0012-q.md");
  fs.writeFileSync(file, question);
  const read = loadItem(file);
  const changed = question.replace("seen: false", "") + "\nAdded by the agent.\n";
  fs.writeFileSync(file, changed);
  const res = writeAnswer(read, { choice: "1" });
  assert.equal(res.ok, false);
  if (!res.ok) {
    assert.equal(res.reason, "stale");
    assert.match(res.message, /changed/);
    assert.equal(res.current?.raw, changed);
  }
  assert.equal(fs.readFileSync(file, "utf8"), changed);
  assert.deepEqual(fs.readdirSync(dir), ["0012-q.md"]);
});

test("writeAnswer refuses when the file was deleted", () => {
  const dir = tmp();
  const file = path.join(dir, "0012-q.md");
  fs.writeFileSync(file, question);
  const read = loadItem(file);
  fs.rmSync(file);
  const res = writeAnswer(read, { choice: "1" });
  assert.equal(res.ok, false);
  if (!res.ok) assert.equal(res.reason, "stale");
  assert.deepEqual(fs.readdirSync(dir), []);
});

test("writeAnswer refuses an item that is not open", () => {
  const dir = tmp();
  const file = path.join(dir, "0012-q.md");
  fs.writeFileSync(file, question.replace("status: open", "status: answered"));
  const res = writeAnswer(loadItem(file), { choice: "1" });
  assert.equal(res.ok, false);
  if (!res.ok) assert.equal(res.reason, "not-open");
});

test("writeAnswer reports a bad answer without touching the file", () => {
  const dir = tmp();
  const file = path.join(dir, "0012-q.md");
  fs.writeFileSync(file, question);
  const res = writeAnswer(loadItem(file), { choice: "9" });
  assert.equal(res.ok, false);
  if (!res.ok) assert.equal(res.reason, "invalid");
  assert.equal(fs.readFileSync(file, "utf8"), question);
});
