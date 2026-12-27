# Remote Servers

Muxy can work with projects on other computers over SSH, or by
[pairing](#pair-with-another-computer) with them. Each computer runs its
own `muxy-server`, so remote terminals keep running when you disconnect, just
like local ones. Remote projects sit in the same sidebar as local ones, under
their server's heading.

```mermaid
flowchart LR
    APP["Desktop app or muxy"] -->|"SSH · muxy stdio"| REMOTE["muxy-server<br/>on the other computer"]
```

## Requirements

- SSH access to the computer with your keys, agent, or certificates. The
  desktop app also supports password logins.
- A trusted host key. Run `ssh <host>` once to accept it.
- Muxy [installed there](../user-guide/getting-started.md#cli-and-server-only),
  on `PATH` or in `~/.local/bin`, at a version that speaks the same protocol as yours.
- macOS 14 or newer, or Linux with glibc 2.35 or newer, on x86_64 or ARM64.

On Linux hosts that end your processes when you log out, run
`loginctl enable-linger` so the server keeps running after SSH disconnects.

## In the desktop app

1. Open the **Servers** section at the bottom of the sidebar and choose
   **Add Server…**.
2. Enter the SSH host (a host name, address, or `~/.ssh/config` alias), and
   optionally the user, port, and identity file.
3. Choose **Test Connection**. If Muxy isn't installed there, the app offers to
   install the same version into `~/.local/bin`.
4. Add projects with its **Add Project → Folder…** in the sidebar, which
   browses its folders.

- Muxy connects to saved paired and SSH servers in the background when it opens,
  without opening new tabs. Until a server connects, the sidebar shows its last
  known projects. A server you add or pair connects right away.
- Servers that need a password or use a [custom command](#custom-ssh-commands)
  other than plain `ssh <host>` wait for you to connect. Open one of their
  projects or choose **Connect**. Muxy keeps passwords in memory only until you
  quit. Renaming or removing a remote project waits for its server to connect.
- If a server is unreachable or its connection drops, Muxy retries with longer
  waits. It stops retrying when it needs you, for example for a password or a
  new host key.
- Right-click a server in the **Servers** popover for its actions, or hover it
  and use its pencil to edit it.
- Put servers in a **Group** from **Add Server…** or **Edit…**, or with
  **Move to Group** in their menu. The popover and **Settings → Remote Servers** list
  them by group. In `settings.toml`, it is `group = "…"`.
- **Manage Servers…** opens **Settings → Remote Servers**, which has every
  server by group:
  - Tick servers' boxes, or **Select all**, to act on several; `Shift`-click a
    box to tick a range. The bar above the list connects, disconnects,
    regroups, or forgets the ticked servers, and so does right-clicking one.
  - Each group heading connects its servers, and renames or deletes the group.
    Deleting a group keeps its servers.
- **Disconnect** hangs up without ending terminals there. It stays disconnected
  for the rest of this app run unless you use it again.
- **Forget** a server to remove it and its projects from this app. Nothing on
  the server changes.
- The status bar shows the current project's server, with connect, restart,
  and stop.

### In the sidebar

In the Projects view, the sidebar lists every server under its own heading:
**Local Server** first, then the others in the Servers popover's order. Each
heading shows how its server is doing and has the server's menu. A shown
server's projects are followed by its **Add Project** row. With only this
computer shown, there are no headings. The Tabs view has the same headings, but
only for servers with open tabs, and no **Add Project** rows.

The view button at the bottom left of the sidebar picks the view, the workspace,
the servers shown and the project order. Its **Workspaces** section lists **All
Projects**, each workspace and **Focus Current Project**. Its **Servers**
section lists only this computer, which stays shown, until there is another
server. Then it offers:

- **All Servers**, the default, shows every server.
- **Online Servers** shows servers that are connected or connecting.
- Ticking or unticking a server shows only the ticked ones. The list starts
  from the servers shown at that moment and stays open, so you can tick
  several.

The current project is always on a shown server, or there is none:

- Hiding its server, or its server going offline under **Online Servers**,
  moves to a project on a shown server, or to none.
- When a project goes away, such as after removing it, the app goes back to
  the last project and tab you were on that is still shown, or else the first
  one on a shown server.
- Opening something on a hidden server yourself, such as from
  **New Tab in Project…** or the command palette, shows that server again.
- With no project selected, ⌘T opens a Home tab on the first shown server,
  this computer first.

Hiding a server doesn't disconnect it or close its tabs. The Servers popover
still manages hidden servers, and **New Tab in Project…** still offers their
projects. The app remembers the filter after a restart, and ticking a server
that hasn't listed its projects yet connects to it. Workspaces filter the
projects under every heading, and **Focus Current Project** shows only the
current project, without headings.

From a server's menu, choose **New Tab** to open a terminal in its home folder
(creating a Home project if needed) or **Add Project…** to add another folder.

Nothing switches the app between servers. **Add Project** adds to its own
server; ⌘O and **New Tab in Project…** browse the current project's server, and
the latter also offers every server's projects and the other servers by name.

Terminals that another client, such as a phone or the terminal UI, shows on
this computer's server open here as tabs in their project, without taking
focus. Terminals other clients show on another computer's server, and those
nobody shows, such as detached ones, stay in **Existing Terminals**. Closing or
detaching one here leaves it running for the clients still showing it, and the
app doesn't open it here again. It stays in **Existing Terminals** to open it
again.

### Pair with another computer

Pairing needs no SSH setup, only Muxy on both computers, macOS or Linux, which
can reach each other on the network or through a VPN.

1. On the other computer, open **Settings → Clients**, turn on **Allow
   clients**, choose **Show Pairing Code**, then **Copy Link**.
2. Here, in the **Servers** popover or **Settings → Remote Servers**, choose
   **Pair with Link…** and paste it.

The paired computer works like any remote server, except that it can't be
restarted from here. This computer is listed in the other computer's
**Settings → Clients**, where **Revoke** disconnects it. If it was revoked or reset, paste a
new link in its **Edit…** form to pair again.

### Custom SSH commands

If a VM manager or another tool handles SSH for you, turn on **Custom command**
in **Add Server…** (or **Edit…**) and enter its command prefix, for example:

```text
swiftvm ssh my-vm
```

Muxy runs that local program directly and appends its remote command as **one
argument**. The prefix must include the target machine and any flags or `--`
separator your tool needs. Muxy uses it as written for **Connect**, **Test
Connection**, and installation.

A command with only `ssh <host>` or `/usr/bin/ssh <host>` also connects at launch.
Muxy uses non-interactive SSH options for that connection and automatic retries.
Other custom commands do not connect at launch.

- The tool must accept a remote shell command as its last argument and relay
  stdin/stdout unchanged **without allocating a TTY**. Interactive-shell-only
  tools are not supported. Add your tool's non-interactive/no-TTY flags if needed.
- Authentication and host-key verification belong to the tool. Set them up in a
  terminal first; Muxy's password and identity-file controls do not apply here.
- Single/double quotes and backslashes group arguments, so paths and VM names
  can contain spaces. Shell variables, `~`, wildcards, pipelines, redirects,
  aliases, and command substitutions are not expanded. Use an absolute program
  path if the tool is not on the desktop app's `PATH`.
- Only configure commands you trust: they run locally with your permissions on
  connection and reconnection. Do not put passwords or tokens in the command;
  it is saved in plain text in `settings.toml`.

For tools with a different argument convention, use an executable wrapper
script that accepts the last argument as the remote command and forwards it
without changing stdin/stdout. The remote computer still needs Muxy and the
same OS requirements listed above.

A custom-command entry in `settings.toml` uses `ssh_command` instead of `ssh`:

```toml
[[servers]]
id = "6f9619ff-8b86-4011-b42d-00c04fc964ff" # use a unique UUID
name = "Development VM"
ssh_command = "swiftvm ssh my-vm"
```

## Forwarding ports

Forward a port on a remote server to this computer, so `localhost:<port>` here
reaches a service listening there, such as a dev server or an API. The
connections travel over the connection Muxy already has to the server, so it
works for [paired](#pair-with-another-computer) servers too, which have no SSH.
Only desktop apps may forward, and the server only reaches its own loopback
addresses.

- Right-click a server in the **Servers** popover and choose **Forwarded
  Ports → Forward a Port…**, or use **Forward a Port…** in the status bar's
  server popover. Enter the port on the server.
- Muxy listens on both loopback addresses, `127.0.0.1` and `::1`. It uses the
  same port here when it's free on both, and another port when it isn't. The
  menu and the popover show each forward as
  `localhost:<port here> → <port there>`.
- **Open in Browser Pane** opens `http://localhost:<port here>` in a new tab.
  **Stop Forwarding** removes a forward, closes its open connections and frees
  its port here.
- Forwards belong to the server. They are saved in `settings.toml` and come
  back when the server connects after you open Muxy. When the connection drops,
  for example after you switch Wi-Fi networks, the forwards keep their ports
  here and start working again as soon as it reconnects. Connections that were
  open at the time end. **Disconnect** releases the ports until you connect
  again.
- When a connection through a forward can't reach the service, for example
  because nothing listens on that port, the popover says why.
- The server needs this version of Muxy or newer. For an older one, the popover
  asks you to update it.

In `settings.toml`, a server's forwards are a list of ports on the server:

```toml
[[servers]]
id = "6f9619ff-8b86-4011-b42d-00c04fc964ff"
name = "devbox"
ssh = "devbox"
forwards = [3000, 5173]
```

## From a shell

Put `--host` first to use another computer's server:

```bash
muxy --host devbox                 # terminal UI
muxy --host devbox project list    # any CLI command
muxy --host ssh://me@devbox:2222   # with a user and port
```

`--host` takes `user@host`, an `~/.ssh/config` alias, or
`ssh://user@host:port`. It never prompts, so use a key or an agent. Folder
arguments must be absolute paths on that computer.

## Working with remote files

- Files dropped or pasted into a remote terminal, or sent from the
  [composer](composer.md), are uploaded and their remote path is pasted.
- `Cmd`-clicking a remote file offers a read-only copy on this Mac, or its path.
- Git runs on the server. Pull request features need `gh` installed and signed
  in there.
- AI commit and pull request actions run on this Mac, so they only work when
  the project's folder also exists here.

## Updating

Muxy never updates another computer on its own. When a connected server is
older than this app, its row in the **Servers** popover and **Settings →
Servers**, and the status bar's server popover, say so. A beta app compares
only with beta servers, and a stable app only with stable ones.

- **Update Muxy…** in the server's menu installs this app's version there over
  SSH. It is offered only when Muxy there came from the
  [install script](../user-guide/getting-started.md#install-script). Update
  Homebrew, Debian and desktop app installs with the tool that installed them.
- Updating leaves the running server and its terminals alone. While its
  server is older than this app and a newer Muxy is installed there, the app
  switches the server to it as soon as no terminals are running there.
  **Restart Server…** switches now and ends them.
- The app checks what is installed there when it connects and after
  **Update Muxy…**. It notices a Muxy installed there by hand the next time it
  connects.
- Update a paired computer on that computer.

When versions can't talk at all, the app shows the command to run there. To
update by hand, run the install script there again with the new version and
`--replace`.
