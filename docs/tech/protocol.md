# Protocol

How apps and the server talk. The exact messages live in `crates/muxy-protocol`.

## Connection

- The connection is a reliable byte stream: a Unix socket on the same computer,
  SSH to `muxy stdio` on another computer, or TLS for
  [paired phones and computers](./mobile.md).
- Traffic is split into channels. Channel 0 carries control messages, and each
  attached session gets its own channel for screen updates and input.
- Every frame starts with a small header: length, protocol version, channel, and
  message kind. Messages are CBOR with numbered fields. Screen rows use postcard.

```mermaid
sequenceDiagram
    participant App
    participant Server
    App->>Server: Hello, with the versions I speak
    Server-->>App: Hello reply, with the chosen version and features
    App->>Server: Attach to a session
    Server-->>App: Screen and recent history, on a new channel
    loop While attached
        Server-->>App: Screen frame with changed rows
        App->>Server: Ack
    end
```

## Requests and replies

- Every request carries an ID and gets exactly one reply, in any order.
- A bad request, such as an unknown session or an invalid path, gets an error
  reply and the connection stays open.
- A request the server doesn't know gets an "unsupported" reply. That is how an
  older server answers a newer app.
- Malformed traffic closes the connection.
- For shared state, such as projects, sessions, and AI activity, the server
  sends a short "changed" notice and apps read the new state again.

## Projects

V2 catalogs always name a Home project. Older clients need its ID to start
sessions and run commands. If no ordinary project can fill that role, the
server supplies a placeholder. Updated clients read the home folder from the
marked project and omit it from the list only when `home_placeholder` is
true. Starting a session there or editing the placeholder makes it a real
project.

Older clients reject worktrees under a marked Home. The server keeps the
same Home ID for their sessions and lists its children as ordinary projects.
Updated clients restore each page’s `home_children` IDs and kinds under Home.
On disk, a separate placeholder keeps the catalog readable by older servers.
If the home folder moves when the catalog is full, the server keeps the old
project and sends the new folder in `home_directory` rather than exceeding
the V2 project limit.

Older servers omit `home_placeholder`. They still require their Home project
and do not allow deleting it or adding worktrees to it. They also drop the
marker when saving `catalog.json`. A copy of the placeholder in
`home-placeholder.json` lets an updated server recognize it after a downgrade.
A changed project or one with sessions stays visible.

A project icon is one emoji or `sf:<name>`. Orbit icons are stored as
`sf:orbit.<name>`, with dots in place of the name's hyphens, because builds
that predate them reject any other form: a client drops the catalog page and
disconnects, and a server sets the whole `catalog.json` aside. Those builds
treat the value as an unknown SF Symbol and show their fallback. Updated apps
draw an `sf:` value as its matching Orbit icon. With no match, macOS draws the
SF Symbol and other platforms show the project's initial.

## Worktrees

The server registers worktrees made outside Muxy and removes entries of ones
that are gone, then sends the usual "changed" notice. Servers that do this
list the `WORKTREE_SYNC` feature. On such a server:

- A desktop app reports which worktree projects have tabs in it, when it
  connects and when that changes. The report carries a permanent ID of the app,
  so the server keeps those entries while the app is closed.
- A connected desktop app that has not reported keeps every entry in place.
- Registering a worktree that is already registered returns its project
  instead of an error, so an older app that still registers and prunes on its
  own changes nothing.
- An older app sends no report. Once it is closed, the server only knows about
  its terminals, not its other tabs.

Older servers don't list the feature and never look for changes themselves.
Updated apps don't do it for them: with such a server, worktrees made or
removed outside Muxy stop appearing or disappearing until a newer server runs.
After an update, the app replaces this computer's server only once no terminals
are left, so this can last a while. A server on another computer needs its own
update.

A worktree's project record can carry a hidden mark, which clients use to leave
it out of their lists. Servers that keep it list the `HIDDEN_WORKTREES`
feature.

- A client sets or clears the mark with its own request, sent only while
  connected. It is not one of the project edits an app queues offline, because
  an older version of the app could not read such an edit in its saved state.
- Setting it on a main checkout or an ordinary project is refused, and so is
  clearing it when Git no longer has the worktree.
- Older apps ignore the mark and list the worktree. An older server that saves
  the project list drops it.

A project's folder can change after the folder moves on disk.

- A client sends `SetProjectDirectory` with its own request, only while
  connected. It is not one of the project edits an app queues offline, because
  an older version of the app could not read such an edit in its saved state.
  Servers that accept it list the `PROJECT_DIRECTORY` feature; older servers
  reply "unsupported".
- The new folder must be an existing absolute path, and the server stores its
  real path. The Home project is refused. Every folder changes in one catalog
  update, or none does. Git runs before the server's session lock is taken, and
  the change is applied only if the catalog did not change meanwhile.
- For a project with worktrees, the new folder must be a Git repository, and
  the change is refused while a worktree of that repository is still linked to
  another existing repository, which is what a copy looks like. The server runs
  `git worktree repair` there. Each worktree that sat inside the old
  folder, or beside it, follows the move if its counterpart exists in the new
  place, and the rest keep their folder.
- For a worktree, the server refuses a folder that another worktree project
  already uses or that links to another repository, runs `git worktree repair`
  on it, and refuses the change unless Git then lists it as a linked worktree
  of the same parent.
- Terminals that are already running keep their folder.

## Screen updates

- A row is a list of style runs: text, its style, and its cell widths. Apps need
  no Unicode width tables.
- Frames carry only the visible rows that changed. A resize sends the whole
  screen.
- History is never pushed. Apps page through it and search it on request.
  A page, and the history an attach starts with, also list the images
  placed on those rows, as stills, with each placement's row counted from
  the first of them. Older servers list none.
- Image pixels go out once. The desktop app asks the server to stream
  images: a screen carries the pixels of an image's frame on show the first
  time it lists that frame, and later screens list it without them. The
  server decides as each screen goes out, so an app that falls behind gets
  only the newest images, as with rows. The app acknowledges a screen once
  the images it brought can be drawn, and keeps showing the old picture until
  then, so programs that replace images quickly, such as video players, never
  flash. A screen lists each image's frames by key, with the time each one
  shows. The app reads the other frames of an animation, and any it lost,
  on request, and plays animations itself. Moving an image or playing an
  animation sends no pixels.
- Inline pixels are capped at 8 MiB a screen, so the server shrinks larger
  images for them. A desktop app on the same computer asks the server to
  share images instead: it gets images at full size, up to 128 MiB a screen,
  and each new frame's pixels sit in a shared memory region that the screen
  names. The app reads and removes the region, and the server frees it when
  the screen is acknowledged. A region the app could not read is read again
  on request, at the inline size. Older servers answer "unsupported", and
  the app falls back to streaming.
- Apps that draw no images, and older desktop builds, ask the server to leave
  pixels out and read the frames they draw on request. An app that asks for
  neither, such as an older build still, gets the pixels of the frame on show
  with every screen that changes an image. Saved screens always carry their
  pixels.

## Mouse

Mouse events name the cell under the pointer. When the program asks for
pixel reports (mode 1016), the server says so in the input modes, and the app
adds the pointer's position in device pixels from the top left of the grid.
It then reports movement within a cell too. Older servers ignore the
position, and older apps never send it, so the server falls back to the
middle of the cell.

## Flow control

Each attached session has at most one frame in flight to each app. While the
app is busy, newer output merges into a single waiting frame.

```mermaid
sequenceDiagram
    participant Server
    participant App as Slow app
    Server->>App: Frame 1
    Note over Server: Frames 2, 3, and 4 merge into one
    App-->>Server: Ack frame 1
    Server->>App: Frames 2 to 4, merged
```

Memory stays small, and a slow app jumps straight to the latest screen. Control
messages are always written first. Wire compression is planned but not built
yet.

## Versions

Two builds can talk when they share a protocol version, currently V2. Only a
breaking change bumps the version. Fields and enum values have permanent numbers
that are never reused, so a build skips fields it doesn't know and shows unknown
values neutrally.

| Change | Bumps the version? |
| --- | --- |
| Add an optional field or one with a default | No |
| Add an enum value | No |
| Add a request | No. Older servers reply "unsupported" |
| Add something the server must act on | No. Add it as a new request or feature, since older servers ignore unknown fields |
| Remove something | No. Stop using it and keep its number reserved |
| Change a type or meaning, make a field required, or change screen rows or the header | Yes |

Encoded samples of each version are kept in
`crates/muxy-protocol/tests/fixtures/v<N>` and are only ever added to. CI
checks that the current build reads every sample and that the last release
reads the current ones. Saved user data must never be lost when a format
changes.
