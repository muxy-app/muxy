# Server

`muxy-server` runs every terminal. The desktop app, the terminal UI, the CLI,
and phones are all clients of it. That is why terminals keep running after you
quit an app, and why several apps can show the same terminal.

```mermaid
flowchart LR
    DESKTOP["Desktop app"] <--> SERVER["muxy-server"]
    TUI["muxy terminal UI"] <--> SERVER
    CLI["muxy CLI"] <--> SERVER
    PHONE["Phone"] <--> SERVER
```

## Lifetime

- Apps and CLI commands start the server when they need it. You never need to
  start it yourself.
- It keeps running until you stop it, even with no app open.
- Stopping or restarting it ends every terminal. Saved screens and history are
  kept. Use the status bar, **Settings → Local Server**, or
  `muxy server stop --force`.
- Muxy never restarts it on its own while terminals are running. After an
  update, the desktop app replaces this computer's server once no terminals are
  running. It does the same for a remote server once a newer Muxy is installed
  there, see [Updating](remote-servers.md#updating).
- When the desktop app loses its connection, terminals keep their last screen
  and say so over it, with **Connect**. What you type isn't sent until the app
  is connected again.
- The desktop app reconnects by itself. If this computer's server dies without
  shutting down, as after `kill -9` or a hard crash, the app starts a new one. A
  server that shut down, as after `muxy server stop --force` or a plain `kill`,
  stays stopped until you press **Connect** or something else starts it. After
  **Stop Server** in the app, it waits for **Connect**.

## Sessions

- A session is one running terminal. It belongs to the project it was created
  in, wherever you `cd` later.
- It ends when its program exits, when someone ends it, or when the server
  stops. Closing the last pane that shows it ends it too.
- Quitting an app, detaching, a crash, or sleep never ends it.
- Its panes close when its shell exits cleanly or someone ends it. When the
  shell fails, with an exit code other than 0 or by a signal, the desktop app
  and the terminal UI keep the pane, with the last output and how it ended,
  until you close it. That includes a shell killed by a signal while the app
  isn't connected, as long as the server is still running when the app is back.
  If the server stopped since, the death may have been part of a computer
  restart, so the desktop app starts the shell again and the terminal UI closes
  the pane. With a server too old to say, they do the same.
- Any number of apps can show and type into a session at once. They share one
  size.
- **Existing Terminals** lists a project's sessions that this app isn't
  showing, and which app owns each one, so you can open them here too.

## History

- The server saves each terminal's screen and scrollback to disk, even when no
  app is watching. It is still there after the program ends or the server
  restarts.
- Scrollback size is a byte budget per terminal, 16 MiB by default. Older
  history loads as you scroll.
- Ended sessions and their saved output are removed after 7 days.

## Settings

Server settings apply to everyone using that server. Change them in
**Settings → Local Server**, with `muxy settings set`, or in `server.toml`:

| Setting | `server.toml` key | Default |
| --- | --- | --- |
| Default shell | `default_shell` | Your account's login shell (what `chsh` sets), else `$SHELL`, else `/bin/zsh` on macOS and `/bin/sh` on Linux |
| History budget per session | `history_budget_bytes` | `16777216` (16 MiB) |
| Shell integration | `shell_integration` | `true` |
| Resume programs after a restart | `enabled` in `program-resume.toml` | `true` |
| Programs to resume | `programs` in `program-resume.toml` | `claude`, `codex`, `copilot`, `cursor-agent`, `droid`, `nvim`, `omp`, `opencode`, `xal` |

The resume settings live in `program-resume.toml` beside `server.toml`, so older
servers can still read `server.toml`. Backups don't include them yet.

Shells start as login shells. Changes apply to new terminals. A new history
budget applies to saved history after the server restarts.

## Shell integration

Shell integration lets Muxy track each terminal's folder, jump between prompts,
and select a command's output. It loads automatically for zsh and fish, without
editing your startup files.

Bash is opt-in. Add this to the file your Bash profile loads for interactive
shells:

```bash
if [[ ${MUXY_SHELL_INTEGRATION:-0} == 1 ]]; then
    source "$MUXY_SHELL_INTEGRATION_DIR/muxy.bash"
fi
```

Every terminal gets `TERM=xterm-256color`, `COLORTERM=truecolor`,
`TERM_PROGRAM=muxy`, `MUXY_SERVER_ID`, and `MUXY_SESSION_ID`. If `LANG`,
`LC_ALL`, and `LC_CTYPE` are all unset or empty, Muxy sets `LANG` to an
installed UTF-8 locale for the system language and region, or else `C.UTF-8` or
`en_US.UTF-8`, so non-ASCII text displays correctly. If none of these is
installed, it leaves them unset.

## Program resume

When the server stops or restarts, a program that was running in a terminal
can start again in the new shell of that pane, in the folder it was in. This is
how Claude Code survives a server restart.

- **Programs that report it.** Any program can say how to resume itself with
  the [program resume protocol](https://www.superlogical.com/rex/docs/build/program-resume)
  (OSC 7577). While resume is on, Muxy gives each new terminal on macOS and
  Linux a fresh `OSC7577_TOKEN` and accepts only reports signed with it, so output from `cat`, logs, or SSH can't create one.
  Reports must come from a process of the same user on that terminal, dated
  within 60 seconds.
- **Claude Code.** Claude Code doesn't report it yet, so Muxy reads the session
  Claude writes for its process and resumes it with `claude --resume ID`, once
  that conversation is saved, which happens after its first message. A Claude
  with nothing sent yet comes back as a plain shell. A program that reports
  for itself takes precedence.
- **What survives.** Only a program running when the server stopped. A
  program that exits, a terminal you close, and a saved session that's
  discarded or expires each drop the record. Each record runs at most once,
  and a failed resume isn't retried.
- **Where it runs.** zsh and Bash with [shell integration](#shell-integration)
  run it at the first prompt, after your startup files, with its arguments
  passed exactly as reported, never as shell text. When it exits you're back
  in that shell. Fish, PowerShell, Windows, a missing folder, a server running
  as root, and the terminal UI, which closes ended panes, start a plain shell.
- **Which programs.** Only names on the allowlist resume. Turn it off with
  **Resume programs after a restart**, or
  `muxy settings set resume-programs false`.

Programs that don't take part see only an extra environment variable, and
their panes behave as before.

## Files

Everything lives in one profile folder:

| Platform | Stable | Beta |
| --- | --- | --- |
| macOS | `~/Library/Application Support/Muxy 2` | `~/Library/Application Support/Muxy Beta` |
| Linux | `$XDG_STATE_HOME/muxy`, or `~/.local/state/muxy` | `$XDG_STATE_HOME/muxy-beta`, or `~/.local/state/muxy-beta` |

| File | What it holds |
| --- | --- |
| `server.toml` | Server settings |
| `program-resume.toml` | [Program resume](#program-resume) settings |
| `server.log` | Server log |
| `server.sock` | The socket apps connect to |
| `sessions/` | Projects, sessions, saved terminal output, and the programs to resume |
| `remote.json` | Mobile access settings, paired phones, and their push notification registrations |
| `settings.toml`, `terminal.toml`, `themes/` | Desktop app settings, see [Settings](../user-guide/settings.md) |
| `tui-state.json` | Terminal UI layouts |

Set `MUXY_DIR` to use a different profile folder. Development builds use
`Muxy Dev` (`muxy-dev` on Linux), so they never touch your real data.
