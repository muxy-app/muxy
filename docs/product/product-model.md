# Product model

The things Muxy is made of, and who owns them.

## The pieces

```mermaid
flowchart TB
    subgraph SERVER["Server · shared by every app"]
        PROJECT["Project"]
        WORKTREE["Worktree project"]
        SESSION["Terminal session"]
        PROJECT -->|"parent of"| WORKTREE
        PROJECT -->|"owns"| SESSION
    end
    subgraph APP["Each app · private"]
        WORKSPACE["Workspace"]
        TAB["Tab"]
        PANE["Pane"]
        TAB -->|"split into"| PANE
    end
    WORKSPACE -.->|"groups"| PROJECT
    TAB -.->|"belongs to"| PROJECT
    PANE -.->|"shows"| SESSION
```

| Piece | What it is |
| --- | --- |
| Server | Runs on a computer. Owns projects, terminal sessions, and server settings. |
| Project | A folder on a server, with a name, color, and optional icon or logo. |
| Worktree project | A Git worktree, shown under the project it came from. |
| Workspace | A group of projects in one app, used to filter the sidebar. |
| Tab | Belongs to one project and holds one or more panes. |
| Pane | One view in a tab: a terminal, a web page, or an extension view. |
| Session | A running terminal. Belongs to exactly one project. |
| Paired device | A phone allowed to connect to the server. |

**Shared or private.** Project names, icons, colors, and deletions reach every
app, and so do the names renamed tabs give their terminals. Tabs, layouts,
workspaces, and project order stay in the app that made them.

## Projects

- A project is an identity that points to a folder. Two projects can point to
  the same folder. They share its files but are otherwise separate.
- A new project is named after its folder. Its name, icon, logo, and color can
  be changed.
- If the folder disappears, the project shows as failed and can only be
  deleted. An offline server does not make its projects fail.
- Changing directory inside a terminal never moves it to another project.

## Home

Home is an ordinary project for your home folder. Fresh installs start with a
tab in Home, and `Cmd+N` opens a tab there (recreating Home if it was deleted).
Like any other project, Home can be renamed, reordered, placed in workspaces,
have worktrees, or be deleted.

## Workspaces

A workspace is a named filter for the sidebar. A project can be in no
workspace, one, or several, and a workspace can be empty. Deleting a workspace
never touches its projects. Workspaces filter the projects of every server,
under each server's heading in the sidebar.

## Worktrees

A worktree project is a child of a normal project, pointing to a Git worktree's
folder. You can create one from a branch or add a worktree that already exists.
It takes the branch name and its parent's color, and has its own tabs.
Worktrees can't have children of their own.

The server keeps this list in step with Git, so worktrees made or removed
outside Muxy appear or disappear everywhere within a few seconds, even with no
app running:

- Bare entries and ones whose folder is gone are not added.
- A removed worktree keeps its entry while it has terminals, saved terminal
  history, or tabs in any desktop app. An app that is closed still counts, for
  up to 30 days. Older desktop apps don't tell the server about their tabs:
  while one is connected, every removed worktree stays, and once it closes, its
  tabs no longer count.
- A locked worktree keeps its entry until it is unlocked.
- If the folder that holds a worktree is gone too, the entry stays as missing
  until Git forgets the worktree (`git worktree prune`), because the disk may
  only be disconnected.
- Removing an entry never deletes files.

A worktree can be hidden. The server remembers it, so every app leaves the
worktree out of its lists, but it keeps its identity, tabs and terminals, and
apps still show its agents and notifications. An app shows it while it is open
there. The sync above treats it like any other worktree: once its entry is
removed, adding the worktree again makes a new one, which is shown.

In the desktop app, a new project shows worktrees only if its repository
already has some; turn them on or off from the project menu. That only affects
the desktop app: the CLI and phones list them unless they are hidden one by
one. Phones don't leave hidden ones out yet.

```mermaid
flowchart LR
    PARENT["muxy<br/>~/code/muxy"] --> FEATURE["feature-x<br/>~/code/muxy-feature-x"]
    PARENT --> FIX["fix-login<br/>~/code/muxy-fix-login"]
```

## Deleting

Deleting always asks first and explains what will end.

| You delete | What happens |
| --- | --- |
| A project | It disappears from every app and its terminals end. Files stay on disk. |
| A worktree project | The same, and its worktree folder is removed too. |
| A project with worktrees | Its worktree projects are deleted too. Their folders stay on disk. |

## Tabs and panes

- A project can have any number of tabs, including none.
- A tab splits into panes, side by side or stacked, as deep as you like.
  Closing its last pane closes the tab.
- Drag a tab to an edge of the content to show it beside the others in a new
  group. Each group has its own tab strip.
- Closing a group's last tab removes the group.
- Tabs can have a custom title and color, and can be pinned. Pinned tabs stay
  first and can't be closed until unpinned.
- A terminal's title is the one its program sets, otherwise the running
  program's name, otherwise its folder. Its pane header names the shell
  instead of the folder, and shows the folder beside the title. A new
  terminal's title appears once its shell shows its first prompt or half a
  second after it connects, whichever comes first.
- The phone app titles terminals the same way, including the tabs it isn't
  showing, and a custom title names every terminal in the tab there too.
- New terminals open in the project's folder, or optionally in the folder of
  the pane they were split from.
- Terminals support selection, copy and paste, search, links, the mouse, input
  methods, and shell integration: jump between prompts and select a command's
  output.

## Project layouts

Named layouts live in `.muxy/layouts/` inside a project or worktree. Use YAML,
YML, or JSON files; the filename is the layout's name. Choose **Apply Layout…**
from the project menu or the layout button in the top bar. Layouts are never
applied automatically. Confirmation replaces that project's tabs in this app;
terminals still shown by another app keep running.

```yaml
layout: horizontal
panes:
  - tab:
      name: editor
      command: nvim .
  - layout: vertical
    panes:
      - tab: npm run dev
      - tab:
          name: shell
```

`horizontal` means side by side; `vertical` means stacked. Splits can be nested.
A leaf's `tab` is a command string or an object with optional `name` and `command`.
Commands run in the project folder; a command list is joined with `&&`. Legacy
`tabs` lists keep their extra entries as separate top-level tabs.
