# Settings

Open Settings with `Cmd+,` on macOS or `Ctrl+,` on Linux and Windows.
Opening Settings again selects the existing tab. Type in the search field to
filter settings and edit the matches in place. Settings works while the server
is offline.

Most changes apply immediately. Press Return or leave a text field to save it.
Use **Save** for custom commands. Closing Settings with the tab’s close button,
`Cmd+W` on macOS, or `Ctrl+Shift+W` on Linux and Windows saves pending field edits.

On macOS, choose **About Muxy** (or **About Muxy Beta**) from the app menu to open
**Settings → About** in the same Settings tab.

## Sections

Choose a section in the list on the left. In a narrow window, choose it from the
dropdown at the top of the page.

| Section | What's in it |
| --- | --- |
| General | Closing tabs and panes, file types and opener rules, default window size, worktree locations |
| Quick Terminal | Enablement, pinning, detaching (macOS), global shortcut, size, light and dark themes, transparency and vibrancy where supported |
| Composer | Clearing, font, line height and image submission |
| Appearance | App language, themes, interface size, sidebar, status bar, rail, pane headers, Open in App, top bar buttons, menu bar item (macOS), tips, worktrees and the agents panel |
| Keyboard | Record, reset or unassign [app shortcuts](keyboard-shortcuts.md) |
| Commands | Create [custom commands](#custom-commands) and assign optional shortcuts |
| Terminal | Fonts, spacing, transparency, vibrancy, padding, colors, contrast, cursor, selection, scrolling, mouse, Option keys, working directory, recent paths and key bindings |
| Browser | Enable the [built-in browser](../features/browser.md), open terminal links, choose a search engine and home page, manage profiles and import browser data |
| Local Server | Connect, restart or stop [this computer’s server](../features/server.md#settings), set the shell and history budget, configure shell integration and [program resume](../features/server.md#program-resume) |
| Remote Servers | Search, add, pair with and connect to [remote servers](../features/remote-servers.md) |
| Clients | Allow connections, set the listening port, pair [phones](../features/mobile.md) and computers, and revoke access |
| Extensions | Manage installed extensions and their permissions, or browse the marketplace |
| AI | Providers and prompts for [commits and pull requests](../features/git.md), plus the provider, model and instructions for enhancing prompts |
| Backup & Restore | Export, restore, import from Muxy 1.x and open configuration files |
| About | App name, version, channel and Check for Updates |

To pair phones and computers, see [Mobile](../features/mobile.md) and
[Remote servers](../features/remote-servers.md#pair-with-another-computer).

## Files

Settings are plain files in Muxy's
[profile folder](../features/server.md#files). Use **Edit in settings.toml** at the top of
an app preferences page, **Edit in terminal.toml** on Terminal or **Edit in
server.toml** on Local Server. **Backup & Restore → Configuration files**
also opens any of these files in your system editor.

| File | Holds |
| --- | --- |
| `settings.toml` | App preferences, shortcuts (`[keymap]`), commands, remote servers |
| `terminal.toml` | Terminal preferences and key bindings |
| `themes/` | Your own themes |
| `server.toml` | Server settings |

- After editing `settings.toml` by hand, run `muxy config reload` or restart
  the app. Keys the app doesn't know and values it can't use are ignored, and
  the rest of the file still applies. A file that isn't valid TOML, or a
  command shortcut that clashes with a terminal key binding, keeps the app from
  opening; see
  [Troubleshooting](troubleshooting.md#the-app-doesnt-open).
- **Welcome Tour** at the top of Settings replays the
  [welcome tour](../product/app-model.md#welcome-tour).
- Hand edits to `terminal.toml` apply when Muxy or Settings becomes active.
  Keys and values it can't use are ignored. If the file isn't valid TOML,
  Settings shows the error and keeps the last good values.

## Custom commands

Custom commands run from the command palette or with a shortcut. To add one,
choose **Create Custom Command…** in the command palette, or **Add Command** in
**Settings → Commands**, where you can also edit and delete them. Each one has:

- **Name** and **Command**, a single line.
- **Shortcut** (optional). It takes effect when you save the command and works
  while Muxy is focused, but not in a text field, a web page or the Quick
  Terminal.
- **Run in**: **New tab** (the default) runs the command in a new tab in the
  selected project. **Current terminal** types it into the focused terminal, for
  the shell or the program running there, and opens no tab.
- **Press Enter** (on by default), for **Current terminal** only. The text
  arrives as a paste in programs that support it, so AI agents submit it as one
  prompt. Turn it off to leave the text typed for you to finish.

In `settings.toml`, each command is a `[[commands]]` entry, and its shortcut is
`"command.<id>"` under `[keymap]`:

```toml
[[commands]]
id = "voice"
name = "Voice call"
command = "/voice call"
run_in = "current_terminal"
press_enter = true

[keymap]
"command.voice" = "ctrl-alt-v"
```

Without `run_in`, or with a value Muxy doesn't know, a command runs in a new
tab. Versions of Muxy without this setting run every command in a new tab.

## Terminal configuration

Use **Settings → Terminal** for:

- Font family, fallback fonts, bold and italic fonts, size, line and character
  spacing, ligatures and other font features, fonts for Unicode ranges, thicker
  strokes, and bright colors for bold text.
- Background transparency and vibrancy sliders, optionally including colored cells.
  Vibrancy uses the native macOS window material, including its blur and desktop
  tinting. Increasing vibrancy reveals more of that material by reducing the
  terminal's solid color overlay; it also works with transparency set to zero.
  Reduce Transparency and Increase Contrast disable this material.
- Cursor shape, blinking, opacity, and thickness. Thickness accepts an adjustment in
  physical pixels or a percentage: `1` adds one pixel and `100%` doubles it.
  It applies to bar, underline, and outlined cursors. Terminal programs can
  override cursor shape and blinking.
- Separate sliders for left, right, top, and bottom padding, with balanced
  unused space and a padding color.
- Background, text, cursor, selection, and the 16 ANSI colors. Each replaces
  the theme's color; leave it empty to use the theme.
- **Minimum contrast** (3:1 by default): text closer to its background than
  this is brightened or darkened, keeping its hue, so dim colors that themes
  and programs pick stay readable. `1` turns it off and `4.5` suits body text.
  Concealed text and text drawn in its own background color stay hidden.
- Copy on select, extra word selection characters, clearing selection when typing or copying, mouse reporting,
  separate trackpad and mouse wheel speeds, and scrolling to live output.
- **Smooth output scrolling** (off by default): new output slides the view up
  instead of jumping. Full-screen programs, AI agents, and bursts of more than
  half a screen still jump.
- **Swipe to go back and forward** (off by default): a horizontal two-finger
  swipe over the terminal goes back (right) or forward (left), one step per
  swipe, like Back / Forward. Vertical scrolling is unchanged.
- Whether both, neither, left, or right Option keys act as Alt.
- Whether new tabs and panes start in the focused pane's working directory
  (**Keep working directory**, off by default) or in the project folder.
- Whether [Insert Path](../features/terminal.md#insert-a-path) lists the paths
  you chose most recently first (**Show recently used paths**, on by default).
  Turning it off also stops remembering them.
- Key bindings the terminal handles while focused: record a key, then pick an
  action such as sending text. They win over app shortcuts. You can also turn
  off the built-in terminal bindings.

Numeric controls use sliders, on/off options use switches, and fixed choices use
dropdowns. Sliders keep their place while their value changes, and save once,
when released or when Settings closes. Terminal sliders also preview in the
terminals while dragging. Spacing and thickness offer a pixels/percent dropdown; changing
units keeps the numeric adjustment within the supported range.

**Reset terminal settings**, at the bottom of the section, returns everything
on it, including key bindings, to its default after you confirm.

Themes remain in **Settings → Appearance**. Shell and history limits remain
in **Settings → Local Server**. Quick Terminal opacity combines with terminal opacity.

On the first launch without `terminal.toml`, Muxy imports the supported values
from its old `ghostty.conf`, including included files and custom terminal key
bindings. The original files stay intact. Later edits to those old files have
no effect. Any unsupported legacy options appear under **Imported settings**
until you dismiss them.
Older backups and 1.x imports are converted to native preferences too. Legacy blur
and glass presets become native background vibrancy.

## Change settings from the command line

`muxy config` reads and changes every setting in `settings.toml` and
`terminal.toml`, and has the running app apply the change. Keys are the files'
own dotted paths; terminal keys start with `terminal.`.

```bash
muxy config list                         # every setting with its value
muxy config get appearance.dark_theme
muxy config set terminal.font_size 14
muxy config unset terminal.font_size     # back to the default
```

A key or value the app wouldn't use is refused, and the file stays as it was.
Remote servers stay in **Settings → Remote Servers**, and server settings use
`muxy settings`. See [Muxy CLI](../features/muxy-cli.md#app-settings).

## Ask an agent

**Ask Agent…** at the top of Settings asks which coding agent to use, then opens
a tab in Home with the agent running in the profile folder. It reads a
`muxy-settings` skill that Muxy writes to `.claude/skills/` and `.agents/skills/`
there, and changes settings with `muxy config`, so each change applies at once.
Tell it what you want, such as "use a larger font and a dark theme". As with
[extension agents](../extensions/agents.md), Muxy asks to install the `muxy`
command first if it's missing.

## Themes

Muxy ships 82 themes, 58 dark and 24 light. Their colors are tuned for
contrast against their background: text at least 7:1, accent colors at least
4.5:1 on dark themes and 3:1 on light ones, and dim text at least 3:1. Outside
the terminals, muted text and status words are strengthened to at least 4.5:1,
also in custom themes, as far as the background allows. So are the labels of
filled and Delete buttons. The edges of fields and empty checkboxes, off
switches and the keyboard focus ring are strengthened to at least 3:1. Pick the
app's light and dark themes in **Settings → Appearance**, or press
`Cmd+Shift+K`. Muxy follows the macOS appearance.

Earlier versions shipped about 490. If your selected theme is no longer
included, Muxy saves it to the profile's `themes/` folder unchanged, so it
keeps working as a custom theme.

Custom themes in the profile's `themes/` folder show up too. The chosen theme
colors the app and its terminals.

## Sidebar

`Cmd+B` expands and collapses the sidebar. **Settings → Appearance → Sidebar
view** picks what it lists:

- **Projects**, the default: projects with their worktrees. The current
  project's tabs are at the top of the window.
- **Tabs**: the open tabs of all projects, grouped by project and worktree. See
  [Tabs in the sidebar](../features/projects.md#tabs-in-the-sidebar).

The view button at the left of the sidebar footer switches the view too, as do
**Show Tabs in Sidebar** and **Show Projects in Sidebar** in the command
palette. The agents panel is shown or hidden for each view on its own, and is
off in the Tabs view at first.

**Collapsed sidebar style** in **Settings → Appearance** picks what a collapsed
sidebar leaves in the Projects view and in an extension sidebar: **Icons**, a
narrow column of icons, or **Hidden**. In the Tabs view a collapsed sidebar is
always hidden. While the sidebar is hidden, a dot on its button shows that an
agent waits for you, failed or finished in a tab you aren't looking at.

Turn on **Auto-hide sidebar** to give the window its full width. The sidebar
then stays out of sight until the pointer rests near the window's left edge,
below the title bar. It slides in as a floating panel over your tabs, expanded
or as icons as you left it, and slides away once the pointer leaves it. It
stays while one of its menus is open or you drag something.

With auto-hide on, `Cmd+B` shows or hides the floating sidebar instead of
resizing it. A sidebar shown this way stays until you press `Cmd+B` again,
click outside it, or pass the pointer over it and leave. A collapsed sidebar set
to Hidden never floats, and `Cmd+B` expands it into the floating panel.

The sidebar footer holds the view button, the filter field and the Extensions,
Remote Servers and Settings buttons. The view button's menu has the view, the
[workspaces and servers](../features/remote-servers.md#in-the-sidebar) shown and
the project order. The filter field (`Cmd+Shift+L`) narrows the list to what you
type; Escape clears it.
Turn off **Show sidebar footer** in **Settings → Appearance** to hide it. The
Settings button does not move to the top bar then: open Settings with `Cmd+,`
(`Ctrl+,` on Linux and Windows) and extensions from the command palette.

On macOS, the Tabs view has no top bar: the panes reach the top of the window,
and their headers move it. The dots button beside the plus holds what the bar
would show, except Open in App. Turn on **Show top bar** in **Settings →
Appearance** to show the bar with the project's name. Projects with tab groups
always show it, and so do Linux and Windows.

Turn off **Show top bar buttons** in **Settings → Appearance**, or run
**Toggle Top Bar Buttons** from the command palette, to hide the back and
forward arrows and the built-in buttons at the top of the window: Open in App,
existing terminals, new browser tab, zoom, layouts, Agent Sessions and the
Settings button that a collapsed sidebar moves there. The sidebar and rail
toggles, extension buttons and window controls stay. What the hidden buttons
do stays in the command palette and on their shortcuts. One exception: the app
list of Open in App has no command. **Open Project in Default App**
(`Cmd+Opt+O`) still opens the project in the default app; show the buttons
again to pick another app.

## Backup and restore

- **Export…** saves a `.muxy` file with your settings, `terminal.toml`, themes,
  server settings, extension preferences, remote server list, and local
  projects with their layouts.
- Under **Restore backup**, click **Choose backup…** and review the summary.
  Select **Restore on next launch** and reopen Muxy to apply the backup.
  **Cancel import** appears while an import is chosen or waiting for the next
  launch; cancelling a chosen one keeps an import that is already waiting.
  Muxy keeps a recovery copy in the profile’s `Backups/` folder and
  applies saved layouts to existing projects. Restart the local server to apply
  its restored settings.
- Backups never include running terminals, paired phones, extension packages,
  remote projects, or project files.

## Import from Muxy 1.x

**Import installed 1.x** reads Muxy 1.x's settings from this Mac. **Choose
1.x file…** takes a 1.x `.muxy` backup or `settings.json`. Review either one
under **Restore backup**. Muxy imports supported
settings, shortcuts, custom commands, local projects, workspaces, worktrees, and
terminal tabs, and lists what it skipped. Projects, tabs, and workspaces you
already have are kept. **Import installed 1.x** also brings the default shell
and extensions. Use **Import projects and workspaces** to bring over only
those parts of an installed 1.x profile.

## Extensions

**Settings → Extensions → Browse** installs extensions from the marketplace,
which is the [`muxy-app/extensions`](https://github.com/muxy-app/extensions)
repository on GitHub. Add other GitHub repositories as marketplaces under
**Marketplaces** at the bottom of **Browse**; see
[Marketplaces](../extensions/marketplaces.md).
New extensions start disabled; review their permissions and turn them on.
On **Installed**, use **Check for updates** to check marketplace extensions.
Updates are manual: use **Update all**, which appears when updates are
available, or update one from its page.
Building your own? Choose **Create Extension…** to
[have an agent build it](../extensions/agents.md), or see
[Extensions](../extensions/overview.md).

Extensions can put icons on the rail, a column on the right edge of the
window. Open and close it with the rail button at the end of the top bar. Turn
off **Settings → Appearance → Show rail** to hide the rail and its button and
show those icons in the top bar instead.

Language packs are extensions too. Pick a language in **Settings → Appearance →
App language**, or choose **Browse language extensions…**.

## File types and openers

Under **General → Files**, inspect the types registered by enabled extensions.
An extension opens matching project files from terminal links. If more than one
matches, choose an opener or turn on **Always use for this type** in the chooser
before selecting it. No match means Finder on macOS or the system file manager
on Linux. URLs keep their browser settings. Remote paths use remote-file
handling when no extension matches.

Use **File type rules → Add Rule** for custom types and defaults. Patterns such
as `*.md`, `*.tar.gz`, `.env`, and `Dockerfile` match filenames at any depth;
`docs/*.txt` matches a project-relative path. Matching ignores case. Choose an
extension, **Always ask**, or the file manager. Assigning an extension also
registers that custom pattern for it. Rules run from top to bottom; use **Move
Up** and **Move Down** to change priority. **Edit** changes a pattern or opener,
and **Remove** restores automatic matching for that rule.

**Always show the file opener** shows the chooser even for one matching
extension or a saved default. Unsupported files still go to the file manager.
Disabled or removed extensions are not candidates; their saved rules become
active again if they return. The old global `openers.file` setting is accepted
for compatibility and ignored. The topbar project-app choice only affects
explicit clicks on that control.

These preferences are stored in `settings.toml`:

```toml
[openers]
always_ask = false

[[openers.file_rules]]
pattern = "*.md"
opener = "preview:markdown"

[[openers.file_rules]]
pattern = "Dockerfile"
opener = "ask"

[[openers.file_rules]]
pattern = "*.pdf"
opener = "system.finder"
```

An extension opener ID is `<extension package name>:<file opener id>`.
