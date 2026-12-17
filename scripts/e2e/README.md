# Muxy in VMs

Muxy is tested in this Mac's shared VMs through the global `vm` skill
(`~/.agents/skills/vm/SKILL.md`): one VM per OS (`vm-macos`, `vm-wayland`,
`vm-x11`, `vm-windows`), leased first come. A run leases the OSes it tests as
`muxy-<run>`, works only in `~/work/muxy-<run>` in each guest, and gives them
back with `e2e clean`. Testers name a VM `muxy-e2e-<run>-<platform>`; `e2e` maps
that to the shared VM. Never two testers on one OS at once.

This folder is Muxy's harness:

| File | What |
| --- | --- |
| `e2e` | The host driver: `e2e help` lists every command. `E=scripts/e2e/e2e` below |
| `tester.md` | The tester protocol: every rule for driving a VM. Hand it to every tester |
| `suites/` | The release suites, S01 to S15 |
| `one-change.md` | Testing one feature or fix on the platforms it affects |
| `guest/` | The guest helpers `up` copies into the work folder |

Two ways to use it:

- **One change** (while building a feature, after a fix): [one-change.md](one-change.md),
  which follows the `vm` skill's `references/testing.md`.
- **A release pass** ("does everything still work?"): the rest of this file.

Run every command from the main checkout's root. Read first: `docs/product/README.md`,
`docs/tech/README.md`, and [the tester protocol](tester.md).

`MUXY_E2E_PACKAGE` selects the Cargo package and `MUXY_E2E_BINARY` selects its executable. Both default to `muxy-app`.
For Rune, use `export MUXY_E2E_PACKAGE=muxy-app-next MUXY_E2E_BINARY=muxy-next` from `up` through `clean`.

# Release pass

You are the **coordinator**. You never drive a VM yourself. Low-cost tester
subagents bring up the guests, build the current working tree, and run the
suites through `swiftvm control` (keys, typing, clicks, screenshots) and Muxy's
CLI. You plan the run, dispatch testers, review their evidence, and report.

## 1. Scope

| Argument | Platforms |
| --- | --- |
| empty, `all` | `macos`, `wayland`, `x11` |
| `linux` | `wayland`, `x11` |
| `macos`, `wayland`, `x11`, `windows` | that one |

Anything else: stop and show this table.

## 2. Prepare (host only)

```sh
E=scripts/e2e/e2e
$E preflight
$E prepare                       # prints the run id, e.g. r10302015
$E lease <run> <platforms>       # in the background: it waits while another project holds a VM
```

`preflight` shows `vm status` (who holds each VM, who waits) and fails when a
`base-*` template is missing; templates belong to the `vm` skill, see
"Templates" at the end of this file. It also fails when the host
DHCP pool for SwiftVM is full: a guest then gets no IPv4 address, and its build
can't reach github.com. Ask the user to run `e2e dhcp-prune` in their own
terminal, because it needs sudo. `up` also stops with `ENV:` when a guest has no
network, or when `swiftvm control` can't see its desktop; that is a template
defect for the `vm` skill. If `vm status` shows a lease held by an earlier
`muxy-<run>`, ask the user whether to clean it up (`e2e clean <old run>`): it
blocks every other project.

`prepare` exports the working tree (tracked edits and new files included) to
`target/e2e/<run>/source.tar`; `prepare <run> <checkout>` exports another
checkout, such as a worktree. If you edit source later, run a new
`prepare` and a new run; never mix sources within a run.

`lease` takes the run's platforms (default all four) in the order macos,
wayland, x11, windows, so two projects never wait on each other. Start it with
`run_in_background` and dispatch testers meanwhile: each tester's `up` also
leases its own OS and waits in line for it if needed. Once a run holds an OS,
no other project can use it until `clean`.

## 3. Pick the tester model

Choose the cheapest model that has a shell and can **read PNG images**; the
tests are mechanical and need no reasoning beyond comparing what is seen with
what is written. Prefer, in order:

| Harness | Tester |
| --- | --- |
| Claude Code | `model: "haiku"` on a general-purpose subagent |
| Codex / ChatGPT agents | `gpt-6-luna` (or the cheapest listed `mini` model), low reasoning effort, `fork_turns: "none"` |
| Anything else | the cheapest available model that has shell and image input |

Set the model per subagent; never change the user's global settings. If no
cheaper model exists, use your own model for testers, but still delegate.

## 4. Dispatch

Each platform has one VM, leased to the run, and runs its batches **in
order**; the platforms run **in parallel**. One tester per batch, fresh context
each time. Never let two testers touch the same VM at once.

| Batch | Suites | Notes |
| --- | --- | --- |
| A | boot, S01, S02 | Leases the VM and builds with `e2e up` |
| B | S03, S04 | |
| C | S05, S06 | |
| D | S07, S08 | |
| E | S09, S10 | |
| F | S11 | |
| G | S12, S14 | Terminal UI and terminal images |
| H | S13, S15 | Extensions, AI and agent dialogs, language packs |

Start batch A for every platform in one message. When a platform's batch
finishes, start that platform's next batch right away; don't wait for the
other platforms. If batch A reports `BOOT: FAIL`, stop that platform. However
a run ends, finish with step 6.

Give each tester exactly this prompt, filled in:

```text
You are a Muxy E2E tester. Work only through the commands in the tester protocol.
Read and follow: scripts/e2e/tester.md
Run id: <run>    Platform: <macos|wayland|x11|windows>    VM: muxy-e2e-<run>-<platform>
Batch: <A-F>     Boot first: <yes for batch A, otherwise no>
Suites, in order: scripts/e2e/suites/<file>.md, ...
Return your report as your final message.
Do not spawn agents, edit repository files, or debug Muxy's source.
```

## 5. Review

Testers' verdicts are evidence, not conclusions. Save each returned report
as `target/e2e/<run>/<platform>/report-<batch>.md`. For every report:

1. Read the summary block. Any `FAIL`, `BLOCKED` or `INSTRUCTION` row needs
   your review; a `PASS` row with no evidence path is treated as `BLOCKED`.
2. For each problem row, open its screenshots and log excerpts yourself and
   classify it:
   - **Product bug**: Muxy behaved against the suite's expectation and the
     docs. Keep it.
   - **Environment**: VM, template, or tooling failure. Fix the script if it
     is routine; a template problem goes to the user (see "Templates" at the end of this file).
   - **Test defect**: the suite's steps or expectation are wrong. Fix the
     suite after the run, and say so in the final report.
   - **Flaky**: re-run only that test once with a new tester (same VM,
     after its batch) and keep both results.
3. Spot-check one `PASS` screenshot per suite to keep testers honest.

## 6. Finish (mandatory)

A run is not finished until it holds no lease. Other projects wait for these
VMs, so give them back as soon as the last batch has reported, before you write
up, and also when the run failed or was stopped early.

1. **Clean up.** `clean` copies each guest's logs into
   `target/e2e/<run>/<platform>/logs/`, quits everything, deletes the run's
   work folder and what it left outside it, and releases every lease the run
   holds. Then check:

   ```sh
   scripts/e2e/e2e clean <run>
   scripts/e2e/e2e vms <run>    # must say muxy-<run> holds no lease
   ```

   If `clean` says the run still waits in line for an OS, stop that `e2e lease`
   or `e2e up` first, then clean again. If `vm release` refuses because the
   guest disk grew, report what it lists; never pass `--keep-growth` or
   `--force` yourself. Clean only this run; never another run's lease or
   another project's.

   Keep a VM only when the user asked before the run ended to inspect a
   failure there. `e2e down muxy-e2e-<run>-<platform>` quits the app and keeps
   the lease; tell the user it blocks every other project, and clean as soon
   as they are done.

2. **Report to the user:**
   - Source: commit, dirty file count, archive digest (`target/e2e/<run>/source.txt`).
   - A platform × suite table: pass / fail / blocked counts.
   - Each confirmed product bug: test id, platform(s), expected vs actual, the
     key screenshot and log paths, and how reproducible it was.
   - Environment problems and test defects, separately, with what you changed.
   - What is not covered (see the coverage table below).
   - That the run holds no lease, from `e2e vms <run>`.

## Coverage

| Suite | Feature |
| --- | --- |
| [S01](suites/01-launch.md) | Build identity, first launch, server auto-start |
| [S02](suites/02-terminal.md) | Terminal I/O, Unicode and color, Ctrl+C, scrollback, find, paste, shell integration, copy, font size |
| [S03](suites/03-tabs-panes.md) | Splits, focus, zoom, close confirmation, tabs, rename, detach and Existing Terminals |
| [S04](suites/04-projects.md) | Add project, Git status, CLI sessions in the app, rename, switch, delete |
| [S05](suites/05-persistence.md) | Terminals outlive the app, restore on launch, server stop and reconnect, End All Sessions and Quit |
| [S06](suites/06-clients-agents.md) | CLI input into a visible terminal, terminal UI, shared sessions, program status, agent activity |
| [S07](suites/07-layouts-worktrees.md) | Project layouts, worktrees from CLI and UI |
| [S08](suites/08-settings.md) | Settings window, saved preferences, theme picker, sidebar, command palette |
| [S09](suites/09-browser.md) | Built-in browser, CLI automation, address bar, back |
| [S10](suites/10-composer.md) | Composer send |
| [S11](suites/11-worktrees.md) | Worktrees end to end: discovery, form and CLI creation, setup and teardown commands, location templates, register, switch, rename, dirty and clean removal, lost folders, hiding, removing the parent |
| [S12](suites/12-terminal-ui.md) | Terminal UI: isolated server, idle output limit, splits, suspend and resume, detach and restore, resize, two windows sharing one layout |
| [S13](suites/13-extensions.md) | Extensions: store listing, load, enable, panel, reload, broken package, disable and unload, floating panels |
| [S14](suites/14-terminal-images.md) | Terminal images: Kitty, iTerm and Sixel, file and temp-file transfers, the named-pipe guard, DA1, restore after restart, scrolling |
| [S15](suites/15-agents-language.md) | Commit dialog, Create Extension with an agent, Linux install of the `muxy` command, symbol language packs |

Not covered: remote servers and pairing (need a second machine), mobile,
`muxy worktree checkout-pr` (needs a GitHub remote),
Quick Terminal (needs a recorded global shortcut), dictation, extensions
marketplace (network), updates, AI commit/PR (needs signed-in tools).
On Windows, run the named control steps against `muxy-next` through UI Automation.
Skip steps that require missing guest fixtures or unsupported platform features.

## Changing the suites

Write steps a model can follow without judgment: one action per step, exact
keys for both platforms, an exact expected result, and a check that doesn't
rely on typed text (see "Markers" in the tester protocol). Click with
`$E click-element $VM <name>`, using the control's accessible name (its
`aria_label`, or the English text of its `tr!` label), and use `$E click` only for what
isn't a control, saying why in that step. Never click by accessibility ID
(`project-row-alpha`, `settings-toggle-...`): `swiftvm control` reports only each
control's role, name and position, not Muxy's IDs, so an ID never matches. When
a name repeats, add `--role <role>` (as `look` prints it: `button`, `toggle`,
`textfield`, `item`, `tab`, ...; use the Linux names: `toggle` also
matches macOS's `checkbox`, and `tab` also matches macOS's `radio`) or `--nth <n>` (the nth match in tree order),
and say in the step why. `--right` finds the control by name and right-clicks it with the
pointer. `click-element` fails and lists the matches when a name is ambiguous. For a native dialog on macOS, ask
for `$E desktop $VM look --app "${MUXY_E2E_BINARY:-muxy-app}"` as well as a shot (`swiftvm control`
has no `snapshot` action). Verify new steps
in a guest before committing them. Keep `tester.md` the single
place for shared rules.

## Templates: what Muxy needs

- The account `dev`, logged in to its desktop with no screen lock, blanking or sleep, and
  `swiftvm control` able to see and drive it. On Wayland the portal's screenshot
  permission is granted, because its consent dialog takes no synthetic input.
- Rust `1.99.1` (Muxy's `rust-toolchain.toml`) and `stable`, with rustfmt and clippy,
  through rustup in `~/.cargo`.
- Zig 0.17: `~/.local/zig-0.17.0/zig` on Linux, Homebrew's `/opt/homebrew/opt/zig/bin/zig`
  on macOS (the official archive fails to link against recent Apple SDKs),
  `~\.local\zig-0.17.0\zig.exe` on Windows.
- Linux (Ubuntu 26.04): the build and desktop packages in `linux-root.sh`, including
  `wl-clipboard`, `xclip`, `xdg-utils`, `zsh` and `fish`. `wayland` is GNOME 50 on
  Wayland; `x11` is Xfce on native X11, because GNOME 50 has no X11 session.
- macOS: full Xcode with its Metal toolchain.
- Windows: VS Build Tools, LLVM, Git, Python and PowerShell 7.
- A Git identity, and a `~/.zshrc` so zsh starts at a prompt.
- `python3` and `jq`, which the guest helper uses. macOS has both; check that Linux does.
- For `ime-fixture` on Linux: `ibus-libpinyin`. Without it the fixture installs it with
  `apt-get`, which a lease shouldn't do.

On macOS, `swiftvm-agent` (which launches the app, so macOS charges the app's file access to
it) must be allowed into Desktop, Documents, Downloads and Music, or the project picker
raises a consent dialog over the app. The `vm` skill makes those grants in `base-macos`.

If a run needs a tool every lease would need, it belongs in the template: tell the user,
don't install it in the VM.
