# Keyboard Shortcuts

Defaults for the desktop app. Change any of them in **Settings → Keyboard**.
For the terminal UI, see [Terminal UI keys](../features/terminal-ui.md#keys).

Most actions here are also commands: open the command palette
(`Cmd+Shift+P`) and type the name. Commands that have no default shortcut are
listed under [Commands without a shortcut](#commands-without-a-shortcut), and
you can give any of them one.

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

## Commands without a shortcut

These commands are in the command palette and in **Settings → Keyboard**, where
you can give them a shortcut.

| Area | Commands |
| --- | --- |
| Tabs | Reset tab title, toggle tab pin, close other tabs, close tabs to the left / right, new tab to the left / right, move tab to new window |
| Panes | Split left / up, focus next / previous pane, move pane to new tab, move pane to new window, detach terminal, copy session ID |
| Projects | Rename project, remove project, copy project path, reveal project in Finder, toggle project focus, toggle worktrees, hide worktree, hidden worktrees, switch workspace, new workspace, servers |
| Terminal | Clear screen, select all, scroll to top, reset font size, select command output |
| Browser | Open page in default browser |
| App | Keyboard shortcuts, reload configuration, toggle status bar, toggle top bar buttons, create custom command, create extension, manage extensions, check for updates, show welcome tour, show Muxy tip |

Clear screen, select all, scroll to top, and reset font size already have
terminal keys (see [Terminal](#terminal)). A shortcut you give them in
**Settings → Keyboard** works as well.

## Changing shortcuts

- In **Settings → Keyboard**, click a shortcut and press the new keys.
  **Reset** restores the default. Muxy refuses keys that are already taken.
- Changes are saved to `settings.toml` under `[keymap]`, for example
  `split_right = "cmd-alt-d"`. An action can have several shortcuts:
  `new_tab = ["cmd-t", "ctrl-a c"]`. The first one is shown in menus and hints.
- Terminal keys such as clear screen, line editing, and scrolling have built-in
  bindings. Add your own in **Settings → Terminal → Key bindings**; they take
  precedence while a terminal is focused.
- Custom commands can have a shortcut too. Record it while you create or edit
  the command, then save, or record it on the command's row in **Settings →
  Commands**. It can [run the command in a new tab or type it into the current
  terminal](settings.md#custom-commands).
- Commands from extensions can have shortcuts too.
- The Quick Terminal shortcut is set in **Settings → Quick Terminal**.

## Profiles

A profile is a named set of shortcuts. **Settings → Keyboard → Profiles** lists
them:

| Profile | What it is |
| --- | --- |
| Muxy | The default shortcuts plus your own changes (`[keymap]`). Existing custom shortcuts stay here |
| tmux, Zellij, Herdr | Built in and read only. Duplicate one to change it |
| Your own | Created with **Duplicate** or **Import…**; can be renamed, edited and deleted |

The active profile is saved, so it is still active after a restart. Custom
commands and extension shortcuts belong to the profile that holds them: give
them a shortcut again after switching. Deleting a command removes its shortcut
from every profile.

Your profiles are stored in `settings.toml` under `[keymap_profiles]`, with the
active one in `active`.

## Multi-step shortcuts

A shortcut can be several keys pressed one after the other, such as `Ctrl+B`,
then `C`. In `settings.toml` the steps are separated by a space, up to four:
`new_tab = "ctrl-b c"`.

- Turn on **Record multi-step shortcuts** in **Settings → Keyboard → Profiles**
  (it is on while the active profile has any). Press each step, then pause for a
  moment to finish. Escape cancels.
- After the first step Muxy waits one second for the next key. If you press a
  key that completes no shortcut, or pause too long, the keys you typed go to
  the focused terminal as if Muxy had not looked at them.
- **Escape** after a prefix cancels the sequence and is not sent to the
  terminal.
- To send the prefix itself to a program, bind the action `terminal.send_key`
  to the prefix twice, such as `"terminal.send_key" = "ctrl-b ctrl-b"`. It
  sends the last key of the sequence to the focused terminal. The tmux profile
  does this.
- A key cannot be both a shortcut and the start of a longer one in the same
  place, and two actions cannot share a sequence. Muxy refuses these.
- Multi-step shortcuts work for app actions, commands and extensions. They are
  not available for editing keys inside text fields, menus and pickers.

## Importing from tmux, Zellij and Herdr

**Import…** reads a configuration file, shows what it found, and creates a new
profile only after you confirm. The file is read, never changed. Before you
confirm, the preview lists:

- **Conflicts**: shortcuts that clash with another imported one or with a Muxy
  shortcut that cannot be replaced. They are left out.
- **Actions without a Muxy equivalent** and **syntax that cannot be read**,
  each with the line or setting it came from.
- **Muxy shortcuts these replace**, and **approximations**.

Imported shortcuts replace the Muxy default of the same action in that profile.

| Source | Default file | What is imported |
| --- | --- | --- |
| tmux | `~/.tmux.conf` | tmux's default bindings, then `bind`, `unbind`, `set prefix` / `prefix2` / `base-index`. Prefix bindings become `prefix key` sequences, `-n` (root) bindings stay direct, and keys reached through `switch-client -T table` become longer sequences. `send-prefix` on the prefix key becomes `terminal.send_key`. Supported commands: new, kill, next, previous and select window, split, kill, select and resize pane, zoom, break pane, detach, rename window, swap window, even layouts, paste, switch client and a bare `command-prompt` |
| Zellij | `~/.config/zellij/config.kdl` | Default `keybinds`, then yours (`bind`, `unbind`, `shared`, `shared_except`, `shared_among`, `clear-defaults`). A shortcut that enters a mode becomes the first step of every shortcut in that mode, by the shortest way into the mode. With `default_mode "locked"`, shortcuts start from locked mode, so they begin with the unlock key. Bindings with one action, optionally followed by `SwitchToMode "normal"` (or `"locked"` when it is the default), are imported |
| Herdr | `~/.config/herdr/config.toml` | The `[keys]` table: `prefix`, `prefix+key`, key lists per action and `1..9` ranges |

Not imported, and listed in the preview: tmux key tables such as `copy-mode`,
chained tmux commands (`\;`), windows and splits that run a command, kill,
split, resize and rename commands aimed elsewhere with `-t`, `source-file`,
`if-shell` and `%if`; Zellij bindings with several actions,
plugins, `Run`, `NewPane` other than `Right` or `Down` and your `locked` mode
bindings; Herdr custom commands and the navigate and resize modes. Zellij modes stay active in Zellij until you leave
them; in Muxy each shortcut runs once, and the preview says so.
