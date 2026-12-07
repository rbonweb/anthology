// The detail panel for one item. The page itself comes from core/html.ts; this file only shows it
// and passes the owner's answer to core/store.ts. Messages from the page are data, not commands.
import { randomBytes } from "node:crypto";
import * as vscode from "vscode";
import { AnswerInput } from "./core/answer";
import { renderItemHtml } from "./core/html";
import { Loaded, writeAnswer } from "./core/store";
import { FolderState, InboxModel } from "./model";

const GONE = "This item was removed from the inbox folder.";
const UPDATED = "This item was updated on disk, so the page was reloaded.";

function shortTitle(l: Loaded): string {
  const t = `#${l.item.id} ${l.item.title}`;
  return t.length > 60 ? `${t.slice(0, 60)}...` : t;
}

/** The page sends strings and booleans only. Anything else is dropped. */
function inputFrom(msg: unknown): AnswerInput | undefined {
  if (typeof msg !== "object" || msg === null) return undefined;
  const m = msg as Record<string, unknown>;
  if (m.type !== "answer") return undefined;
  const input: AnswerInput = {};
  if (typeof m.choice === "string") input.choice = m.choice;
  if (typeof m.text === "string") input.text = m.text;
  if (typeof m.done === "boolean") input.done = m.done;
  return input;
}

class ItemPanel {
  private notice: string | undefined;

  constructor(
    readonly panel: vscode.WebviewPanel,
    private loaded: Loaded,
    private readonly folderKey: string,
    private readonly folderName: string,
    private readonly model: InboxModel,
    onClose: () => void,
  ) {
    panel.onDidDispose(onClose);
    panel.webview.onDidReceiveMessage((msg: unknown) => this.onMessage(msg));
    this.render();
  }

  /** The folder was read again: pick up a change made on disk. */
  sync(current: Loaded | undefined): void {
    if (!current) {
      if (this.notice !== GONE) {
        this.notice = GONE;
        this.render();
      }
      return;
    }
    if (current.hash !== this.loaded.hash) {
      this.loaded = current;
      this.notice = UPDATED;
      this.render();
    }
  }

  private render(): void {
    this.panel.title = shortTitle(this.loaded);
    this.panel.webview.html = renderItemHtml(this.loaded.item, {
      nonce: randomBytes(16).toString("hex"),
      folderName: this.folderName,
      notice: this.notice,
    });
  }

  private onMessage(msg: unknown): void {
    const input = inputFrom(msg);
    if (!input) return;
    try {
      const res = writeAnswer(this.loaded, input);
      if (res.ok) {
        this.loaded = res.loaded;
        this.notice = undefined;
        this.render();
        this.model.refreshFolder(this.folderKey);
      } else if (res.reason === "stale") {
        if (res.current) this.loaded = res.current;
        this.notice = res.message;
        if (res.current) this.render();
        else void this.panel.webview.postMessage({ type: "error", message: res.message });
        this.model.refreshFolder(this.folderKey);
      } else {
        void this.panel.webview.postMessage({ type: "error", message: res.message });
      }
    } catch (e) {
      const why = e instanceof Error ? e.message : String(e);
      void this.panel.webview.postMessage({ type: "error", message: `Could not save your answer: ${why}` });
    }
  }
}

export class PanelManager {
  private readonly open = new Map<string, ItemPanel>();

  constructor(private readonly model: InboxModel) {
    model.onDidChange(() => this.syncAll());
  }

  show(state: FolderState, loaded: Loaded): void {
    const key = loaded.file;
    const existing = this.open.get(key);
    if (existing) {
      existing.sync(loaded);
      existing.panel.reveal();
      return;
    }
    const panel = vscode.window.createWebviewPanel(
      "anthologyInbox.item",
      shortTitle(loaded),
      vscode.ViewColumn.Active,
      { enableScripts: true, localResourceRoots: [], retainContextWhenHidden: false },
    );
    const folderKey = state.folder.uri.toString();
    this.open.set(
      key,
      new ItemPanel(panel, loaded, folderKey, state.folder.name, this.model, () => this.open.delete(key)),
    );
  }

  private syncAll(): void {
    for (const [file, p] of this.open) {
      const current = this.model
        .folders()
        .flatMap((s) => s.items)
        .find((l) => l.file === file);
      p.sync(current);
    }
  }
}
