// Builds the HTML for the detail panel. Item text is untrusted: every piece of it goes through
// escapeHtml and is shown as text. It never reaches the script, an attribute without escaping, or
// a style. No vscode import: the same code runs in the unit tests.
import { Item, Kind, Option } from "./item";

export function escapeHtml(s: string): string {
  return s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

export interface RenderOptions {
  /** A fresh random value for every render. It is the only thing that lets the script and style run. */
  nonce: string;
  folderName: string;
  /** A message above the item, such as "this item changed". Shown as text. */
  notice?: string;
}

const KIND_LABEL: Record<Kind, string> = { question: "Question", task: "Task", blocker: "Blocker" };

const NEEDED_LABEL: Record<string, string> = {
  access: "Access",
  fix: "A fix",
  decision: "A decision",
  skip: "A decision to skip it",
};

const STYLE = `
  body { font-family: var(--vscode-font-family); font-size: var(--vscode-font-size); color: var(--vscode-foreground); padding: 0 20px 32px; }
  main { max-width: 46rem; }
  .meta { color: var(--vscode-descriptionForeground); margin: 16px 0 0; }
  h1 { font-size: 1.5em; font-weight: 600; margin: 4px 0 12px; overflow-wrap: anywhere; }
  .detail { white-space: pre-wrap; overflow-wrap: anywhere; line-height: 1.5; }
  h2 { font-size: 1.05em; font-weight: 600; margin: 24px 0 8px; }
  .notice { border: 1px solid var(--vscode-inputValidation-warningBorder); background: var(--vscode-inputValidation-warningBackground); padding: 8px 12px; margin: 12px 0; white-space: pre-wrap; }
  .state { border: 1px solid var(--vscode-panel-border); border-left: 4px solid var(--vscode-charts-green); padding: 10px 14px; margin: 20px 0; }
  .state.closed { border-left-color: var(--vscode-descriptionForeground); }
  .state p { margin: 6px 0 0; white-space: pre-wrap; overflow-wrap: anywhere; }
  .choices { display: flex; flex-direction: column; gap: 8px; align-items: stretch; }
  button { font: inherit; cursor: pointer; padding: 8px 12px; text-align: left; border: 1px solid var(--vscode-button-border, transparent); color: var(--vscode-button-secondaryForeground); background: var(--vscode-button-secondaryBackground); }
  button:hover:not(:disabled) { background: var(--vscode-button-secondaryHoverBackground); }
  button.primary { color: var(--vscode-button-foreground); background: var(--vscode-button-background); }
  button.primary:hover:not(:disabled) { background: var(--vscode-button-hoverBackground); }
  button:disabled { opacity: 0.6; cursor: default; }
  button:focus-visible, textarea:focus-visible { outline: 1px solid var(--vscode-focusBorder); outline-offset: 2px; }
  .badge { margin-left: 8px; padding: 1px 6px; font-size: 0.85em; border: 1px solid currentColor; border-radius: 3px; }
  .n { display: inline-block; min-width: 1.5em; opacity: 0.8; }
  .row { display: flex; gap: 8px; flex-wrap: wrap; margin-top: 8px; }
  label { display: block; margin: 20px 0 6px; font-weight: 600; }
  textarea { box-sizing: border-box; width: 100%; min-height: 5em; font: inherit; color: var(--vscode-input-foreground); background: var(--vscode-input-background); border: 1px solid var(--vscode-input-border, var(--vscode-panel-border)); padding: 6px; }
  pre { overflow-x: auto; padding: 10px; background: var(--vscode-textCodeBlock-background); }
  code { font-family: var(--vscode-editor-font-family); }
  #msg { color: var(--vscode-errorForeground); min-height: 1.4em; margin-top: 12px; white-space: pre-wrap; }
`;

// A fixed script. It reads the buttons' data attributes and the text boxes, and posts a message.
// It holds no item text. It writes only with textContent.
const SCRIPT = `
(function () {
  var vscode = acquireVsCodeApi();
  var times = document.querySelectorAll("time[datetime]");
  for (var i = 0; i < times.length; i++) {
    var d = new Date(times[i].getAttribute("datetime"));
    if (!isNaN(d.getTime())) times[i].textContent = d.toLocaleString();
  }
  var msg = document.getElementById("msg");
  function box(id) { var e = document.getElementById(id); return e ? e.value : ""; }
  function setBusy(busy) {
    var all = document.querySelectorAll("button");
    for (var i = 0; i < all.length; i++) all[i].disabled = busy;
  }
  document.addEventListener("click", function (ev) {
    var b = ev.target && ev.target.closest ? ev.target.closest("button[data-action]") : null;
    if (!b || b.disabled) return;
    var a = b.getAttribute("data-action");
    var m = { type: "answer" };
    if (a === "choose") m.choice = b.getAttribute("data-choice");
    else if (a === "other") { m.choice = "other"; m.text = box("other"); }
    else if (a === "done" || a === "notdone") { m.done = a === "done"; m.text = box("note"); }
    else if (a === "access") { m.choice = "access-granted"; m.text = box("solution"); }
    else if (a === "skip") { m.choice = "skip"; m.text = box("solution"); }
    else if (a === "solution") { m.choice = "other"; m.text = box("solution"); }
    else return;
    msg.textContent = "";
    setBusy(true);
    vscode.postMessage(m);
  });
  window.addEventListener("message", function (ev) {
    if (ev.data && ev.data.type === "error") {
      msg.textContent = String(ev.data.message);
      setBusy(false);
    }
  });
})();
`;

function orderedOptions(item: Item): Option[] {
  const first = item.options.filter((o) => o.n === item.recommended);
  const rest = item.options.filter((o) => o.n !== item.recommended);
  return [...first, ...rest];
}

function optionButton(item: Item, o: Option): string {
  const badge = o.n === item.recommended ? '<span class="badge">Recommended</span>' : "";
  const cls = o.n === item.recommended ? ' class="primary"' : "";
  return `<button${cls} data-action="choose" data-choice="${Number(o.n)}"><span class="n">${Number(o.n)}.</span>${escapeHtml(o.text)}${badge}</button>`;
}

function textBox(id: string, label: string): string {
  return `<label for="${id}">${label}</label><textarea id="${id}" rows="4"></textarea>`;
}

function openArea(item: Item): string {
  switch (item.kind) {
    case "question":
      return [
        "<h2>Your answer</h2>",
        `<div class="choices">${orderedOptions(item).map((o) => optionButton(item, o)).join("")}</div>`,
        textBox("other", "Other (write your own answer)"),
        '<div class="row"><button class="primary" data-action="other">Send</button></div>',
      ].join("");
    case "task":
      return [
        item.command === undefined
          ? ""
          : `<h2>What to run</h2><pre><code>${escapeHtml(item.command)}</code></pre>`,
        "<h2>Your answer</h2>",
        '<div class="row"><button class="primary" data-action="done">Done</button><button data-action="notdone">Not done</button></div>',
        textBox("note", "Note (optional)"),
      ].join("");
    case "blocker": {
      const needed =
        item.needed === undefined
          ? ""
          : `<h2>What is needed</h2><p>${escapeHtml(NEEDED_LABEL[item.needed] ?? item.needed)}</p>`;
      return [
        needed,
        "<h2>Your answer</h2>",
        textBox("solution", "Paste the solution (optional for the two buttons below)"),
        '<div class="row"><button class="primary" data-action="solution">Send</button>' +
          '<button data-action="access">Access granted</button>' +
          '<button data-action="skip">Skip it</button></div>',
      ].join("");
    }
  }
}

function timeTag(iso: string | undefined): string {
  return iso ? `<time datetime="${escapeHtml(iso)}">${escapeHtml(iso)}</time>` : "";
}

function answeredArea(item: Item): string {
  const a = item.answer;
  const lines: string[] = [];
  if (a) {
    if (item.kind === "task") {
      if (a.done !== undefined) lines.push(a.done ? "Marked Done." : "Marked Not done.");
    } else if (a.choice === "other") {
      lines.push(item.kind === "blocker" ? "You sent a solution." : "You wrote your own answer.");
    } else if (a.choice === "access-granted") {
      lines.push("You said access is granted.");
    } else if (a.choice === "skip") {
      lines.push("You chose to skip it.");
    } else if (a.choice !== undefined) {
      const o = item.options.find((x) => String(x.n) === a.choice);
      lines.push(o ? `You chose: ${o.n}. ${o.text}` : `You chose option ${a.choice}.`);
    }
    if (a.text !== undefined) lines.push(a.text);
  }
  const body = lines.map((l) => `<p>${escapeHtml(l)}</p>`).join("");
  const when = a?.answered ? ` ${timeTag(a.answered)}` : "";
  return `<div class="state" role="status"><strong>Answered</strong>${when}${body}</div>`;
}

function closedArea(): string {
  return '<div class="state closed" role="status"><strong>Closed</strong><p>This item was closed. Nothing more to do.</p></div>';
}

export function renderItemHtml(item: Item, opts: RenderOptions): string {
  const n = escapeHtml(opts.nonce);
  const csp = [
    "default-src 'none'",
    `style-src 'nonce-${n}'`,
    `script-src 'nonce-${n}'`,
    "img-src 'none'",
    "font-src 'none'",
    "connect-src 'none'",
    "form-action 'none'",
    "base-uri 'none'",
  ].join("; ");
  const area =
    item.status === "open" ? openArea(item) : item.status === "answered" ? answeredArea(item) : closedArea();
  const notice = opts.notice ? `<div class="notice" role="alert">${escapeHtml(opts.notice)}</div>` : "";
  const detail = item.detail === "" ? "" : `<p class="detail">${escapeHtml(item.detail)}</p>`;
  const title = `#${Number(item.id)} ${item.title}`;
  return `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${csp}">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${escapeHtml(title)}</title>
<style nonce="${n}">${STYLE}</style>
</head>
<body>
<main>
<p class="meta">${KIND_LABEL[item.kind]} &middot; ${escapeHtml(opts.folderName)} &middot; ${timeTag(item.created)}</p>
<h1>${escapeHtml(title)}</h1>
${notice}
${detail}
${area}
<p id="msg" role="status"></p>
</main>
<script nonce="${n}">${SCRIPT}</script>
</body>
</html>
`;
}
