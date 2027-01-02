# Projects

A project is a folder on a server. You work in its tabs, and its terminals
belong to it. Projects are shared by every app on that server; tabs, splits,
workspaces, and project order are kept by each app.

## Projects

- Projects are never removed on their own: closing a project's last tab keeps
  the project.
- Add one with **Add Project** below the project list or in the sidebar's
  filter menu when focused on one project, **File → Open
  Project…**, or `Cmd+O`. Type to search folders, type a
  path, or choose **Finder…** (**Browse…** on Linux) to pick a folder in the
  system dialog. Each server's **Add Project** adds to that server, and
  `Cmd+O` to the current project's. On another computer's server, browse its
  folders or type a path there instead; Finder and Browse only reach this
  computer.
- `muxy <folder>` in a shell opens a terminal in that folder's project in the
  desktop app, adding the project if needed. On macOS, so does dropping a folder
  on the Dock icon or using **Open With**.
- On macOS, the **Services** menu of a folder in Finder has **New Muxy Tab
  Here**, which opens a terminal tab in the folder, and **New Muxy Window
  Here**, which opens that tab in its own window. The folder's project is
  selected, or added if needed, and each selected folder gets its own tab or
  window. The beta's entries say **Muxy Beta**. Turn them on or off in **System
  Settings → Keyboard → Keyboard Shortcuts → Services**.
- Right-click a project to rename it, or change its icon, logo, or color.
- Projects automatically use a favicon or logo from their folder when no custom
  icon or logo is set. Muxy checks the root first, then common folders such as
  `public`, `static`, `app`, `src/app`, `src/assets`, and `assets`. It supports
  SVG, ICO, PNG, JPEG, WebP, GIF, and ICNS up to 5 MiB each, including projects on
  remote servers.
  Icons refresh when you return to Muxy, and a remote project's when its server
  connects again; unreadable images fall back to the usual project tile.
- **Remove Project…** removes it from every app and ends its terminals. Files
  stay on disk.
- **Add Project → Recently Removed** brings back one of the last 10 removed
  projects with its name, icon, and color.
- If a project's folder disappears, it shows as missing. Right-click it and
  choose **Change Folder…** to point it at the folder's new location, or
  choose **Remove Project**.
- **Change Folder…** also works on a project whose folder is still there and
  on a worktree, but not on Home, and it needs a server that supports it. The
  new folder must exist, and is stored by its real path. A project's
  worktrees that sat inside or beside its old folder follow it to the same
  place in the new one, and Muxy runs `git worktree repair` so Git's links
  match. A worktree whose folder was moved by hand is accepted once Git agrees
  the new folder is that worktree. A folder that is a copy of the repository,
  or that another worktree project already uses, is refused. Terminals that are
  already running stay in the folder they started in.

**Home** is an ordinary project for your home folder. It can be renamed,
reordered, added to workspaces, or removed like any other project. `Cmd+N`
opens a tab in Home, recreating it if it was removed.

## Sidebar

- `Cmd+B` shows or hides the sidebar.
- The sidebar lists each server's projects, with worktrees under their
  project.
- The view button at the bottom left picks the view, the workspace, the servers
  and the project order. In **Manual Order**, drag projects to reorder them.
- The filter field beside it (`Cmd+Shift+L`) narrows the list to what you type.
- Drop a dragged tab or pane on a project to move it there as a new tab. See
  [Moving tabs and panes](../product/app-model.md#moving-tabs-and-panes).
- `Ctrl+1`–`Ctrl+9` jumps to a project. Hold a modifier to see the numbers.

### Tabs in the sidebar

**Tabs** in the view button's menu, or **Settings → Appearance → Sidebar view**,
lists the open tabs of all projects instead. The tabs then leave the top of the
window, except in projects with tab groups.

- Each project and worktree with open tabs has a label with its name. Click it
  to fold its tabs. A folded label shows the number of tabs and the most urgent
  status of its tabs.
- A split tab is one row with its panes' icons stacked, the active one in front.
- The plus on a label opens a tab there. The plus at the top of the sidebar
  lists all projects and worktrees to open one in.
- `Cmd+1`–`Cmd+9` and `Cmd+]` / `Cmd+[` go through all listed tabs from top to
  bottom, `Ctrl+1`–`Ctrl+9` through the listed projects. Folded and filtered-out
  tabs are skipped.
- Drag a tab within the list, onto another project's label or into a split.
  Middle-click closes it. In **Manual Order**, drag labels to reorder projects;
  their worktrees move along. Nothing can be reordered while the filter has
  text.

## Workspaces

A workspace is a named filter for the sidebar. Create one from the workspace
view button's menu at the bottom left of the sidebar, or switch between them
with **Switch Workspace** in the command palette. Add projects from a project's
**Workspaces** menu. A project can be in any number of workspaces. Deleting a
workspace never removes its projects.

## Worktrees

For Git projects, worktrees appear under their project and have their own
tabs. Turn them on with **Worktrees → Show Worktrees** in the project menu,
or by creating one with **Worktrees → New Worktree…**.
Worktrees created outside Muxy show up on their own within a few seconds, and
ones removed outside Muxy go away. A worktree with open tabs or terminals
stays until you close them. Right after an update, this starts once the new
[server](server.md) replaces the old one, which waits for your terminals to end.

**Switch Worktree…** (`Cmd+Opt+W`) lists the current project and its
worktrees: the current one first, then the most recently used, so `Down` and
Return goes back to the previous one. Type to filter, then press Return to
switch. Each worktree can be renamed, hidden or removed from its row, and **New
Worktree…** sits at the bottom. Turn off **Settings → Appearance → Order the
worktree switcher by recent use** to list them in sidebar order. `Tab` and
`Shift+Tab` step from the list to the highlighted row's actions and the buttons
at the bottom.

**New Worktree…** (`Cmd+Opt+N`, from the current project or worktree) asks
for:

- A name, and a new branch (from a base branch) or an existing one.
- A location: **Default** (`~/.muxy/worktrees/<project>/<name>`), a
  **Template**, or a **Folder**. Templates must contain `{branch}` and can use
  `{base-dir}` and `{project-name}`, for example `../{base-dir}.{branch}`.
  Set the default in **Settings → General**; each project remembers its choice.

**Remove Worktree and Files…** deletes the worktree folder and its project, and
ends its terminals. Muxy warns about uncommitted changes.

### Hiding a worktree

**Hide Worktree**, in a worktree's right-click menu and the command palette,
takes it out of the sidebar, **Switch Worktree…** and **Switch Project…** in
every app connected to that server. Nothing else changes: its files, tabs and
history stay, and its terminals keep running. If you hide the worktree you are
in, Muxy goes to the main checkout.

- While terminals run in hidden worktrees, the project's row shows a small
  terminal icon. Point at it to see how many, or click it to open the list.
- **Hidden Worktrees…**, in the project's **Worktrees** menu, **Switch
  Worktree…** and the command palette, lists them with their running terminals.
  Return unhides the selected one, and `Cmd+Return` removes it after asking.
- Its agents still notify you and stay in the agents panel, and the project's
  row shows their state. Opening one shows the worktree in the sidebar until
  you leave it.
- A worktree restored from a [backup](../user-guide/settings.md) stays hidden if
  it was hidden when you made the backup. One that is still in Muxy keeps its
  current state.

The server and the apps need a version that can hide worktrees: older apps
still list hidden ones, and with an older server Muxy doesn't offer to hide.

### Setup and teardown commands

Muxy can run commands when it creates or removes a worktree. List them in
`.muxy/worktree.json` in the project, or for every project in
`~/.config/muxy/worktree.json` (`$XDG_CONFIG_HOME/muxy/worktree.json`):

```json
{
  "setup": ["npm ci", { "name": "Start services", "command": "docker compose up -d" }],
  "teardown": ["docker compose down"]
}
```

- Muxy shows the commands and runs them only if you turn them on in the dialog.
- Setup runs your own commands first, then the project's. Teardown runs the
  project's first.
- Commands run in the worktree with `MUXY_PROJECT_PATH`, `MUXY_WORKTREE_ID`,
  `MUXY_WORKTREE_PATH`, `MUXY_WORKTREE_NAME`, and `MUXY_WORKTREE_BRANCH`. They
  share a five-minute limit.
- A failed setup keeps the new worktree. A failed teardown stops the removal.

## Layouts

Check a `.muxy/layouts/` folder into a project to open a ready-made set of
split terminals. See [Layouts](../layouts/overview.md).
