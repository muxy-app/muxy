# Keyboard Shortcuts

Defaults for the desktop app. Change any of them in **Settings → Keyboard**.
For the terminal UI, see [Terminal UI keys](../features/terminal-ui.md#keys).

Most actions here are also commands: open the command palette
(`Cmd+Shift+P`) and type the name. Before you type, the palette lists the
commands you last ran from it on top and leaves out those that can't run now.
Commands that have no default shortcut are listed under
[Commands without a shortcut](#commands-without-a-shortcut), and you can give
any of them one.

## Tabs and panes

| Action | Shortcut |
| --- | --- |
| New tab | `Cmd+T` |
| New tab in Home | `Cmd+N` |
| Close pane | `Cmd+W` |
| Close tab | `Cmd+Shift+W` |
| Split right | `Cmd+D` |
| Split down | `Cmd+Shift+D` |
| Focus pane left / right / up / down | `Cmd+Opt+Arrows` |
| Zoom pane | `Cmd+Shift+Return` |
| Equalize splits | `Cmd+Ctrl+=` |
| Resize pane left / right / up / down | `Cmd+Ctrl+Shift+Arrows` |
| Next / previous tab | `Cmd+]` / `Cmd+[`, or `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| Move tab left / right | `Cmd+Opt+Shift+Left` / `Cmd+Opt+Shift+Right` |
| Rename tab | `Cmd+Shift+R` |
| Go to tab 1–9 | `Cmd+1`–`Cmd+9` |
| Existing terminals | `Cmd+Opt+T` |
| Pane menu | `Menu` |
| Show / hide floating terminals | `Cmd+Opt+F` |
| Float pane | `Cmd+Opt+Shift+F` |
| Dock floating terminal | `Cmd+Opt+Shift+D` |
| Show floating terminal in all projects / only in its project | `Cmd+Opt+Shift+A` / `Cmd+Opt+Shift+O` |
| Move tab to main window | `Cmd+Opt+Shift+M` |

## Projects and navigation

| Action | Shortcut |
| --- | --- |
| Add project | `Cmd+O` |
| Switch project | `Cmd+Opt+P` |
| Apply layout | `Cmd+Opt+L` |
| Open project in default app | `Cmd+Opt+O` |
| New worktree | `Cmd+Opt+N` |
| Switch worktree | `Cmd+Opt+W` |
| Next / previous project | `Ctrl+]` / `Ctrl+[` |
| Go to project 1–9 | `Ctrl+1`–`Ctrl+9` |
| Back / forward | `Cmd+Ctrl+Left` / `Cmd+Ctrl+Right` |
| Toggle sidebar | `Cmd+B` |
| Filter the sidebar | `Cmd+Shift+L` |
| Agents panel | `Cmd+Opt+A` |
| Agent sessions | `Cmd+Opt+S` |
| Command palette | `Cmd+Shift+P` |
| Theme picker | `Cmd+Shift+K` |
| Settings | `Cmd+,` |
| Dismiss the top error or notice | `Cmd+Shift+Backspace` (`Ctrl+Shift+Backspace` on Linux and Windows) |
| Full screen | `Cmd+Ctrl+F` |

Back and forward walk one history of where you have been: projects (also
those with no tab open), tabs, floating and tab windows, and jumps to an
agent's tab. The mouse side buttons, the command palette and the trackpad swipe (see
[Settings](settings.md)) use the same history. When a browser tab is active,
they go through its page history first.

## Terminal

| Action | Shortcut |
| --- | --- |
| Copy / paste | `Cmd+C` / `Cmd+V` |
| Find / next / previous | `Cmd+F` / `Cmd+G` / `Cmd+Shift+G` |
| Insert path | `Cmd+Ctrl+I` |
| Previous / next prompt | `Cmd+Up` / `Cmd+Down` |
| Font size bigger / smaller / reset | `Cmd+=` / `Cmd+-` / `Cmd+0` |
| Clear screen | `Cmd+K` |
| Scroll to top / bottom | `Cmd+Home` / `Cmd+End` |
| Delete line | `Cmd+Backspace` |
| Start / end of line | `Cmd+Left` / `Cmd+Right` |
| Line feed (`Ctrl+J`) | `Shift+Return` |

A line feed is a new line in many AI tools, but shells treat it like Return.

## Browser

| Action | Shortcut |
| --- | --- |
| New browser tab | `Cmd+Opt+B` |
| Address bar | `Cmd+L` |
| Reload | `Cmd+R` |
| Back / forward | `Cmd+[` / `Cmd+]` |
| Find on page | `Cmd+F` |
| Zoom in / out / reset | `Cmd+=` / `Cmd+-` / `Cmd+0` |
| Copy address | `Cmd+Shift+C` |
| Web Inspector | `Cmd+Opt+I` |

In a browser, `Cmd+[` and `Cmd+]` go back and forward instead of switching
tabs.

## Composer

| Action | Shortcut |
| --- | --- |
| Toggle composer | `Cmd+I` |
| Enhance prompt | `Cmd+Opt+E` |
| Send / send without Return | `Cmd+Return` / `Cmd+Shift+Return` |

## Lists and pickers

In a list with a search field, the arrow keys move the highlight, and the
highlighted row shows its actions. `Tab` and `Shift+Tab` step through those
actions and the buttons at the bottom, and Return or Space presses one. Where
`Tab` completes a path, start with `Shift+Tab`.

## Menus

In a menu, the arrow keys, `Home` and `End` move the highlight, and typing
jumps to the item whose name starts with what you typed. Return or Space runs
the highlighted item, `Right` and `Left` open and close a submenu, and `Esc`
closes the menu.

In the sidebar list and in **Settings → Servers**, the `Menu` key or
`Shift+F10` opens the menu of the row that has the keyboard. The `Menu` key
also opens the pane menu from a terminal. A Mac keyboard has no `Menu` key: use
the commands **Show Tab Menu**, **Show Pane Menu** and **Show Project Menu**,
or give them a shortcut.

Server headings are rows of the sidebar list too. On one, `Return`, `Menu` or
`Shift+F10` opens the server's menu. While you type a filter, the arrow keys
skip the headings.

The command **Show Servers Popover** opens the popover of the **Servers** button.
There the keys work as in a menu. `Return` or Space on a server opens its
actions, and `Menu` or `Shift+F10` opens the menu of a server or a group.

## Commands without a shortcut

These commands are in the command palette and in **Settings → Keyboard**, where
you can give them a shortcut.

| Area | Commands |
| --- | --- |
| Tabs | Show tab menu, reset tab title, toggle tab pin, close other tabs, close tabs to the left / right, new tab to the left / right, move tab to new window |
| Panes | Split left / up, focus next / previous pane, move pane to new tab, move pane to new window, detach terminal, copy session ID |
| Projects | Show project menu, rename project, remove project, copy project path, reveal project in Finder, toggle project focus, toggle worktrees, hide worktree, hidden worktrees, switch workspace, new workspace, servers |
| Terminal | Clear screen, select all, scroll to top, reset font size, select command output |
| Browser | Open page in default browser |
| Git | Switch branch, new branch, Git changes, commit, create pull request, pull request status |
| Server | Show Servers popover, server status, restart server, proxy settings |
| App | Keyboard shortcuts, reload configuration, toggle status bar, toggle top bar buttons, create custom command, create extension, manage extensions, check for updates, show welcome tour, show Muxy tip |

Clear screen, select all, scroll to top, and reset font size already have
terminal keys (see [Terminal](#terminal)). A shortcut you give them in
**Settings → Keyboard** works as well.

## Changing shortcuts

- In **Settings → Keyboard**, click a shortcut and press the new keys.
  Actions are listed by area, under the names that menus and the command palette
  use. **Unassign** removes a shortcut. An action whose shortcut differs from the
  default also shows **Reset**, which restores it.
- If the keys are already in use, Muxy names what uses them and asks before it
  moves them. **Replace** takes those keys from the other action, which keeps a
  second shortcut, if it has one. A custom or extension command can't take keys that
  text fields, menus or lists need.
- Changes are saved to `settings.toml` under `[keymap]`, for example
  `split_right = "cmd-alt-d"`. An empty value, `split_right = ""`, means no
  shortcut; write it in the file, as `muxy config` can't. Older versions of Muxy
  ignore it and use the default, and can then drop the shortcut that took the
  default's keys.
- Terminal keys such as clear screen, line editing, and scrolling have built-in
  bindings. Add your own in **Settings → Terminal → Key bindings**; they take
  precedence while a terminal is focused.
- Custom commands can have a shortcut too. Record it while you create or edit
  the command, then save, or record it on the command's row in **Settings →
  Commands**. It can [run the command in a new tab or type it into the current
  terminal](settings.md#custom-commands).
- Commands from extensions can have shortcuts too.
- The Quick Terminal shortcut is set in **Settings → Quick Terminal**.
