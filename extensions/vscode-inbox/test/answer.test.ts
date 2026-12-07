import { test } from "node:test";
import assert from "node:assert/strict";
import { applyAnswer, buildAnswer, AnswerError } from "../src/core/answer";
import { parseItem } from "../src/core/parse";

const NOW = new Date("2026-12-06T13:00:00.000Z");

const question = `---
id: 12
kind: question
status: open
created: 2026-12-06T10:00:00Z
recommended: 2
seen: false
mood: calm
---
# Which color?

Detail text.

## Options
1. Keep gray
2. Make it green
`;

const task = `---
id: 3
kind: task
status: open
created: 2026-12-06T11:00:00Z
---
# Merge it

## Command
\`\`\`
gh pr merge 45
\`\`\`
`;

const blocker = `---
id: 7
kind: blocker
status: open
created: 2026-12-06T12:00:00Z
needed: access
---
# CI is stuck
`;

test("a question answer adds the block and flips only the status", () => {
  const out = applyAnswer(question, buildAnswer(parseItem(question, "0012-q.md"), { choice: "2" }, NOW));
  assert.equal(
    out,
    question.replace("status: open", "status: answered") +
      "\n## Answer\nchoice: 2\nanswered: 2026-12-06T13:00:00.000Z\n",
  );
});

test("other fields and unknown keys stay byte-exact", () => {
  const out = applyAnswer(question, buildAnswer(parseItem(question, "0012-q.md"), { choice: "1" }, NOW));
  for (const line of ["id: 12", "kind: question", "created: 2026-12-06T10:00:00Z", "recommended: 2", "seen: false", "mood: calm"]) {
    assert.ok(out.includes(`\n${line}\n`), line);
  }
  assert.ok(out.startsWith("---\nid: 12\n"));
});

test("Other needs text and writes choice: other", () => {
  const item = parseItem(question, "0012-q.md");
  assert.throws(() => buildAnswer(item, { choice: "other", text: "  " }, NOW), AnswerError);
  const a = buildAnswer(item, { choice: "other", text: "use red" }, NOW);
  assert.deepEqual(a, { choice: "other", text: "use red", answered: NOW.toISOString() });
});

test("a choice outside the option list is refused", () => {
  const item = parseItem(question, "0012-q.md");
  assert.throws(() => buildAnswer(item, { choice: "3" }, NOW), AnswerError);
  assert.throws(() => buildAnswer(item, { choice: "skip" }, NOW), AnswerError);
  assert.throws(() => buildAnswer(item, {}, NOW), AnswerError);
});

test("a task answer writes done and the note", () => {
  const item = parseItem(task, "0003-t.md");
  const out = applyAnswer(task, buildAnswer(item, { done: false, text: "not yet" }, NOW));
  assert.ok(out.includes("status: answered\n"));
  assert.ok(out.endsWith("## Answer\ntext: not yet\ndone: false\nanswered: 2026-12-06T13:00:00.000Z\n"));
  assert.throws(() => buildAnswer(item, { choice: "1" }, NOW), AnswerError);
});

test("a blocker takes access-granted, skip, or pasted text", () => {
  const item = parseItem(blocker, "0007-b.md");
  assert.deepEqual(buildAnswer(item, { choice: "access-granted" }, NOW).choice, "access-granted");
  assert.deepEqual(buildAnswer(item, { choice: "skip" }, NOW).choice, "skip");
  assert.deepEqual(buildAnswer(item, { choice: "other", text: "set FOO in CI" }, NOW).text, "set FOO in CI");
  assert.throws(() => buildAnswer(item, { choice: "other" }, NOW), AnswerError);
  assert.throws(() => buildAnswer(item, { choice: "1" }, NOW), AnswerError);
});

test("multi-line text: first line after text:, the others indented by two spaces", () => {
  const item = parseItem(question, "0012-q.md");
  const a = buildAnswer(item, { choice: "other", text: "line one\r\n\r\nline two\n## Answer\nchoice: 1\n" }, NOW);
  assert.equal(a.text, "line one\n\nline two\n## Answer\nchoice: 1");
  const out = applyAnswer(question, a);
  assert.ok(
    out.endsWith(
      "## Answer\nchoice: other\ntext: line one\n  \n  line two\n  ## Answer\n  choice: 1\nanswered: 2026-12-06T13:00:00.000Z\n",
    ),
  );
  // The indented lines can never become a heading or a key of their own.
  assert.equal(out.match(/^## Answer$/gm)?.length, 1);
  const back = parseItem(out, "0012-q.md").answer;
  assert.equal(back?.choice, "other");
  assert.equal(back?.text, "line one\n\nline two\n## Answer\nchoice: 1");
  assert.equal(back?.answered, "2026-12-06T13:00:00.000Z");
});

test("multi-line text in a CRLF file uses CRLF and reads back with plain newlines", () => {
  const crlf = question.replace(/\n/g, "\r\n");
  const a = buildAnswer(parseItem(crlf, "0012-q.md"), { choice: "other", text: "a\nb" }, NOW);
  const out = applyAnswer(crlf, a);
  assert.ok(out.includes("text: a\r\n  b\r\nanswered:"));
  assert.ok(!/[^\r]\n/.test(out));
  assert.equal(parseItem(out, "0012-q.md").answer?.text, "a\nb");
});

test("hostile multi-line text with fences, HTML and keys reads back the same", () => {
  const item = parseItem(question, "0012-q.md");
  const text = "<script>x</script>\n```\n## Notes\nanswered: never\n  indented\n```";
  const out = applyAnswer(question, buildAnswer(item, { choice: "other", text }, NOW));
  const back = parseItem(out, "0012-q.md");
  assert.equal(back.answer?.text, text);
  assert.equal(back.answer?.answered, NOW.toISOString());
  assert.equal(back.status, "answered");
});

test("hostile text with HTML and backticks is written as plain text and read back the same", () => {
  const item = parseItem(question, "0012-q.md");
  const text = '<script>alert("x")</script> ``` `rm -rf /` ---';
  const out = applyAnswer(question, buildAnswer(item, { choice: "other", text }, NOW));
  const back = parseItem(out, "0012-q.md");
  assert.equal(back.answer?.text, text);
  assert.equal(back.status, "answered");
});

test("CRLF files get CRLF lines, and old lines keep their endings", () => {
  const crlf = question.replace(/\n/g, "\r\n");
  const out = applyAnswer(crlf, buildAnswer(parseItem(crlf, "0012-q.md"), { choice: "1" }, NOW));
  assert.ok(out.startsWith("---\r\nid: 12\r\n"));
  assert.ok(out.includes("status: answered\r\n"));
  assert.ok(out.endsWith("## Answer\r\nchoice: 1\r\nanswered: 2026-12-06T13:00:00.000Z\r\n"));
  assert.ok(!/[^\r]\n/.test(out));
});

test("a file with no final newline still gets a clean block", () => {
  const raw = question.trimEnd();
  const out = applyAnswer(raw, buildAnswer(parseItem(raw, "0012-q.md"), { choice: "1" }, NOW));
  assert.ok(out.includes("2. Make it green\n\n## Answer\nchoice: 1\n"));
});

test("a status line missing from the front matter is added", () => {
  const raw = question.replace("status: open\n", "");
  const out = applyAnswer(raw, buildAnswer(parseItem(raw, "0012-q.md"), { choice: "1" }, NOW));
  assert.equal(parseItem(out, "0012-q.md").status, "answered");
});

test("an empty Answer heading is replaced, not duplicated, and sections after it survive", () => {
  const raw = question + "\n## Answer\n\n## Notes\nkeep me\n";
  const out = applyAnswer(raw, buildAnswer(parseItem(raw, "0012-q.md"), { choice: "1" }, NOW));
  assert.equal(out.match(/^## Answer$/gm)?.length, 1);
  assert.ok(out.includes("## Notes\nkeep me\n"));
  assert.equal(parseItem(out, "0012-q.md").answer?.choice, "1");
});

test("an Answer heading inside a code fence is not mistaken for the block", () => {
  const raw = task + "\n```\n## Answer\n```\n";
  const out = applyAnswer(raw, buildAnswer(parseItem(raw, "0003-t.md"), { done: true }, NOW));
  assert.equal(out.match(/^## Answer$/gm)?.length, 2);
  assert.equal(parseItem(out, "0003-t.md").answer?.done, true);
});
