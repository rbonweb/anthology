// Checks an answer and writes it into the item's text. Pure: no file access, no vscode import.
import { Answer, Item } from "./item";
import { layoutOf, lineText } from "./parse";

export interface AnswerInput {
  /** `N`, `other`, `access-granted` or `skip`. */
  choice?: string;
  text?: string;
  done?: boolean;
}

/** An answer the owner can fix and send again. The message is plain words for the owner. */
export class AnswerError extends Error {}

// CRLF, or one of CR, LF, vertical tab, form feed, NEL, line separator (U+2028), paragraph
// separator (U+2029).
const LINE_BREAKS = new RegExp(
  "\\r\\n|[\\r\\n\\v\\f\\x85" + String.fromCharCode(0x2028, 0x2029) + "]",
  "g",
);

/** All line breaks become "\n". Blank space at both ends is dropped. */
function normalize(text: string | undefined): string {
  return (text ?? "").replace(LINE_BREAKS, "\n").trim();
}

export function buildAnswer(item: Item, input: AnswerInput, now: Date): Answer {
  const text = normalize(input.text);
  const answered = now.toISOString();
  const make = (a: Answer): Answer => (text === "" ? { ...a, answered } : { ...a, text, answered });
  switch (item.kind) {
    case "question": {
      const c = input.choice;
      if (c === "other") {
        if (text === "") throw new AnswerError("Write your answer in the box first.");
        return make({ choice: "other" });
      }
      if (c !== undefined && /^\d+$/.test(c) && item.options.some((o) => o.n === Number(c))) {
        return make({ choice: String(Number(c)) });
      }
      throw new AnswerError("Pick one of the options, or write your own answer.");
    }
    case "task": {
      if (typeof input.done !== "boolean") throw new AnswerError("Choose Done or Not done.");
      return make({ done: input.done });
    }
    case "blocker": {
      const c = input.choice;
      if (c === "access-granted" || c === "skip") return make({ choice: c });
      if (c === "other") {
        if (text === "") throw new AnswerError("Paste the solution in the box first.");
        return make({ choice: "other" });
      }
      throw new AnswerError("Paste a solution, or choose Access granted or Skip it.");
    }
  }
}

function blockLines(a: Answer, eol: string): string[] {
  const out = ["## Answer"];
  if (a.choice !== undefined) out.push(`choice: ${a.choice}`);
  if (a.text !== undefined) {
    // The first line follows the key; every later line is indented by two spaces, so it can never
    // be read as a heading or as a key of its own.
    const [first, ...rest] = a.text.split("\n");
    out.push(`text: ${first}`, ...rest.map((l) => `  ${l}`));
  }
  if (a.done !== undefined) out.push(`done: ${a.done}`);
  if (a.answered !== undefined) out.push(`answered: ${a.answered}`);
  return out.map((l) => l + eol);
}

/**
 * Returns the file text with `status: answered` and the Answer block. Every other line is kept
 * exactly as it was, with its own line ending. New lines use the file's line ending.
 */
export function applyAnswer(raw: string, answer: Answer): string {
  const layout = layoutOf(raw);
  const { eol, fmEnd } = layout;
  const lines = [...layout.lines];
  const block = blockLines(answer, eol);

  const existing = layout.sections.filter((s) => s.name === "answer");
  if (existing.length === 0) {
    const last = lines.length - 1;
    if (!lines[last].endsWith("\n")) lines[last] += eol;
    if (lineText(lines[last]).trim() !== "") lines.push(eol);
    lines.push(...block);
  } else {
    for (let i = existing.length - 1; i >= 0; i--) {
      const s = existing[i];
      const replacement = i === 0 ? (s.end < lines.length ? [...block, eol] : block) : [];
      lines.splice(s.start, s.end - s.start, ...replacement);
    }
  }

  const statusAt = lines.findIndex((l, i) => i > 0 && i < fmEnd && /^status[ \t]*:/.test(l));
  if (statusAt >= 0) {
    const ending = /\r?\n$/.exec(lines[statusAt])?.[0] ?? eol;
    lines[statusAt] = `status: answered${ending}`;
  } else {
    lines.splice(fmEnd, 0, `status: answered${eol}`);
  }
  return lines.join("");
}
