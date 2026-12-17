# Testing one change in VMs

Prove that one feature or fix works in the real app, on the platforms it can
affect. Follow the `vm` skill's workflow (`~/.agents/skills/vm/references/testing.md`):
scope, scenarios, testers, review, fix and retest, finish. This file has what is
Muxy's own. The harness is `E=scripts/e2e/e2e`; [the tester protocol](tester.md)
holds every rule for driving a VM, so read it before writing scenarios and don't
repeat its rules. For "does everything still work?", run the release pass in
[README.md](README.md) instead.

## Where to test

Take the first rule that applies, and state your choice:

| Rule | Platforms |
| --- | --- |
| The user named platforms | Those (`linux` = `wayland` and `x11`, `all` = all four) |
| The change is only compiled or only reachable on one OS | That OS (Linux = `wayland` and `x11`) |
| Anything else, including shared UI | `macos`, `wayland`, `x11`, `windows` |

Some features can't be tested in a guest, such as remote pairing or anything
that needs signed-in tools (see "Not covered" in
[README.md](README.md)). Tell the user which criteria that leaves
unproven; never report them as passing.

## Prepare

Run every command, and start every tester, from the main checkout's root. From a
worktree, find it with `git worktree list` and pass the worktree to `prepare`.

```sh
cargo check -p muxy-app                       # A compile error shouldn't cost a VM build
$E preflight
$E prepare                                    # This checkout; prints the run id
$E prepare "$(date +r%m%d%H%M)" <worktree>    # Another checkout
$E lease <run> <platforms>                    # In the background: it waits while others hold a VM
```

- `preflight` shows `vm status` and fails when a `base-*` template is missing:
  see "Templates" in README.md.
- `lease` takes the platforms in scope in the order macos, wayland, x11, windows.
  Run it with `run_in_background` and write the scenarios meanwhile; each
  tester's `up` also leases its own OS if it isn't held yet.
- Every task gets a new run, so its own leases and work folders. Never reuse an
  earlier task's run, even for the same branch or feature. If `vm status` shows a
  lease held by another `muxy-<run>`, leave it alone and ask the user whether to
  clean it up; another session may be using it.
- `prepare` copies tracked edits and new files, so nothing needs committing. It
  doesn't copy dependencies. GPUI comes from its Git fork, with `--locked`, so a
  fork change must be pushed and in `Cargo.lock` before the guest can build it.

## Scenarios

Write them to `target/e2e/<run>/scenarios.md`, in the format of
[the suites](suites/08-settings.md), which also lets you copy any existing test
that fits. Start with `$E g $VM reset`, then the exact steps to reach the feature.

Things the harness doesn't do for you:

- **New shortcuts.** `$E press` knows only the shortcuts listed in `ACTIONS` in
  `scripts/e2e/e2e`. Add the new one there, for both platforms.
- **Setup.** `reset` wipes the profile (`~/work/muxy-<run>/state`) and recreates the
  fixtures (`~/e2e`, a link to `~/work/muxy-<run>/e2e`: `alpha`, `beta`, `gamma`, `site`). Build any other state after
  it, in steps: run `$E g $VM muxy ...`, or type into a terminal, then
  `$E g $VM quit` and `$E g $VM launch` if the app reads it at startup.
- **Missing commands.** If a step needs something the protocol lacks, add it to
  `scripts/e2e/guest/muxy-e2e` and document it in the protocol's Commands table.
  `up` copies the helper to the guest each time. Anything it writes goes in the
  work folder; if it must write elsewhere, its `cleanup` command must delete it.
- **Platform differences.** Say so in the test: `SKIP on wayland and x11.`
- **Windows.** The guest helper is `muxy-e2e.ps1`, with a subset of the
  commands (`$E g $VM help` lists them). Paths like `'~/e2e/beta'` still work.
  Its terminals run PowerShell 7, so write typed commands for it, and mark
  tests that need a missing fixture `SKIP on windows`. For `muxy-next`, use
  `click-element` with the same names, roles and tree order as on macOS and Linux.
  The GPUI build still needs shortcuts or screenshot coordinates on Windows.

## Testers

Pick the tester model as in step 3 of [README.md](README.md). Start one tester per
platform, in parallel, in one message, with exactly this prompt, filled in:

```text
You are a Muxy E2E tester. Work only through the commands in the tester protocol.
Working directory: <main checkout root>
Read and follow: scripts/e2e/tester.md
Run id: <run>    Platform: <macos|wayland|x11|windows>    VM: muxy-e2e-<run>-<platform>
Batch: <attempt number, starting at 1>     Boot first: yes
Suites, in order: target/e2e/<run>/scenarios.md
Return your report as your final message.
Do not spawn agents, edit repository files, or debug Muxy's source.
```

`Boot first: yes` is right for every attempt. On attempt 1, `$E up` leases the VM
(waiting in line if another project holds it) and builds from nothing in the run's
work folder. On later attempts the run still holds the lease, so it imports the
source from the latest `prepare` and rebuilds incrementally.

Save each report as `target/e2e/<run>/<platform>/report-<attempt>.md`. To retest
after a fix, `$E prepare <run> [checkout]` with the same run id replaces the source
for the run's VMs; then start the testers again with the next attempt number.

## Finish

```sh
$E clean <run>
$E vms <run>    # Must say muxy-<run> holds no lease
```

`clean` copies the logs into `target/e2e/<run>/`, quits everything, deletes the run's
work folder and what it left outside it, and releases each lease. Keep a VM only if
the user asked, and tell them it blocks every other project until they are done.
