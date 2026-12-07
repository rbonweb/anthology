// The shape of one inbox item. This file has no vscode import: the same code runs in the unit tests.

export type Kind = "question" | "task" | "blocker";
export type Status = "open" | "answered" | "closed";

export const KINDS: readonly Kind[] = ["question", "task", "blocker"];
export const STATUSES: readonly Status[] = ["open", "answered", "closed"];

export interface Option {
  /** The number written in the file (`1. text`). The answer's `choice` refers to it. */
  n: number;
  text: string;
}

export interface Answer {
  /** `N`, `other`, `access-granted` or `skip`. */
  choice?: string;
  text?: string;
  done?: boolean;
  answered?: string;
}

export interface Item {
  id: number;
  kind: Kind;
  status: Status;
  created: string;
  recommended?: number;
  seen?: boolean;
  needed?: string;
  title: string;
  detail: string;
  options: Option[];
  command?: string;
  answer?: Answer;
  /** Front matter keys this extension does not know. They are never changed. */
  extra: Record<string, string>;
}
