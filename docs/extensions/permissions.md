# Permissions

An extension lists what it needs in `muxy.permissions`. Calls without the
matching permission fail, and unknown permission names stop the extension from
loading. Ask for the minimum.

```json
"permissions": ["tabs:read", "git:read", "notifications:write"]
```

## Permissions

| Permission | Allows |
| --- | --- |
| `tabs:read` | `tabs.list` |
| `tabs:write` | Open, switch, split, create, close, rename, color, pin, and move tabs; set a tab's title and icon; `openTab` commands |
| `panes:read` | `panes.list`, `panes.readScreen` |
| `panes:write` | Every other `panes.*` call: typing, closing, focusing, splitting, zooming, detaching, restarting, floating, and moving panes |
| `projects:read` | List projects, workspaces, and removed projects; the `projects.changed` event |
| `projects:write` | Add, switch, rename, recolor, reorder, focus, sort, and restore projects; manage workspaces |
| `projects:delete` | `projects.delete` |
| `worktrees:read` | `worktrees.list`; the `worktree.headChanged` and `worktree.hiddenChanged` events |
| `worktrees:write` | `worktrees.switchTo`, `refresh`, `hide`, `unhide` |
| `agents:read` | `agents.list`; the `agent.status` event |
| `agents:write` | `agents.focus` |
| `files:read` | `files.list`, `files.read`, `files.stat`; the `file.changed` event |
| `files:write` | `files.write`, `mkdir`, `rename`, `move`, `delete` |
| `git:read` | Status, diffs, log, branches, worktrees, pull request info |
| `git:write` | Every other `git.*` call |
| `gh:read` | `gh.user` |
| `storage:read` / `storage:write` | Read / change the extension's storage |
| `secrets:read` / `secrets:write` | `secrets.get` / `secrets.set`, `secrets.delete` |
| `notifications:write` | `notifications.notify`, `toast` |
| `panels:write` | Panels, popovers, modal web views, and setting bar items; panel, popover, and modal commands |
| `commands:run-script` | `runScript` commands |
| `commands:exec` | `exec`, `execAsync` |
| `shortcuts:register` | `shortcuts.register`, `shortcuts.unregister` |
| `browser:read` / `browser:write` | Read / drive [browser tabs](../features/browser.md) with `muxy.browser` |
| `ui:write` | Every `ui.*` call but `ui.state`: panels, layout, the command palette, Settings, history, floats, and the Quick Terminal |
| `commands:read` / `commands:run` | `commands.list` / `commands.run` |
| `composer:write` | `composer.*` |
| `layouts:read` / `layouts:write` | `layouts.list` / `layouts.apply` |
| `preferences:read` | `preferences.get`, `preferences.themes`; the `preferences.changed` event |
| `preferences:write` | `preferences.set` |
| `clipboard:read` / `clipboard:write` | `clipboard.readText` / `clipboard.writeText` |
| `system:open` | `projects.apps`, `projects.openIn`, `projects.reveal`, `app.openExternal` |
| `remote:serve` | Accepted; remote methods are not available in 2.x |

`http.fetch`, dialogs, the picker, `events`, `lifecycle`, `app.info`,
`ui.state`, and the extension's own `settings` need no permission.

## Runtime prompts

Some calls also ask the user each time, even with the permission:

| Asks before | Remembered per |
| --- | --- |
| Running a program (`exec`, `execAsync`) | Program, or shell command |
| Typing or pressing keys in a terminal, or sending the composer | Extension |
| Reading terminal output | Extension |
| Opening a terminal tab that runs a command, or running a custom command in a new tab | Command |
| Running a custom command in the current terminal | Text, and whether it presses Enter |
| Opening another extension's tab | Extension |
| Changing the repository (`git:write` calls) | Operation |
| Changing files (`files:write` calls) | Operation |
| A web request (`http.fetch`) | Host |
| Deleting a project | Project |
| Reading the clipboard | Extension |

The user can **Allow** once, **Allow & Remember**, **Cancel**, **Deny &
Remember**, or block that kind of action for the extension. Return never
allows: on macOS it does nothing, and on Linux and Windows it cancels. An unanswered
prompt is denied after 60 seconds, and at most five prompts can wait at once.
The extension's log notes each call that waits for an answer and each one
denied because nobody answered, and `muxy extension status` counts the
prompts still waiting.

The red **Always Allow This Extension…** button trusts the extension with
every action above, after a second warning confirms it. A trusted extension is
never prompted, and its saved rules, including Deny and Block, don't apply
until trust is removed. Cancelling the warning returns to the prompt.

Saved choices are listed under **Permission rules** on the extension's page in
**Settings → Extensions**, with **Reveal audit log** for a history of
decisions. **Always Allow…** there trusts the extension after the same warning,
and **Stop Always Allowing** removes the trust. **Clear all** and uninstalling
clear the rules and the trust.
