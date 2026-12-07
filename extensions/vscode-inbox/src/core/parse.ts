// Reads one inbox file. Item text is untrusted data: nothing here interprets it.
import { Answer, Item, KINDS, Kind, Option, STATUSES, Status } from "./item";

/** A file split into lines that keep their own line ending, so untouched lines stay byte-exact. */
export interface Layout {
  lines: string[];
  /** The line ending to use for lines we add: that of the first line that has one. */
  eol: "\n" | "\r\n";
  /** Index of the closing `---` line of the front matter. */
  fmEnd: number;
  sections: Section[];
  /** Index of the first `## ` heading, or lines.length. */
  firstSection: number;
}

export interface Section {
  /** Heading text, trimmed and lower-cased. */
  name: string;
  /** Index of the heading line. */
  start: number;
  /** Index after the last line of the section. */
  end: number;
}

export function lineText(line: string): string {
  return line.replace(/\r?\n$/, "");
}

const BOM = String.fromCharCode(0xfeff);

function stripBom(s: string): string {
  return s.startsWith(BOM) ? s.slice(1) : s;
}

const FENCE = /^ {0,3}(`{3,}|~{3,})/;

/** Marks which lines sit inside a fenced code block, fence lines included. */
function fenceMask(lines: string[], from: number): boolean[] {
  const mask: boolean[] = new Array(lines.length).fill(false);
  let open: { ch: string; len: number } | undefined;
  for (let i = from; i < lines.length; i++) {
    const text = lineText(lines[i]);
    const m = FENCE.exec(text);
    if (open) {
      mask[i] = true;
      if (m && m[1][0] === open.ch && m[1].length >= open.len && text.trim() === m[1]) {
        open = undefined;
      }
    } else if (m) {
      mask[i] = true;
      open = { ch: m[1][0], len: m[1].length };
    }
  }
  return mask;
}

export function layoutOf(raw: string): Layout {
  const lines: string[] = raw.match(/[^\n]*\n|[^\n]+$/g) ?? [];
  const first = lines.length > 0 ? stripBom(lineText(lines[0])).trim() : "";
  if (first !== "---") {
    throw new Error("The file has no front matter (the --- lines at the top).");
  }
  let fmEnd = -1;
  for (let i = 1; i < lines.length; i++) {
    if (lineText(lines[i]).trim() === "---") {
      fmEnd = i;
      break;
    }
  }
  if (fmEnd < 0) throw new Error("The front matter has no closing --- line.");
  const withEnding = lines.find((l) => l.endsWith("\n"));
  const eol = withEnding?.endsWith("\r\n") ? "\r\n" : "\n";

  const mask = fenceMask(lines, fmEnd + 1);
  const sections: Section[] = [];
  for (let i = fmEnd + 1; i < lines.length; i++) {
    if (mask[i]) continue;
    const m = /^##[ \t]+(.*?)[ \t]*#*[ \t]*$/.exec(lineText(lines[i]));
    if (m) sections.push({ name: m[1].trim().toLowerCase(), start: i, end: lines.length });
  }
  for (let s = 0; s + 1 < sections.length; s++) sections[s].end = sections[s + 1].start;
  const firstSection = sections.length > 0 ? sections[0].start : lines.length;
  return { lines, eol, fmEnd, sections, firstSection };
}

function unquote(v: string): string {
  const t = v.trim();
  if (t.length >= 2 && (t[0] === '"' || t[0] === "'") && t[t.length - 1] === t[0]) {
    return t.slice(1, -1);
  }
  return t;
}

function toInt(v: string | undefined): number | undefined {
  return v !== undefined && /^\d+$/.test(v) ? Number(v) : undefined;
}

function toBool(v: string | undefined): boolean | undefined {
  return v === "true" ? true : v === "false" ? false : undefined;
}

const KNOWN = new Set(["id", "kind", "status", "created", "recommended", "seen", "needed"]);

function trimBlank(lines: string[]): string {
  let a = 0;
  let b = lines.length;
  while (a < b && lines[a].trim() === "") a++;
  while (b > a && lines[b - 1].trim() === "") b--;
  return lines.slice(a, b).join("\n");
}

export function parseItem(raw: string, fileName: string): Item {
  const layout = layoutOf(raw);
  const { lines, fmEnd } = layout;

  const fm: Record<string, string> = {};
  for (let i = 1; i < fmEnd; i++) {
    const m = /^([A-Za-z_][\w-]*)[ \t]*:[ \t]*(.*)$/.exec(lineText(lines[i]));
    if (m) fm[m[1]] = unquote(m[2]);
  }

  const kind = fm.kind as Kind | undefined;
  if (!kind || !KINDS.includes(kind)) {
    throw new Error(`Unknown kind "${fm.kind ?? ""}" (expected question, task or blocker).`);
  }
  const status = (fm.status ?? "open") as Status;
  if (!STATUSES.includes(status)) {
    throw new Error(`Unknown status "${fm.status}" (expected open, answered or closed).`);
  }
  const fromName = /^(\d+)-/.exec(fileName);
  const id = toInt(fm.id) ?? (fromName ? Number(fromName[1]) : undefined);
  if (id === undefined) throw new Error("The item has no id.");

  const extra: Record<string, string> = {};
  for (const [k, v] of Object.entries(fm)) if (!KNOWN.has(k)) extra[k] = v;

  const mask = fenceMask(lines, fmEnd + 1);
  let title: string | undefined;
  let titleLine = -1;
  for (let i = fmEnd + 1; i < layout.firstSection; i++) {
    if (mask[i]) continue;
    const m = /^#[ \t]+(.*?)[ \t]*$/.exec(lineText(lines[i]));
    if (m) {
      title = m[1];
      titleLine = i;
      break;
    }
  }

  const pre: string[] = [];
  for (let i = fmEnd + 1; i < layout.firstSection; i++) {
    if (i !== titleLine) pre.push(lineText(lines[i]));
  }
  const detailParts = [trimBlank(pre)];

  let options: Option[] = [];
  let command: string | undefined;
  let answer: Answer | undefined;
  for (const s of layout.sections) {
    const body = lines.slice(s.start + 1, s.end).map(lineText);
    if (s.name === "options") {
      options = [];
      for (const l of body) {
        const m = /^[ \t]*(\d+)[.)][ \t]+(.*\S)[ \t]*$/.exec(l);
        if (m) options.push({ n: Number(m[1]), text: m[2] });
      }
    } else if (s.name === "command") {
      command = commandOf(body);
    } else if (s.name === "answer") {
      answer = answerOf(body);
    } else {
      detailParts.push(trimBlank(lines.slice(s.start, s.end).map(lineText)));
    }
  }

  return {
    id,
    kind,
    status,
    created: fm.created ?? "",
    recommended: toInt(fm.recommended),
    seen: toBool(fm.seen),
    needed: fm.needed,
    title: title ?? fileName.replace(/^\d+-/, "").replace(/\.md$/, ""),
    detail: detailParts.filter((p) => p !== "").join("\n\n"),
    options,
    command,
    answer,
    extra,
  };
}

function commandOf(body: string[]): string | undefined {
  const open = body.findIndex((l) => FENCE.test(l));
  if (open < 0) {
    const t = trimBlank(body);
    return t === "" ? undefined : t;
  }
  const m = FENCE.exec(body[open]);
  const fence = m![1];
  const inner: string[] = [];
  for (let i = open + 1; i < body.length; i++) {
    const t = body[i].trim();
    if (t[0] === fence[0] && t.length >= fence.length && t === t[0].repeat(t.length)) break;
    inner.push(body[i]);
  }
  return inner.join("\n");
}

/**
 * A `text:` value may run over several lines: every line after the first is indented by two
 * spaces. The indent is removed and the lines are joined with a newline. An empty line in the
 * middle counts as part of the text when an indented line follows it.
 */
function answerOf(body: string[]): Answer {
  const a: Answer = {};
  for (let i = 0; i < body.length; i++) {
    const m = /^(choice|text|done|answered)[ \t]*:[ \t]*(.*?)[ \t]*$/.exec(body[i]);
    if (!m) continue;
    if (m[1] === "choice") a.choice = m[2];
    else if (m[1] === "answered") a.answered = m[2];
    else if (m[1] === "done") a.done = toBool(m[2]);
    else {
      const parts = m[2] === "" ? [] : [m[2]];
      while (i + 1 < body.length) {
        const next = body[i + 1];
        if (next.startsWith("  ")) {
          parts.push(next.slice(2));
          i++;
        } else if (next.trim() === "") {
          let k = i + 1;
          while (k < body.length && body[k].trim() === "") k++;
          if (k < body.length && body[k].startsWith("  ")) {
            while (i + 1 < k) {
              parts.push("");
              i++;
            }
          } else break;
        } else break;
      }
      while (parts.length > 0 && parts[parts.length - 1].trim() === "") parts.pop();
      a.text = parts.join("\n");
    }
  }
  return a;
}
