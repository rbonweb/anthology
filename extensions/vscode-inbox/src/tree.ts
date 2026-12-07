// The side-bar list: Open and Answered groups, one list per workspace folder.
import * as vscode from "vscode";
import { Kind } from "./core/item";
import { Loaded } from "./core/store";
import { FolderState, InboxModel } from "./model";

type Node =
  | { type: "folder"; key: string }
  | { type: "group"; key: string; group: "open" | "answered" | "problems" }
  | { type: "item"; key: string; loaded: Loaded }
  | { type: "problem"; name: string; message: string };

const ICON: Record<Kind, string> = { question: "question", task: "checklist", blocker: "warning" };
const KIND_LABEL: Record<Kind, string> = { question: "Question", task: "Task", blocker: "Blocker" };

export class InboxTree implements vscode.TreeDataProvider<Node> {
  private readonly changed = new vscode.EventEmitter<void>();
  readonly onDidChangeTreeData = this.changed.event;

  constructor(private readonly model: InboxModel) {
    model.onDidChange(() => this.changed.fire());
  }

  private multi(): boolean {
    return this.model.folders().length > 1;
  }

  private hasAnything(): boolean {
    return this.model.folders().some((s) => s.items.length > 0 || s.problems.length > 0);
  }

  getChildren(node?: Node): Node[] {
    if (!this.hasAnything()) return [];
    if (!node) {
      const states = this.model.folders();
      if (this.multi()) return states.map((s) => ({ type: "folder", key: s.folder.uri.toString() }));
      return states.length === 1 ? this.groups(states[0]) : [];
    }
    const state = "key" in node ? this.model.stateFor(node.key) : undefined;
    if (!state) return [];
    if (node.type === "folder") return this.groups(state);
    if (node.type === "group") {
      if (node.group === "problems") {
        return state.problems.map((p) => ({ type: "problem", name: p.name, message: p.message }));
      }
      const open = node.group === "open";
      const list = state.items.filter((l) => (l.item.status === "open") === open);
      list.sort((a, b) => (open ? a.item.id - b.item.id : b.item.id - a.item.id));
      return list.map((loaded) => ({ type: "item", key: node.key, loaded }));
    }
    return [];
  }

  private groups(state: FolderState): Node[] {
    const key = state.folder.uri.toString();
    const out: Node[] = [];
    if (state.items.some((l) => l.item.status === "open")) out.push({ type: "group", key, group: "open" });
    if (state.items.some((l) => l.item.status !== "open")) out.push({ type: "group", key, group: "answered" });
    if (state.problems.length > 0) out.push({ type: "group", key, group: "problems" });
    return out;
  }

  getTreeItem(node: Node): vscode.TreeItem {
    switch (node.type) {
      case "folder": {
        const s = this.model.stateFor(node.key)!;
        const open = s.items.filter((l) => l.item.status === "open").length;
        const t = new vscode.TreeItem(s.folder.name, vscode.TreeItemCollapsibleState.Expanded);
        t.description = open > 0 ? `${open} open` : "nothing open";
        t.iconPath = new vscode.ThemeIcon("root-folder");
        return t;
      }
      case "group": {
        const s = this.model.stateFor(node.key)!;
        const n =
          node.group === "problems"
            ? s.problems.length
            : s.items.filter((l) => (l.item.status === "open") === (node.group === "open")).length;
        const label =
          node.group === "open" ? "Open" : node.group === "answered" ? "Answered" : "Could not read";
        const t = new vscode.TreeItem(
          `${label} (${n})`,
          node.group === "answered" ? vscode.TreeItemCollapsibleState.Collapsed : vscode.TreeItemCollapsibleState.Expanded,
        );
        t.contextValue = node.group;
        return t;
      }
      case "item": {
        const { item, name } = node.loaded;
        const t = new vscode.TreeItem(`#${item.id} ${item.title}`, vscode.TreeItemCollapsibleState.None);
        t.iconPath = new vscode.ThemeIcon(ICON[item.kind]);
        t.description = item.status === "closed" ? `${KIND_LABEL[item.kind]}, closed` : KIND_LABEL[item.kind];
        t.tooltip = `${KIND_LABEL[item.kind]}: ${item.title}`;
        t.contextValue = "item";
        t.command = { command: "anthologyInbox.openItem", title: "Open", arguments: [node.key, name] };
        return t;
      }
      case "problem": {
        const t = new vscode.TreeItem(node.name, vscode.TreeItemCollapsibleState.None);
        t.iconPath = new vscode.ThemeIcon("error");
        t.tooltip = node.message;
        return t;
      }
    }
  }
}
