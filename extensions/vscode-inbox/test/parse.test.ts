import { test } from "node:test";
import assert from "node:assert/strict";
import { parseItem } from "../src/core/parse";

const question = `---
id: 12
kind: question
status: open
created: 2026-12-06T10:00:00Z
recommended: 2
seen: false
---
# Which color for the button?

The checkout button is gray today.
Customers may miss it.

## Options
1. Keep gray
2. Make it green
3. Make it blue
`;

test("parses a question with options and the recommended one", () => {
  const item = parseItem(question, "0012-button-color.md");
  assert.equal(item.id, 12);
  assert.equal(item.kind, "question");
  assert.equal(item.status, "open");
  assert.equal(item.created, "2026-12-06T10:00:00Z");
  assert.equal(item.recommended, 2);
  assert.equal(item.seen, false);
  assert.equal(item.title, "Which color for the button?");
  assert.equal(item.detail, "The checkout button is gray today.\nCustomers may miss it.");
  assert.deepEqual(item.options, [
    { n: 1, text: "Keep gray" },
    { n: 2, text: "Make it green" },
    { n: 3, text: "Make it blue" },
  ]);
  assert.equal(item.answer, undefined);
});

test("parses a task with a fenced command", () => {
  const raw = `---
id: 3
kind: task
status: open
created: 2026-12-06T11:00:00Z
---
# Merge the pull request

Merge #45 and then run:

## Command
\`\`\`sh
gh pr merge 45 --squash
echo "## not a heading"
\`\`\`
`;
  const item = parseItem(raw, "0003-merge.md");
  assert.equal(item.kind, "task");
  assert.equal(item.command, 'gh pr merge 45 --squash\necho "## not a heading"');
  assert.equal(item.detail, "Merge #45 and then run:");
  assert.deepEqual(item.options, []);
});

test("parses a blocker with the needed field", () => {
  const raw = `---
id: 7
kind: blocker
status: open
created: 2026-12-06T12:00:00Z
needed: access
---
# CI cannot reach the registry

Two pull requests wait.
`;
  const item = parseItem(raw, "0007-ci.md");
  assert.equal(item.kind, "blocker");
  assert.equal(item.needed, "access");
  assert.equal(item.detail, "Two pull requests wait.");
});

test("missing optional fields stay undefined", () => {
  const raw = `---
id: 1
kind: question
status: open
created: 2026-12-06T10:00:00Z
---
# Only a title
`;
  const item = parseItem(raw, "0001-only.md");
  assert.equal(item.recommended, undefined);
  assert.equal(item.seen, undefined);
  assert.equal(item.needed, undefined);
  assert.equal(item.detail, "");
  assert.deepEqual(item.options, []);
});

test("falls back to the file name number when id is missing", () => {
  const raw = `---
kind: task
status: open
created: 2026-12-06T10:00:00Z
---
# No id
`;
  assert.equal(parseItem(raw, "0042-no-id.md").id, 42);
});

test("keeps unknown keys", () => {
  const raw = `---
id: 5
kind: question
status: open
created: 2026-12-06T10:00:00Z
mood: calm
---
# Extra
`;
  assert.deepEqual(parseItem(raw, "0005-x.md").extra, { mood: "calm" });
});

test("reads an Answer block", () => {
  const raw = `---
id: 12
kind: question
status: answered
created: 2026-12-06T10:00:00Z
---
# Q

## Options
1. a
2. b

## Answer
choice: other
text: use red
answered: 2026-12-06T13:00:00Z
`;
  const item = parseItem(raw, "0012-q.md");
  assert.equal(item.status, "answered");
  assert.deepEqual(item.answer, {
    choice: "other",
    text: "use red",
    answered: "2026-12-06T13:00:00Z",
  });
});

test("reads done in an Answer block", () => {
  const raw = `---
id: 3
kind: task
status: answered
created: 2026-12-06T10:00:00Z
---
# T

## Answer
done: false
text: not yet
answered: 2026-12-06T13:00:00Z
`;
  assert.equal(parseItem(raw, "0003-t.md").answer?.done, false);
});

const multiLine = `---
id: 12
kind: question
status: answered
created: 2026-12-06T10:00:00Z
---
# Q

## Answer
choice: other
text: first line
  second line
    indented more

  after a blank line
answered: 2026-12-06T13:00:00Z
`;

test("joins a text value that runs over several indented lines", () => {
  const a = parseItem(multiLine, "0012-q.md").answer;
  assert.equal(a?.text, "first line\nsecond line\n  indented more\n\nafter a blank line");
  assert.equal(a?.answered, "2026-12-06T13:00:00Z");
  assert.equal(a?.choice, "other");
});

test("joins a multi-line text value in a CRLF file", () => {
  const a = parseItem(multiLine.replace(/\n/g, "\r\n"), "0012-q.md").answer;
  assert.equal(a?.text, "first line\nsecond line\n  indented more\n\nafter a blank line");
});

test("a text value may start on the line after the key", () => {
  const raw = multiLine.replace("text: first line\n  second line", "text:\n  second line");
  assert.equal(parseItem(raw, "0012-q.md").answer?.text, "second line\n  indented more\n\nafter a blank line");
});

test("reads CRLF files", () => {
  const raw = question.replace(/\n/g, "\r\n");
  const item = parseItem(raw, "0012-button-color.md");
  assert.equal(item.id, 12);
  assert.equal(item.title, "Which color for the button?");
  assert.equal(item.options.length, 3);
  assert.equal(item.options[2].text, "Make it blue");
  assert.equal(item.detail, "The checkout button is gray today.\nCustomers may miss it.");
});

test("a heading inside a fence does not end the section", () => {
  const raw = `---
id: 2
kind: task
status: open
created: 2026-12-06T10:00:00Z
---
# T

\`\`\`
## Answer
\`\`\`

## Command
\`\`\`
ls
\`\`\`
`;
  const item = parseItem(raw, "0002-t.md");
  assert.equal(item.answer, undefined);
  assert.equal(item.command, "ls");
  assert.match(item.detail, /## Answer/);
});

test("throws on a file without front matter", () => {
  assert.throws(() => parseItem("# just text\n", "0001-x.md"), /front matter/);
});

test("throws on an unknown kind", () => {
  const raw = `---
id: 1
kind: poem
status: open
---
# x
`;
  assert.throws(() => parseItem(raw, "0001-x.md"), /kind/);
});

test("hostile text stays plain data", () => {
  const raw = `---
id: 9
kind: question
status: open
created: 2026-12-06T10:00:00Z
---
# <img src=x onerror=alert(1)> \`rm -rf /\`

<script>alert(1)</script> and \`\`\`backticks\`\`\`

## Options
1. <b>bold</b>
`;
  const item = parseItem(raw, "0009-x.md");
  assert.equal(item.title, "<img src=x onerror=alert(1)> `rm -rf /`");
  assert.match(item.detail, /<script>alert\(1\)<\/script>/);
  assert.equal(item.options[0].text, "<b>bold</b>");
});

test("reads a file that starts with a byte order mark", () => {
  const bom = String.fromCharCode(0xfeff);
  assert.equal(parseItem(bom + question, "0012-q.md").id, 12);
});
