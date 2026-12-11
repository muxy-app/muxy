# Projects

A project is a folder on a server. You work in its tabs, and its terminals
belong to it. Projects are shared by every app on that server; tabs, splits,
workspaces, and project order are kept by each app.

## Projects

- Add one with **Add Project** below the project list or in the sidebar's filter
  menu when focused on one project, **File → Open Project…**, or `Cmd+O`. Type to search folders, type a
  path, or choose **Finder…** (**Browse…** on Linux) to pick a folder in the
  system dialog. Each server's **Add Project** adds to that server, and
  `Cmd+O` to the current project's. On another computer's server, browse its
  folders or type a path there instead; Finder and Browse only reach this
  computer.
- `muxy <folder>` in a shell opens a terminal in that folder's project in the
  desktop app, adding the project if needed. On macOS, so does dropping a folder
  on the Dock icon or using **Open With**.
- Right-click a project to rename it, or change its icon, logo, or color.
- Projects automatically use a favicon or logo from their folder when no custom
  icon or logo is set. Muxy checks the root first, then common folders such as
  `public`, `static`, `app`, `src/app`, `src/assets`, and `assets`. It supports
  SVG, ICO, PNG, JPEG, WebP, GIF, and ICNS up to 5 MiB each, including projects on
  remote servers.
  Icons refresh when you return to Muxy, and a remote project's when its server
  connects again; unreadable images fall back to the usual project tile. Home keeps its built-in icon.
- **Remove Project…** removes it from every app and ends its terminals. Files
  stay on disk.
- **Add Project → Recently Removed** brings back one of the last 10 removed
  projects with its name, icon, and color.
- If a project's folder disappears, it shows as missing and can only be
  removed.

**Home** is the built-in project for your home folder. It is always first and
can't be removed. `Cmd+N` opens a tab in Home.

## Sidebar

- `Cmd+B` shows or hides the sidebar.
- Pick a layout in **Settings → Appearance → Sidebar layout**:
  - **Project Focused** (default): projects, with worktrees under them.
  - **Tab Focused**: projects with their tabs listed in the sidebar.
- The sidebar header holds the workspace filter and the sort and layout menus.
  It is hidden by default; turn on **Settings → Appearance → Show sidebar
  header** to show it.
- In Tab Focused, projects without tabs hide behind **N more
  projects** at the bottom. Turn on **Settings → Appearance → Remember shown
  projects without tabs** to keep them shown after a restart.
- Sort from the header's sort menu by **Manual Order** and drag to reorder, or
  by **Name**.
- Drop a dragged tab or pane on a project to move it there as a new tab. See
  [Moving tabs and panes](../product/app-model.md#moving-tabs-and-panes).
- `Ctrl+1`–`Ctrl+9` jumps to a project. Hold a modifier to see the numbers.

## Workspaces

A workspace is a named filter for the sidebar. Create one from the workspace
menu in the sidebar header, or switch between them with **Switch Workspace** in
the command palette. Add projects from a project's **Workspaces** menu.
A project can be in any number of workspaces. Deleting a workspace never
removes its projects.

## Worktrees

For Git projects, worktrees appear under their project and have their own
tabs. Turn them on with **Worktrees → Show Worktrees** in the project menu.
Worktrees created outside Muxy show up on their own.

**Switch Worktree…** (`Cmd+Opt+W`) lists the current project and its
worktrees: the current one first, then the most recently used, so `Down` and
Return goes back to the previous one. Type to filter, then press Return to
switch. Each worktree can be renamed or removed from its row, and **New
Worktree…** sits at the bottom. Turn off **Settings → Appearance → Order the
worktree switcher by recent use** to list them in sidebar order.

**New Worktree…** (`Cmd+Opt+N`, from the current project or worktree) asks
for:

- A name, and a new branch (from a base branch) or an existing one.
- A location: **Default** (`~/.muxy/worktrees/<project>/<name>`), a
  **Template**, or a **Folder**. Templates must contain `{branch}` and can use
  `{base-dir}` and `{project-name}`, for example `../{base-dir}.{branch}`.
  Set the default in **Settings → General**; each project remembers its choice.

**Remove Worktree and Files…** deletes the worktree folder and its project, and
ends its terminals. Muxy warns about uncommitted changes.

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
