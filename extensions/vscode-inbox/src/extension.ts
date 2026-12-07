import * as fs from "node:fs";
import * as vscode from "vscode";
import { InboxModel } from "./model";
import { PanelManager } from "./panel";
import { InboxTree } from "./tree";

export function activate(context: vscode.ExtensionContext): void {
  const model = new InboxModel();
  const tree = new InboxTree(model);
  const panels = new PanelManager(model);

  const view = vscode.window.createTreeView("anthologyInbox.items", { treeDataProvider: tree });
  const updateBadge = () => {
    const n = model.openCount();
    view.badge = n > 0 ? { value: n, tooltip: n === 1 ? "1 item needs you" : `${n} items need you` } : undefined;
    const folders = model.folders();
    view.description = folders.length === 1 ? folders[0].folder.name : undefined;
  };
  updateBadge();

  context.subscriptions.push(
    model,
    view,
    model.onDidChange(updateBadge),
    vscode.workspace.onDidChangeWorkspaceFolders(() => model.syncFolders()),
    // A watcher can miss changes outside the open folder, so read again when the window is used.
    vscode.window.onDidChangeWindowState((s) => {
      if (s.focused) model.refreshAll();
    }),
    vscode.commands.registerCommand("anthologyInbox.refresh", () => model.refreshAll()),
    vscode.commands.registerCommand("anthologyInbox.openFolder", async () => {
      const folders = model.folders();
      if (folders.length === 0) {
        void vscode.window.showInformationMessage("Open a folder first. The inbox lives in .anthology/inbox in its git top-level.");
        return;
      }
      let pick = folders[0];
      if (folders.length > 1) {
        const choice = await vscode.window.showQuickPick(
          folders.map((s) => ({ label: s.folder.name, state: s })),
          { placeHolder: "Which folder's inbox?" },
        );
        if (!choice) return;
        pick = choice.state;
      }
      if (!fs.existsSync(pick.dir)) {
        void vscode.window.showInformationMessage(
          "There is no inbox folder yet. It is created when the first item arrives.",
        );
        return;
      }
      await vscode.commands.executeCommand("revealFileInOS", vscode.Uri.file(pick.dir));
    }),
    vscode.commands.registerCommand("anthologyInbox.openItem", (folderKey: unknown, name: unknown) => {
      if (typeof folderKey !== "string" || typeof name !== "string") return;
      const state = model.stateFor(folderKey);
      const loaded = state?.items.find((l) => l.name === name);
      if (state && loaded) panels.show(state, loaded);
    }),
  );
}

export function deactivate(): void {}
