# Terminal

Muxy's terminals run in the [server](server.md), powered by
[Ghostty](https://github.com/ghostty-org/ghostty). They keep running after you
quit the app, and every app shows the same screen and history.

## Tabs and splits

| Action | Default shortcut |
| --- | --- |
| New tab | `Cmd+T` |
| New tab in Home | `Cmd+N` |
| Split right / down | `Cmd+D` / `Cmd+Shift+D` |
| Move focus between panes | `Cmd+Opt+Arrows` |
| Zoom the pane | `Cmd+Shift+Return` |
| Close pane / tab | `Cmd+W` / `Cmd+Shift+W` |
| Next / previous tab | `Cmd+]` / `Cmd+[` |
| Go to tab 1–9 | `Cmd+1`–`Cmd+9` |

- Every terminal pane has a header with its icon (an agent's own icon while one
  runs there) and title. At a prompt, the header names the shell, such as
  `zsh`, rather than the folder, unless the shell sets its own title. Beside
  the title, dimmed, the header shows the folder the terminal works in, such as
  `~/Projects/muxy`, unless the title already shows it. A new terminal shows
  no title until its shell draws its first prompt or half a second passes
  after it connects, so the title appears once. The focused pane, or
  the one under the pointer, shows buttons there to split it right or down,
  float it, maximize it, or close it. In a narrow pane, the buttons that would
  crowd out its name move into a **More Actions** button.
  Beside the window controls, a pane with room for only one button shows **More
  Actions**, which then holds Close too. If even that button needs the title's
  place, the focused pane hides its title; `Cmd`-drag still moves the pane.
  Drag a pane by its title to move it, as with `Cmd`-drag; in a tab window, the
  empty part of the top pane header moves the window instead. Right-click the
  header for the same menu as the terminal.
  A terminal's header takes the background a full-screen app paints its screen
  in, so it blends with the app. Turn headers off with **Settings → Appearance
  → Show pane headers**.
- Panes that aren't focused are dimmed below their headers, and the focused
  pane's tab is underlined.
- New tabs and panes open in the project folder. Turn on **Settings → Terminal →
  Keep working directory** to open them in the focused pane's folder instead. A
  new tab in another project still opens in that project's folder.
- Drag dividers to resize, or even them out with **Equalize Splits**
  (`Cmd+Ctrl+=`, or a pane's right-click menu). `Cmd`-drag a pane onto another
  pane to swap them, or onto an edge to dock it there.
- **Split Left** and **Split Up** are in a pane's right-click menu, the
  **Window** menu and the command palette. They have no default shortcut; give
  them one in **Settings → Keyboard**.
- Right-click a tab to rename, color, or pin it. Pinned tabs stay first and
  can't be closed until unpinned.
- **Copy Session ID**, in the right-click menus of a terminal and its tab and in
  the command palette, copies the ID that `muxy` commands such as
  `muxy session send` take.

See [Keyboard shortcuts](../user-guide/keyboard-shortcuts.md) for the full
list.

## Floating terminals

A terminal can float over the workspace in a panel of its own, like a small
window inside Muxy.

- **Float Pane** in a terminal's pane header, its right-click menu, or the
  command palette floats it. A pane alone in its tab takes its tab along. Only terminals float.
- Drag the empty part of the pane headers along the panel's top to move it,
  and its edges or corners to resize it. With pane headers turned off, the
  panel has a bar of its own to drag. Clicking a panel brings it to the front.
  Muxy remembers where each one sits.
- A floating terminal belongs to its project and starts out showing only while
  that project is selected. The scope button in its pane header (a folder, or
  a globe once it shows everywhere), **Show in All Projects** in its
  right-click menu, or the command palette keeps it over every project
  instead; **Show Only in** the project goes back.
- Inside a floating panel, `Cmd+D` and `Cmd+Shift+D` split it, and its panes
  move by their titles or with `Cmd`-drag into other tabs, onto the tab bar,
  or into another project, as in a tab window. Terminal panes dragged onto it
  dock there.
- **Dock as Tab** in its pane header or right-click menu puts it back among its
  project's tabs. **Move to New Window** gives it a window of its own, and
  **Float Pane** floats a tab window's terminal back over the main window.
- **Minimize** (the minus button) collapses a floating terminal into a pill at
  the bottom right of the window. Click its icon and title to restore it to its
  previous size and position. Its splits and terminals stay running. Minimized
  terminals follow their project scope; scroll the row when it fills up.
- **Toggle Floating Terminals** (`Cmd+Opt+F`, or the View menu) hides every
  floating terminal and shows them again. Hidden terminals keep running.
  Clicking a notification for a hidden one shows it.
- Floating terminals, where they sit, and whether they are hidden or minimized
  come back after a restart. Toggling floating terminals preserves minimization;
  clicking a notification for a minimized terminal restores it.

## Closing and detaching

- Closing a pane ends its terminal, unless another pane in any app still shows
  it.
- Muxy asks first when a program other than the shell is running. The close
  button is the default: Return presses it unless Tab has moved to another
  button. Escape cancels.
- **Detach Terminal** in the pane's right-click menu removes the pane but keeps
  the terminal running.
- **Existing Terminals** (`Cmd+Opt+T`, or the project menu) lists the project's
  terminals that this app isn't showing and opens one in a new tab. Each is
  named by its tab name or what is running in it, with its folder and the app
  that owns it, if any. Type to filter by any of these. A server too old to say
  what is running lists terminals by number.
- Set **Settings → General → When closing tabs or panes** to **Detach** to make
  every tab and pane close a detach.
- Quitting the app or closing its window never ends a terminal. **End All
  Sessions and Quit** in the app menu ends every terminal on this computer,
  after asking first.

## Find

`Cmd+F` searches the focused terminal, including all of its history. `Return`
or `Cmd+G` goes to the next match, `Cmd+Shift+G` to the previous. Search is
plain text and case-insensitive; **Aa** makes it case-sensitive.

## Copy and paste

- `Cmd+C` copies the selection. `Ctrl+C` goes to the program.
- Turn on **Settings → Terminal → Copy on select** to copy when you select.
- When a program uses the mouse, hold `Shift` to select text or open the
  right-click menu.
- Pasting an image into a local terminal sends `Ctrl+V`, so AI tools can read
  it from the clipboard.

## Insert a path

**Insert Path…** (`Cmd+Ctrl+I`, or the command palette) opens a list of the
files and folders in the terminal's folder, right at the cursor, and types the
path of the one you pick.

- Type to filter by name, ignoring case. Names that start with a dot show once
  the filter starts with one.
- `Up` and `Down` move through the list. `Return` types the selected row's
  path and closes the list. Nothing is run: Return is never sent for you.
- `Tab` opens the selected folder. So does typing its name and a `/`, and you
  can type `../`, `~/`, or a path from `/` to go anywhere. `Backspace` in an
  empty filter goes to the folder above.
- A path inside the terminal's folder is typed relative to it, such as
  `crates/muxy-app/Cargo.toml`. Any other is typed in full. Folders end with a
  `/`.
- Plain paths are typed as they are. A path with spaces or other special
  characters is quoted for the shell or program in the foreground, as dropped
  files are. Where it can't be quoted safely, such as inside `ssh` or `tmux`,
  it isn't typed and the list says so.
- Paths you chose recently, and the folders that hold them, are listed first
  with a clock. Muxy remembers them for each server, for all its terminals.
  Turn that off with **Settings → Terminal → Insert Path → Show recently used
  paths**.
- `Esc`, the shortcut again, or a click elsewhere closes the list.

The list follows the terminal's folder, which needs
[shell integration](server.md#shell-integration) to keep up with `cd`. On a
[remote server](remote-servers.md) it lists that computer's files; a server
running an older Muxy asks to be updated first.

## Links and files

- `Cmd`-click a URL or file path to open it. Paths with `:line:column` jump to
  that line in supporting extensions.
- Enabled extensions register supported file types. One match opens directly;
  multiple matches show a searchable chooser. Turn on **Always use for this
  type** before choosing to save a default.
- **Settings → General → Files** manages custom patterns, per-type defaults,
  rule priority, and when the chooser appears. Unmatched local files and folders
  go to Finder or the system file manager.
- The project-app picker in the topbar only opens the project when clicked;
  it never controls terminal file links.
- Web links open in your system browser, or in the
  [built-in browser](browser.md) when **Settings → Browser** says so.
- Dropping files on a terminal pastes their paths.
- On a [remote server](remote-servers.md), dropped and pasted files are
  uploaded first and the remote path is pasted. `Cmd`-clicking a remote file
  opens a matching extension, or offers remote-file actions including a read-only copy.

## Shell integration

With [shell integration](server.md#shell-integration), Muxy tracks each
terminal's folder, and you can:

- Jump between prompts with `Cmd+Up` and `Cmd+Down`.
- Select a command's output with **Select Command Output** in the Edit menu or
  the right-click menu.

## Program status

Tabs show the progress a program reports with OSC 9;4 or the
[program status protocol](https://www.superlogical.com/rex/docs/build/program-status)
(OSC 7501), which wins when a program sends both. Working and waiting clear
when the program exits; a reported error stays until the next report. Scripts
can report with `muxy status`, for example
`muxy status working --app deploy --msg "Uploading"`.

## Quick Terminal

A terminal that drops down from the top of the screen from anywhere. Record a
global shortcut in **Settings → Quick Terminal** first; none is set by default.

It keeps one terminal in your home folder, hides when it loses focus, and has its own size
and transparency settings. Click the pin button to keep it open and above other
windows on every desktop; Muxy remembers the choice. On macOS, click the detach
button to turn it into a window you can drag by its header and resize from its
edges. A detached Quick Terminal stays open when it loses focus, and Muxy
remembers its position and size. Click the button again to dock it back to the
top of the screen. `Cmd+W` closes it and ends
its terminal, whatever the close setting, unless another pane still shows it.

## Appearance and configuration

Fonts, colors, transparency, vibrancy, cursor, padding, selection, scrolling,
and key bindings are in **Settings → Terminal**, saved to `terminal.toml`.
Themes are in **Settings → Appearance**. See
[Settings](../user-guide/settings.md#terminal-configuration).

- `Cmd+=` and `Cmd+-` change the focused pane's font size. `Cmd+0` resets it.
- `Option` acts as `Alt` by default (configurable in Terminal settings).
- Programs can show images with the Kitty graphics protocol, Sixel, or iTerm2
  inline images. Kitty images can also be passed as a file, a temporary file,
  or shared memory, by programs on the computer that runs the terminal. Muxy
  reads only regular files. As in Kitty and Ghostty, it deletes a temporary
  file or shared memory once it has read the image. Kitty's PNG format also
  accepts JPEG, GIF, WebP, BMP, TIFF and ICO files. Pictures over about a
  million pixels are scaled down to fit. Raw pixels sent with the Kitty
  protocol show at full size up to about two million pixels, and larger ones
  are scaled down to that. Programs that replace their image many times a
  second, such as `mpv --vo=kitty` or remote desktop viewers, play smoothly:
  each picture stays until the next is ready.
- Animated images play in the desktop app: animations a program sends with
  the Kitty graphics protocol, and animated GIFs shown as iTerm2 inline images
  or through Kitty's PNG format. A GIF sent through Kitty's PNG format plays
  when the same command sends and shows it; one sent first and placed later
  shows its first frame. GIFs play without end. A GIF whose frames pass about
  32 MB is scaled down to fit, and a very long one loses its last frames. A
  terminal keeps about 136 MB of images; past that, the oldest ones go, as in
  Kitty and Ghostty. A saved screen keeps the frame that was showing.
- Images stay with their rows when output pushes them into scrollback, and
  scrolling back shows them again, as stills. A terminal's saved history,
  read after it ends or the server restarts, keeps only its text.
