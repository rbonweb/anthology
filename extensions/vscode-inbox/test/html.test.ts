import { test } from "node:test";
import assert from "node:assert/strict";
import { escapeHtml, renderItemHtml } from "../src/core/html";
import { parseItem } from "../src/core/parse";

const HOSTILE = `<img src=x onerror=alert(1)> <script>alert(2)</script> \`\`\` "q" 'a' & </textarea>`;

function hostileItem(kind: string, extra = ""): string {
  return `---
id: 9
kind: ${kind}
status: open
created: 2026-12-06T10:00:00Z
recommended: 2
needed: <b>access</b>
${extra}---
# ${HOSTILE}

${HOSTILE}

## Options
1. ${HOSTILE}
2. second <b>option</b>

## Command
\`\`\`
${HOSTILE}
\`\`\`
`;
}

function render(raw: string): string {
  return renderItemHtml(parseItem(raw, "0009-x.md"), { nonce: "NONCE123", folderName: "my <app>" });
}

test("escapeHtml handles every special character", () => {
  assert.equal(escapeHtml(`<>&"'`), "&lt;&gt;&amp;&quot;&#39;");
});

test("the page has a strict policy and no remote content", () => {
  const html = render(`---
id: 1
kind: question
status: open
created: 2026-12-06T10:00:00Z
---
# Plain

## Options
1. one
`);
  const csp = /Content-Security-Policy" content="([^"]*)"/.exec(html)?.[1] ?? "";
  assert.match(csp, /default-src 'none'/);
  assert.match(csp, /script-src 'nonce-NONCE123'/);
  assert.match(csp, /connect-src 'none'/);
  assert.doesNotMatch(csp, /unsafe-|https?:|\*/);
  assert.doesNotMatch(html.replace(/<script[\s\S]*<\/script>/, ""), /\b(src|href)=/i);
  assert.doesNotMatch(html, /https?:\/\//);
});

for (const kind of ["question", "task", "blocker"]) {
  test(`hostile ${kind} text is escaped everywhere`, () => {
    const html = render(hostileItem(kind));
    // Our one script tag, and nothing else that could run.
    assert.equal(html.match(/<script/g)?.length, 1);
    assert.equal(html.match(/<img/g)?.length ?? 0, 0);
    assert.equal(html.match(/<b>/g)?.length ?? 0, 0);
    assert.ok(html.includes("&lt;img src=x onerror=alert(1)&gt;"));
    assert.ok(html.includes("&lt;script&gt;alert(2)&lt;/script&gt;"));
    // Textareas are ours: item text must not be able to close them.
    assert.equal(html.match(/<\/textarea>/g)?.length, html.match(/<textarea/g)?.length);
  });

  test(`item text never reaches the ${kind} script`, () => {
    const html = render(hostileItem(kind));
    const script = /<script[^>]*>([\s\S]*?)<\/script>/.exec(html)![1];
    assert.doesNotMatch(script, /alert|onerror|second/);
  });
}

test("a question shows the recommended option first, marked, then Other and Send", () => {
  const html = render(hostileItem("question"));
  const first = html.indexOf('data-choice="2"');
  const second = html.indexOf('data-choice="1"');
  assert.ok(first > 0 && second > first);
  const recommended = html.slice(first, second);
  assert.match(recommended, /Recommended/);
  assert.equal(html.match(/Recommended/g)?.length, 1);
  assert.match(html, /data-action="other"/);
  assert.match(html, /Send/);
});

test("a question without a recommendation shows no badge", () => {
  const raw = hostileItem("question").replace("recommended: 2\n", "");
  assert.doesNotMatch(render(raw), /Recommended/);
});

test("a task shows Done, Not done and a note box, and the command as text", () => {
  const html = render(hostileItem("task"));
  assert.match(html, /data-action="done"/);
  assert.match(html, /data-action="notdone"/);
  assert.match(html, /<textarea id="note"/);
  assert.match(html, /<pre[^>]*><code>&lt;img/);
});

test("a blocker shows a solution box, Access granted and Skip it", () => {
  const html = render(hostileItem("blocker"));
  assert.match(html, /<textarea id="solution"/);
  assert.match(html, /data-action="access"[^>]*>Access granted/);
  assert.match(html, /data-action="skip"[^>]*>Skip it/);
  assert.match(html, /&lt;b&gt;access&lt;\/b&gt;/);
});

test("an answered question shows a clear Answered state and no buttons", () => {
  const raw = hostileItem("question")
    .replace("status: open", "status: answered")
    .concat(`\n## Answer\nchoice: other\ntext: ${HOSTILE}\nanswered: 2026-12-06T13:00:00Z\n`);
  const html = render(raw);
  assert.match(html, /Answered/);
  assert.doesNotMatch(html, /data-action=/);
  assert.doesNotMatch(html, /<textarea/);
  assert.ok(html.includes("&lt;script&gt;alert(2)&lt;/script&gt;"));
  assert.equal(html.match(/<script/g)?.length, 1);
});

test("an answered question names the option that was chosen", () => {
  const raw = hostileItem("question")
    .replace("status: open", "status: answered")
    .concat("\n## Answer\nchoice: 2\nanswered: 2026-12-06T13:00:00Z\n");
  assert.match(render(raw), /second &lt;b&gt;option&lt;\/b&gt;/);
});

test("an answered task says Done or Not done", () => {
  const base = hostileItem("task").replace("status: open", "status: answered");
  assert.match(render(base.concat("\n## Answer\ndone: true\n")), /Done/);
  assert.match(render(base.concat("\n## Answer\ndone: false\n")), /Not done/);
});

test("a closed item says Closed and offers nothing", () => {
  const html = render(hostileItem("question").replace("status: open", "status: closed"));
  assert.match(html, /Closed/);
  assert.doesNotMatch(html, /data-action=/);
});

test("a notice is shown escaped", () => {
  const html = renderItemHtml(parseItem(hostileItem("question"), "0009-x.md"), {
    nonce: "N",
    folderName: "f",
    notice: "changed <b>x</b>",
  });
  assert.match(html, /role="alert"[^>]*>changed &lt;b&gt;x&lt;\/b&gt;/);
});

test("the folder name is escaped", () => {
  assert.ok(render(hostileItem("question")).includes("my &lt;app&gt;"));
});
