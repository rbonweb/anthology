// One list per workspace folder, kept fresh by a file watcher. This is the thin vscode layer over
// src/core: it only wires folders, watchers and notifications.
import * as path from "node:path";
import * as vscode from "vscode";
import { Loaded, Problem, inboxDir, loadFolder } from "./core/store";

export interface FolderState {
  folder: vscode.WorkspaceFolder;
  dir: string;
  items: Loaded[];
  problems: Problem[];
  loadedOnce: boolean;
}

const DEBOUNCE_MS = 200;

export class InboxModel implements vscode.Disposable {
  private readonly changed = new vscode.EventEmitter<void>();
  readonly onDidChange = this.changed.event;
  private readonly states = new Map<string, FolderState>();
  private readonly watchers = new Map<string, vscode.Disposable>();
  private readonly timers = new Map<string, NodeJS.Timeout>();

  constructor() {
    this.syncFolders();
  }

  /** Call when the set of workspace folders changes. */
  syncFolders(): void {
    const current = new Map<string, vscode.WorkspaceFolder>();
    for (const f of vscode.workspace.workspaceFolders ?? []) {
      if (f.uri.scheme === "file") current.set(f.uri.toString(), f);
    }
    for (const key of [...this.states.keys()]) {
      if (!current.has(key)) {
        this.watchers.get(key)?.dispose();
        this.watchers.delete(key);
        this.states.delete(key);
      }
    }
    for (const [key, folder] of current) {
      if (this.states.has(key)) continue;
      // The inbox sits in the git top-level of the folder, which can be above the folder itself.
      const dir = inboxDir(folder.uri.fsPath);
      this.states.set(key, { folder, dir, items: [], problems: [], loadedOnce: false });
      const watcher = vscode.workspace.createFileSystemWatcher(
        new vscode.RelativePattern(vscode.Uri.file(path.dirname(path.dirname(dir))), ".anthology/inbox/*.md"),
      );
      const again = () => this.schedule(key);
      this.watchers.set(
        key,
        vscode.Disposable.from(watcher, watcher.onDidCreate(again), watcher.onDidChange(again), watcher.onDidDelete(again)),
      );
      this.reload(key);
    }
    this.changed.fire();
  }

  folders(): FolderState[] {
    return [...this.states.values()];
  }

  stateFor(key: string): FolderState | undefined {
    return this.states.get(key);
  }

  openCount(): number {
    let n = 0;
    for (const s of this.states.values()) n += s.items.filter((l) => l.item.status === "open").length;
    return n;
  }

  refreshAll(): void {
    for (const key of this.states.keys()) this.reload(key);
    this.changed.fire();
  }

  private schedule(key: string): void {
    clearTimeout(this.timers.get(key));
    this.timers.set(
      key,
      setTimeout(() => {
        this.timers.delete(key);
        this.reload(key);
        this.changed.fire();
      }, DEBOUNCE_MS),
    );
  }

  refreshFolder(key: string): void {
    this.reload(key);
    this.changed.fire();
  }

  private reload(key: string): void {
    const state = this.states.get(key);
    if (!state) return;
    const before = new Set(state.items.filter((l) => l.item.status === "open").map((l) => l.name));
    try {
      const { items, problems } = loadFolder(state.dir);
      state.items = items;
      state.problems = problems;
    } catch (e) {
      state.items = [];
      state.problems = [{ name: ".anthology/inbox", message: e instanceof Error ? e.message : String(e) }];
    }
    const first = !state.loadedOnce;
    state.loadedOnce = true;
    if (first) return;
    const fresh = state.items.filter((l) => l.item.status === "open" && !before.has(l.name));
    if (fresh.length > 0) this.announce(state, fresh);
  }

  private announce(state: FolderState, fresh: Loaded[]): void {
    const on = vscode.workspace.getConfiguration("anthologyInbox").get<boolean>("notifyOnNewItem", true);
    if (!on) return;
    const where = (vscode.workspace.workspaceFolders?.length ?? 0) > 1 ? ` (${state.folder.name})` : "";
    if (fresh.length === 1) {
      const l = fresh[0];
      const title = l.item.title.length > 100 ? `${l.item.title.slice(0, 100)}...` : l.item.title;
      void vscode.window
        .showInformationMessage(`New in your inbox${where}: #${l.item.id} ${title}`, "Open")
        .then((pick) => {
          if (pick === "Open") {
            void vscode.commands.executeCommand("anthologyInbox.openItem", state.folder.uri.toString(), l.name);
          }
        });
    } else {
      void vscode.window
        .showInformationMessage(`${fresh.length} new items need you${where}.`, "Show inbox")
        .then((pick) => {
          if (pick === "Show inbox") void vscode.commands.executeCommand("anthologyInbox.items.focus");
        });
    }
  }

  dispose(): void {
    for (const t of this.timers.values()) clearTimeout(t);
    for (const w of this.watchers.values()) w.dispose();
    this.changed.dispose();
  }
}
