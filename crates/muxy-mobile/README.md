# Mobile SDK

How to build the Muxy phone apps on `muxy-mobile`, the Rust client library
with generated Swift and Kotlin bindings. This guide explains behavior. For
exact signatures, read the generated `muxy_mobile.swift` or `muxy_mobile.kt`.
The Rust source is in `crates/muxy-mobile`.

## How it works

The app embeds the SDK, which connects directly to `muxy-server` on the user's
computer over TLS 1.3. The phone reaches the computer on the same network,
through a VPN such as Tailscale, or at an address added to the pairing code.
The only service in between is the push relay at `muxy.app`, which forwards
encrypted [push notifications](#push-notifications) and never sees what they
say.

1. The computer shows a QR code holding a pairing link.
2. The app pairs with that link once and stores the returned
   `ServerCredential`.
3. From then on the app connects with the credential.

An app with its own SSH client can also reach a computer over SSH, without
pairing. See [Connecting over SSH](#connecting-over-ssh).

The server owns projects and terminal sessions, the same ones the desktop app
and the terminal client show. The SDK keeps each attached terminal's screen up
to date and acknowledges screen updates to the server. The app draws the
screen and sends input.

## Rules

- Make every call that talks to the server off the main thread. Use one
  serial queue per connection so keystrokes stay in order.
- Keep `ConnectionListener.onEvent` short. Hop to the main thread, and never
  call the server from inside it.
- Events carry ids, not data. Each one means "read this again";
  `filesChanged` also says which paths changed.
- The SDK never reconnects by itself. After `disconnected`, the connection and
  every `Terminal`, `Scrollback`, `GitRepository`, and `ProjectFiles` from it
  are finished.
- Store `ServerCredential` in the Keychain or behind an Android Keystore key.
  Never log pairing links or credentials.
- Never work around `IdentityMismatch`. The user must pair again.
- `resize` and `endSession` affect every client showing the session. Call
  `endSession` only when the user asks. See [Terminal size](#terminal-size) for
  when to call `resize`.
- Don't edit the generated bindings. Change the Rust SDK in
  `crates/muxy-mobile`, then rebuild it.
- The SDK talks to any server that shares a protocol version with it; see
  [Getting the SDK](#getting-the-sdk). Otherwise connecting fails with
  `IncompatibleVersion`. When one side is older, a request the other can't
  handle fails with `Unsupported`.
- Enum cases named `other` are values from a newer server. Show them neutrally.

## Suggested order

1. Get the SDK and link it into the app.
2. Pairing: scan or paste a link, confirm the computer, name the device.
3. Credential storage, and a list of paired computers.
4. Connecting, event handling, and reconnecting.
5. Projects and their sessions.
6. The terminal view: drawing the screen, the keyboard, accessory keys, and
   paste.
7. Scrollback, then taps and scrolling for programs that use the mouse.
8. Agent activity.
9. Push notifications, and opening the pane they name.
10. Git and files.
11. Error states for every case in [Errors](#errors).
12. If the app has an SSH client, [connecting over SSH](#connecting-over-ssh).

## Getting the SDK

Every release publishes the SDK next to the desktop app, on the
[releases page](https://github.com/muxy-app/muxy/releases):

| File | Contents |
| --- | --- |
| `muxy-mobile-<version>-ios.zip` | `MuxyMobile.xcframework`, `muxy_mobile.swift`, `LICENSE`, and `NOTICE` |
| `muxy-mobile-<version>-android.zip` | `jniLibs/`, `muxy_mobile.kt`, `LICENSE`, and `NOTICE` |
| `muxy-mobile-<version>.json` | `version`, `protocol` versions, the legacy `compatibility`, and the `sha256` of each zip |

Pin one version in the app repository, together with the SHA-256 that its JSON
lists for the zip. A small script downloads the zip, checks it, and unpacks it
for [Project setup](#project-setup):

```sh
set -euo pipefail
VERSION=2.1.0
SHA256=<the ios zip's sha256 from muxy-mobile-2.1.0.json>
ZIP=muxy-mobile-$VERSION-ios.zip
curl -fsSLO "https://github.com/muxy-app/muxy/releases/download/v$VERSION/$ZIP"
echo "$SHA256  $ZIP" | shasum -a 256 -c
unzip -oq "$ZIP" -d MuxyMobile
```

- On iOS, the zip also works as a Swift Package Manager binary target. Name
  the target `MuxyMobile` to match the XCFramework, use the zip's URL and
  SHA-256, and add `muxy_mobile.swift` to a target that depends on it.
- The phone connects to any Muxy build that shares one of its `protocol`
  versions. `muxy --build-info` prints them for the computer's build. Move the
  pin forward to use newer features; you only have to when the protocol
  version changes.

## Build the SDK

The SDK builds from the Muxy repository on a Mac with Xcode and `rustup`. The
script installs the Rust targets it needs. It builds Android libraries only
when [cargo-ndk](https://github.com/bbqsrc/cargo-ndk) and the Android NDK are
installed.

```sh
scripts/build-mobile-sdk.sh              # writes target/mobile-sdk
scripts/build-mobile-sdk.sh ~/muxy-sdk   # or another folder

# For Android too
cargo install cargo-ndk --locked --version 4.1.2
export ANDROID_NDK_HOME=~/Library/Android/sdk/ndk/<version>
scripts/build-mobile-sdk.sh

# Package a full build into the release files, as CI does
python3 scripts/package-mobile-sdk.py 2.1.0 target/mobile-sdk ~/muxy-sdk-release
```

```text
target/mobile-sdk/
├── MuxyMobile.xcframework        static library for iPhone and the Simulator
├── swift/
│   ├── muxy_mobile.swift         the Swift API
│   ├── muxy_mobileFFI.h          already inside the XCFramework
│   └── muxy_mobileFFI.modulemap  already inside the XCFramework
├── ios/                          intermediate files; ignore
└── android/                      only when cargo-ndk is installed
    ├── jniLibs/<abi>/libmuxy_mobile.so   arm64-v8a, armeabi-v7a, x86_64
    └── kotlin/uniffi/muxy_mobile/muxy_mobile.kt
```

## Project setup

### iOS

1. Add `MuxyMobile.xcframework` to the app target and set it to **Do Not
   Embed**. It is a static library.
2. Add `muxy_mobile.swift` to the app target; a local build has it in
   `swift/`. It imports the `muxy_mobileFFI` module that the XCFramework
   provides.
3. Add these Info.plist keys:

```xml
<!-- Asked the first time the app connects to a local network address -->
<key>NSLocalNetworkUsageDescription</key>
<string>Muxy connects to your computer on this network.</string>

<!-- Only if the app scans the pairing code itself -->
<key>NSCameraUsageDescription</key>
<string>Scan the pairing code that Muxy shows on your computer.</string>

<!-- Lets the Camera app open pairing links in the app -->
<key>CFBundleURLTypes</key>
<array>
  <dict>
    <key>CFBundleURLSchemes</key>
    <array><string>muxy</string></array>
  </dict>
</array>
```

If the user declines local network access, LAN addresses fail with
`Unreachable`. Addresses reached through a VPN still work. No App Transport
Security exception is needed, because the SDK doesn't use HTTP.

### Android

1. Copy `jniLibs/*` into `app/src/main/jniLibs/`; a local build has them in
   `android/jniLibs/`.
2. Copy `muxy_mobile.kt` into the Kotlin sources. Its package is
   `uniffi.muxy_mobile`.
3. Add JNA, which the bindings use to load the library:
   `implementation("net.java.dev.jna:jna:5.17.0@aar")`.
4. Add the manifest entries and R8 rules below.

```xml
<uses-permission android:name="android.permission.INTERNET" />

<activity android:name=".MainActivity" android:exported="true">
  <intent-filter>
    <action android:name="android.intent.action.VIEW" />
    <category android:name="android.intent.category.DEFAULT" />
    <category android:name="android.intent.category.BROWSABLE" />
    <data android:scheme="muxy" android:host="pair" />
  </intent-filter>
</activity>
```

```text
-dontwarn java.awt.*
-keep class com.sun.jna.* { *; }
-keepclassmembers class * extends com.sun.jna.* { public *; }
-keep class uniffi.muxy_mobile.** { *; }
```

If the target SDK enforces Android's local network permission, request it
before the first connection to a LAN address.

## API

Swift names are shown. Kotlin uses the same names without argument labels.

| Call | Returns | Talks to the server |
| --- | --- | --- |
| `parsePairingLink(link:)` | `PairingLink` | no |
| `pair(link:deviceName:)` | `ServerCredential` | yes |
| `Connection.connect(credential:listener:)` | `Connection` | yes |
| `bridgeCommand()` | `String` | no |
| `BridgeChannel(writer:)` | `BridgeChannel` | no |
| `channel.receive(bytes:)`, `receiveError(bytes:)`, `finish(exitStatus:)` | — | no |
| `Connection.connectChannel(channel:host:listener:)` | `Connection` | yes |
| `connection.serverVersion()` | `String` | no |
| `connection.serverId()` | `String` | yes |
| `connection.projects()` | `[Project]` | yes |
| `connection.sessions(projectId:)` | `[Session]` | yes |
| `connection.findSession(sessionId:)` | `Session?` | yes |
| `connection.createSession(projectId:columns:rows:)` | `Session` | yes |
| `connection.endSession(sessionId:)` | — | yes |
| `connection.setResizeMode(mode:)` | — | no |
| `connection.attach(sessionId:columns:rows:)` | `Terminal` | yes |
| `connection.activity()` | `Activity` | yes |
| `connection.acknowledgeActivity(eventIds:)` | — | yes |
| `connection.supportsPushNotifications()` | `Bool` | no |
| `connection.registerPush(platform:token:environment:)` | `PushRegistration` | yes |
| `connection.unregisterPush()` | — | yes |
| `connection.git(projectId:)` | `GitRepository` | no |
| `connection.files(projectId:)` | `ProjectFiles` | no |
| `connection.disconnect()` | — | no |
| `terminal.sessionId()` | `UInt64` | no |
| `terminal.screen()` | `Screen` | no |
| `terminal.sendInput(bytes:)` | — | yes |
| `terminal.sendKey(key:modifiers:)` | — | yes |
| `terminal.paste(text:)` | — | yes |
| `terminal.upload(name:bytes:)` | `String` | yes |
| `terminal.pastePaths(paths:)` | — | yes |
| `terminal.click(button:row:column:modifiers:)` | — | yes |
| `terminal.scroll(direction:row:column:)` | — | yes |
| `terminal.resize(columns:rows:)` | — | yes |
| `terminal.scrollback(maxRows:)` | `Scrollback` | yes |
| `terminal.detach()` | — | yes |
| `scrollback.lines()` | `[Line]` | no |
| `scrollback.historyRows()` | `UInt64` | no |
| `scrollback.loadOlder(maxRows:)` | `[Line]` | yes |

Calls that don't talk to the server read local state and are fine on the main
thread, except `BridgeChannel.receive`, which can block. Every call that talks
to the server can throw.

| Type | Fields or cases |
| --- | --- |
| `ServerCredential` | `serverId`, `serverName`, `hosts`, `port`, `fingerprint` (32 bytes), `deviceId`, `token` (32 bytes) |
| `PairingLink` | `hosts`, `port` |
| `Project` | `id`, `name`, `directory`, `color`, `icon?`, `logo?`, `parentId?`, `isWorktree`, `isHidden` |
| `Session` | `id`, `projectId`, `directory`, `status`, `owner?`, `attached`, `title` |
| `SessionStatus` | `starting`, `live`, `ended`, `unavailable` |
| `ClientKind` | `desktop`, `tui`, `cli`, `mobile`, `other` |
| `ResizeMode` | `auto`, `manual`, `never` |
| `Screen` | `columns`, `rows`, `lines`, `cursor`, `title`, `directory`, `historyRows`, `applicationCursorKeys`, `bracketedPaste`, `mouseTracking`, `alternateScroll` |
| `Line` | `spans` |
| `Span` | `text`, `width` (terminal cells), `style` |
| `Style` | `foreground`, `background`, `bold`, `italic`, `faint`, `underline`, `underlineColor`, `strikethrough`, `overline`, `inverse`, `invisible` |
| `TerminalColor` | `default`, `indexed(index)`, `rgb(red, green, blue)` |
| `Underline` | `none`, `single`, `double`, `curly`, `dotted`, `dashed` |
| `Cursor` | `row`, `column`, `visible`, `shape` |
| `CursorShape` | `block`, `bar`, `underline`, `hollow` |
| `Key` | `character(text)`, `enter`, `tab`, `backTab`, `escape`, `backspace`, `insert`, `delete`, `up`, `down`, `left`, `right`, `home`, `end`, `pageUp`, `pageDown`, `function(number)` |
| `Modifiers` | `shift`, `alt`, `control` |
| `MouseButton` | `left`, `middle`, `right` |
| `ScrollDirection` | `up`, `down` |
| `Activity` | `agents`, `events` |
| `Agent` | `sessionId`, `projectId`, `provider`, `state` |
| `AgentState` | `unknown`, `idle`, `working`, `blocked` |
| `ActivityEvent` | `id`, `sessionId`, `projectId`, `provider`, `timestamp` (Unix seconds), `kind` |
| `ActivityKind` | `attention`, `completed` |
| `PushPlatform` | `apns`, `fcm` |
| `PushEnvironment` | `sandbox`, `production` |
| `PushRegistration` | `status`, `key?` (32 bytes) |
| `PushStatus` | `active`, `pending`, `refused`, `disabled`, `other` |
| `GitRepository`, `ProjectFiles`, and what they return | see [Git and files](#git-and-files) |
| `ConnectionEvent` | see [Events](#events) |
| `ChannelWriter` | a protocol the app implements: `write(bytes:)` and `close()`; see [Connecting over SSH](#connecting-over-ssh) |
| `MobileError` | see [Errors](#errors) |

Kotlin differences:

- `UInt16`, `UInt64`, and `UInt8` are `UShort`, `ULong`, and `UByte`. `Data`
  is `ByteArray`.
- Enums whose cases carry no data are enum classes with upper-case
  constants, such as `SessionStatus.LIVE`.
- Enums with data are sealed classes, such as `Key.Character("c")`,
  `ConnectionEvent.ScreenChanged(sessionId)`, and `TerminalColor.Rgb(...)`.
  Their cases without data are objects, such as `Key.Enter` and
  `TerminalColor.Default`.
- `MobileError` is `MobileException`, with one subclass per case.
- Records are data classes without default values, so pass every field.
- `Connection`, `BridgeChannel`, `Terminal`, `Scrollback`, `GitRepository`,
  and `ProjectFiles` are `AutoCloseable`. Close them when you're done, or
  they're freed when garbage-collected. In Swift they're freed with their last
  reference. Releasing a `Connection` disconnects it.

## Threads

A serial queue per connection keeps calls in order and off the main thread.

```swift
/// Runs blocking SDK calls one at a time, off the main thread.
enum SDK {
    private static let queue = DispatchQueue(label: "app.muxy.sdk")

    static func run<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            queue.async { continuation.resume(with: Result { try work() }) }
        }
    }
}

let projects = try await SDK.run { try connection.projects() }
```

```kotlin
// Runs blocking SDK calls one at a time, off the main thread.
val sdk = Executors.newSingleThreadExecutor().asCoroutineDispatcher()

val projects = withContext(sdk) { connection.projects() }
```

## Pairing

In the desktop app, the user opens **Settings → Devices**, turns on **Allow other
devices** under **This Computer**, and clicks **Show Pairing Code**. On a computer without the desktop
app, `muxy mobile pair` prints the code in the terminal. Either way, the QR
code holds a link:

```text
muxy://pair?v=1&h=192.168.1.20&h=100.101.7.12&h=studio.local&p=7419&f=<64 hex>&s=<32 hex>
```

- `h`: up to 8 addresses, tried in order. The computer lists its own. For a
  computer that phones reach by another name, such as a cloud server's public
  name, `muxy mobile pair --address box.example.com` lists that name first.
- `p`: the TCP port, 7419 by default.
- `f`: the SHA-256 of the server's certificate. The SDK accepts only that
  certificate.
- `s`: a one-time secret. It works once, expires after 5 minutes, and a newer
  code replaces it.

Get the link from an in-app scanner (VisionKit's `DataScannerViewController`,
or Google's code scanner or ML Kit) or from the `muxy://pair` deep link.
Support pasting a link too; it helps in simulators.

```swift
let target = try parsePairingLink(link: link)   // no network; throws InvalidLink
// Ask the user to confirm, showing target.hosts.first and target.port.
let credential = try await SDK.run { try pair(link: link, deviceName: name) }
try credentialStore.save(credential)
```

```kotlin
val target = parsePairingLink(link)             // no network; throws InvalidLink
// Ask the user to confirm, showing target.hosts.first() and target.port.
val credential = withContext(sdk) { pair(link, deviceName) }
credentialStore.save(credential)
```

- The device name is listed under **Paired with this computer** in the
  computer's Settings → Devices, so let the user edit it. On iOS 16 and later,
  `UIDevice.current.name` returns only the model name. On Android, read `Settings.Global.DEVICE_NAME` and fall back
  to `Build.MODEL`. The SDK removes control characters and trims the name to
  64 bytes. An empty name becomes "Phone".
- While pairing, `Unauthorized` means the code expired, was used, or was
  replaced. Ask the user to show a new code.
- Pairing again adds another device on the server. The old entry stays until
  the user revokes it.
- Pair each computer separately, and keep one credential per `serverId`.

## Credentials

`ServerCredential` holds everything needed to reconnect, including a token
that grants shell access to the computer. Keep every field.

- `serverId` is stable; use it as the storage key.
- `serverName` is the computer's name, for display.
- `deviceId` is this phone's id, as `muxy mobile` lists it.
- The addresses don't update. If the computer's address changes and no other
  address works, the user must pair again.

The bindings don't make the record serializable, so mirror it:

```swift
struct StoredCredential: Codable {
    var serverId: String
    var serverName: String
    var hosts: [String]
    var port: UInt16
    var fingerprint: Data
    var deviceId: String
    var token: Data

    init(_ credential: ServerCredential) {
        serverId = credential.serverId
        serverName = credential.serverName
        hosts = credential.hosts
        port = credential.port
        fingerprint = credential.fingerprint
        deviceId = credential.deviceId
        token = credential.token
    }

    var credential: ServerCredential {
        ServerCredential(serverId: serverId, serverName: serverName, hosts: hosts, port: port,
                         fingerprint: fingerprint, deviceId: deviceId, token: token)
    }
}
```

```kotlin
fun ServerCredential.toJson(): String = JSONObject()
    .put("serverId", serverId)
    .put("serverName", serverName)
    .put("hosts", JSONArray(hosts))
    .put("port", port.toInt())
    .put("fingerprint", Base64.encodeToString(fingerprint, Base64.NO_WRAP))
    .put("deviceId", deviceId)
    .put("token", Base64.encodeToString(token, Base64.NO_WRAP))
    .toString()

fun credentialFromJson(text: String): ServerCredential {
    val json = JSONObject(text)
    val hosts = json.getJSONArray("hosts")
    return ServerCredential(
        serverId = json.getString("serverId"),
        serverName = json.getString("serverName"),
        hosts = List(hosts.length()) { hosts.getString(it) },
        port = json.getInt("port").toUShort(),
        fingerprint = Base64.decode(json.getString("fingerprint"), Base64.NO_WRAP),
        deviceId = json.getString("deviceId"),
        token = Base64.decode(json.getString("token"), Base64.NO_WRAP),
    )
}
```

On iOS, store the JSON as a generic-password Keychain item with
`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`. On Android, encrypt it with
an Android Keystore key and exclude it from backups.

## Connecting

`Connection.connect` tries each address in order, and for a name, each IP
address it resolves to. An attempt gets up to 4 seconds to connect and another
4 for the TLS handshake, plus any name lookup. It checks the certificate against
the pinned fingerprint, then signs in with the token. Keep one connection per
computer, and keep a strong reference to it.

```swift
final class ConnectionEvents: ConnectionListener {
    private let handler: @Sendable (ConnectionEvent) -> Void

    init(_ handler: @escaping @Sendable (ConnectionEvent) -> Void) {
        self.handler = handler
    }

    func onEvent(event: ConnectionEvent) {
        handler(event)   // on an SDK thread
    }
}

let events = ConnectionEvents { [weak model] event in
    Task { @MainActor in model?.handle(event) }
}
let connection = try await SDK.run {
    try Connection.connect(credential: credential, listener: events)
}
```

```kotlin
class ConnectionEvents(
    private val handler: (ConnectionEvent) -> Unit,
) : ConnectionListener {
    override fun onEvent(event: ConnectionEvent) = handler(event)   // on an SDK thread
}

val events = ConnectionEvents { event ->
    scope.launch(Dispatchers.Main) { model.handle(event) }
}
val connection = withContext(sdk) { Connection.connect(credential, events) }
```

### Events

| Event | What happened | What to do |
| --- | --- | --- |
| `screenChanged(sessionId)` | New output or cursor movement | Redraw from `screen()` on the next frame |
| `metadataChanged(sessionId)` | Title, folder, history size, or mouse modes changed | Read `screen()` again |
| `sessionEnded(sessionId)` | The session ended, from any client | Show it as ended and drop its `Terminal` |
| `catalogChanged` | Projects were added, changed, or removed | Read `projects()` again |
| `sessionsChanged` | Sessions started or ended, or clients attached or detached | Read the visible session lists again |
| `activityChanged` | Agent states or notifications changed | Read `activity()` again |
| `gitChanged(projectId)` | The watched project's repository changed | Run the Git actions you show again |
| `filesChanged(projectId, paths)` | Files changed in a watched project | Read `paths` and their folders again, or everything when `paths` is empty |
| `serverRestarting` | The server is restarting, usually for an update | Show "Reconnecting…" and connect again shortly |
| `disconnected` | The connection closed. This is always the last event | Drop the connection and its terminals, then reconnect when it makes sense |

## Connecting over SSH

An app with its own SSH client can reach any computer the user can log in to,
with no pairing and no open port. Muxy must be installed there. The bridge,
`muxy stdio`, starts the computer's server when needed.

1. Log in with your SSH client. Host keys, keys, passwords, and agents belong
   to your SSH layer; the SDK never sees them.
2. Open an exec channel that runs `bridgeCommand()`.
3. Create a `BridgeChannel` with a `ChannelWriter` that writes to the
   channel's stdin and closes the channel.
4. Pass on what the channel receives: stdout to `receive`, stderr to
   `receiveError`, and its end to `finish(exitStatus:)`.
5. Call `Connection.connectChannel`. `host` names the computer in errors,
   such as `dev@box`.

The connection then works like a paired one, with the same calls and events.
`serverId()` returns the id that pairing with the same computer returns, so
the app can tell that two entries are one server.

```swift
/// Writes what the SDK sends to the SSH channel's stdin.
final class ExecWriter: ChannelWriter, @unchecked Sendable {
    private let exec: ExecChannel   // your SSH library's exec channel

    init(_ exec: ExecChannel) { self.exec = exec }

    func write(bytes: Data) throws { try exec.writeAndWait(bytes) }   // throw once it's closed
    func close() throws { exec.close() }
}

let exec = try await ssh.openExec(command: bridgeCommand())
let channel = try BridgeChannel(writer: ExecWriter(exec))
let output = DispatchQueue(label: "app.muxy.ssh-output")   // one queue keeps the bytes in order
exec.onStdout { data in output.async { channel.receive(bytes: data) } }
exec.onStderr { data in output.async { channel.receiveError(bytes: data) } }
exec.onClose { status in output.async { channel.finish(exitStatus: status) } }   // nil if unknown
let connection = try await SDK.run {
    try Connection.connectChannel(channel: channel, host: "dev@box", listener: events)
}
```

```kotlin
// Writes what the SDK sends to the SSH channel's stdin (sshj).
class ExecWriter(private val command: Session.Command) : ChannelWriter {
    override fun write(bytes: ByteArray) {
        command.outputStream.write(bytes)
        command.outputStream.flush()
    }

    override fun close() = command.close()
}

fun InputStream.forEachChunk(deliver: (ByteArray) -> Unit) {
    val buffer = ByteArray(64 * 1024)
    while (true) {
        val read = read(buffer)
        if (read < 0) return
        deliver(buffer.copyOf(read))
    }
}

val command = ssh.startSession().exec(bridgeCommand())
val channel = BridgeChannel(ExecWriter(command))
val errors = thread { command.errorStream.forEachChunk(channel::receiveError) }
thread {
    command.inputStream.forEachChunk(channel::receive)
    errors.join()
    command.join()
    channel.finish(command.exitStatus)
}
val connection = withContext(sdk) { Connection.connectChannel(channel, "dev@box", events) }
```

- `receive` blocks while the SDK catches up. Call it in order from one
  background thread or serial queue, never from the main thread or the SSH
  library's event loop, and connect from another thread. `receiveError` may
  come from any thread.
- Call `finish` once the channel has closed, after the last `receive` and
  `receiveError`. To give up before connecting, call `finish` directly rather
  than through that queue; it releases a waiting `receive`.
- The SDK calls `write` and `close` from its own thread. `write` may block
  until the channel takes the bytes. `close` comes once, when the connection
  ends or fails to start.
- A `BridgeChannel` carries one connection. Open a new exec channel and
  `BridgeChannel` for each attempt.
- Login, host-key, and network failures happen in your SSH layer, before the
  channel exists. If the bridge can't start, `connectChannel` throws
  `Unreachable(reason)`, where `reason` says why, such as "Muxy isn't
  installed on dev@box (looked on PATH and in ~/.local/bin)." Show it.
- Reconnect as for a paired connection; see [Reconnecting](#reconnecting).

## Projects and sessions

A project is a folder on the computer. A session is a terminal running in it.

- `Project.color` is `#rrggbb`. `icon` is an emoji or an SF Symbol name with
  an `sf:` prefix; on Android, map the symbols you support and ignore the
  rest. `sf:orbit.<name>` names an
  [Orbit icon](https://saeedvaziry.github.io/orbit-icons/), with dots in place
  of its hyphens: `sf:orbit.layout.split.2x2` is `layout-split-2x2`. Draw it
  from the Orbit SVGs, or fall back as for an unknown symbol. `logo` is square
  PNG data; prefer it over `icon`.
- Worktrees have `isWorktree` set, and `parentId` names the project they
  belong to.
- `projects()` includes hidden worktrees, with `isHidden` set. Leave them out
  of your lists, except the one that is open. Their terminals keep running, and
  their agents still show up in `activity()`. See
  [Git and files](#git-and-files) to hide and unhide one.
- `sessions(projectId:)` includes ended sessions whose output the server
  keeps. Attach only to `live` ones.
- `Session.owner` is the kind of client that attached first, if any.
  `attached` tells whether this phone is attached.
- `createSession` starts a shell in the project's folder but doesn't attach
  to it. Call `attach` next.
- `endSession` ends the session for everyone, and its pane closes on the
  desktop too. Ask the user first.

## Terminals

`attach(sessionId:columns:rows:)` returns a `Terminal`, and `screen()` returns
its current contents. Always lay out `screen.columns` by `screen.rows` cells,
and let the user zoom or scroll sideways when that is wider than the phone.
[Terminal size](#terminal-size) says when attaching changes the size.

`screenChanged` can arrive many times a second. Set a flag, then read
`screen()` and draw once per display frame, using `CADisplayLink` on iOS or
`Choreographer` on Android.

Drawing:

- `lines` run top to bottom and `spans` run left to right. Advance by
  `span.width`, which counts terminal cells, not characters. Wide characters
  such as CJK and most emoji take two cells.
- A line can end before the last column. The rest of the row is blank, in the
  default background.
- `default` means the theme's foreground or background. `indexed` 0–15 are the
  theme's ANSI colors, and 16–255 follow the standard xterm palette. `rgb` is
  exact. The app owns the theme.
- `inverse` swaps foreground and background. `invisible` draws only the
  background. `faint` dims the text.
- `cursor` has a row, a column, a `visible` flag, and a shape.
- `title` is the title the program set. `directory` is the shell's current
  folder.

```swift
for (row, line) in screen.lines.enumerated() {
    var column = 0
    for span in line.spans {
        var foreground = color(span.style.foreground, fallback: theme.foreground)
        var background = color(span.style.background, fallback: theme.background)
        if span.style.inverse { swap(&foreground, &background) }
        fill(row: row, column: column, cells: Int(span.width), background)
        if !span.style.invisible {
            draw(span.text, row: row, column: column, foreground, span.style)
        }
        column += Int(span.width)
    }
}
```

```kotlin
screen.lines.forEachIndexed { row, line ->
    var column = 0
    for (span in line.spans) {
        var foreground = color(span.style.foreground, theme.foreground)
        var background = color(span.style.background, theme.background)
        if (span.style.inverse) foreground = background.also { background = foreground }
        fill(row, column, span.width.toInt(), background)
        if (!span.style.invisible) draw(span.text, row, column, foreground, span.style)
        column += span.width.toInt()
    }
}
```

After `sessionEnded`, `screen()` still returns the last contents. Input is
dropped without an error, so disable it. `detach()` stops updates to this phone
and never ends the session.

## Input

Input goes to the session itself, so every client showing it sees the result.

| The user | Call |
| --- | --- |
| Types text | `sendInput(bytes:)` with UTF-8 |
| Presses Return, Tab, Esc, or Backspace | `sendKey` with `enter`, `tab`, `escape`, or `backspace` |
| Uses the arrow keys, Home, End, Page Up, or Page Down | `sendKey` with `up`, `down`, `left`, `right`, `home`, `end`, `pageUp`, or `pageDown` |
| Uses Insert, Delete, Shift-Tab, or F1–F12 | `sendKey` with `insert`, `delete`, `backTab`, or `function(number)` |
| Holds Ctrl or Alt on the accessory bar | `sendKey(key: .character(text:), modifiers:)`. With Control, only the first character counts |
| Pastes | `paste(text:)` |
| Pastes an image or file | `upload(name:bytes:)`, then `pastePaths(paths:)` with the returned paths |

```swift
try await SDK.run { try terminal.sendInput(bytes: Data("git status".utf8)) }
try await SDK.run { try terminal.sendKey(key: .enter, modifiers: Modifiers(shift: false, alt: false, control: false)) }
try await SDK.run { try terminal.sendKey(key: .character(text: "c"), modifiers: Modifiers(shift: false, alt: false, control: true)) }
```

```kotlin
val none = Modifiers(shift = false, alt = false, control = false)
withContext(sdk) {
    terminal.sendInput("git status".toByteArray())
    terminal.sendKey(Key.Enter, none)
    terminal.sendKey(Key.Character("c"), none.copy(control = true))   // Ctrl-C
}
```

- `sendKey` encodes keys the way the running program expects, including its
  cursor-key mode. Enter sends a carriage return, and Backspace sends DEL.
- `paste` turns line breaks into Return and removes escape characters. It marks
  the text as a paste when the program asks for that; otherwise pasted line
  breaks run as typed.
- One call carries at most 1 MiB.
- Programs on the computer can't read the phone's clipboard, so send a pasted
  image with `upload` and paste its path, as the desktop does for other
  computers. AI tools such as Claude Code and Codex attach a pasted image path.
  The file lives in a private temporary folder on the computer, never in the
  project. Servers from before uploads fail with `Unsupported`.
- `pastePaths` quotes absolute paths for a shell, separates them with spaces,
  and sends them together, marked as a paste when the program asks for that. A
  path that isn't absolute fails with `Server`.
## Terminal size

A session has one size, shared by every client showing it. Let the user choose
how the phone treats it, save the choice, and pass it to `setResizeMode` after
connecting. It applies to attached terminals and later ones, and starts as
`auto`.

| Mode | `attach` | `resize` | After another client resizes | What the app does |
| --- | --- | --- | --- | --- |
| `auto` | Takes the phone's size if no other client shows the session | Resizes | Typing, tapping, or scrolling takes back a size the phone set | Calls `resize` to fit the screen |
| `manual` | Keeps the size | Resizes | Keeps that size | Calls `resize` only from an action such as "Fit to phone" |
| `never` | Keeps the size | Does nothing | Keeps that size | Hides the action |

- `resize(columns:rows:)` resizes the session for every client, and the
  desktop's pane reflows to match.
- `createSession(columns:rows:)` starts a new session at that size in every
  mode.
- In `auto`, whoever works in the session last gets their size. When the user
  focuses the desktop's pane, or types, clicks, scrolls, or moves the pointer
  over it, the desktop takes back its size. After that, `sendInput`, `sendKey`,
  `paste`, `pastePaths`, `click`, and `scroll` first resize the session back to
  the phone's size, but only if the phone had set it, through `resize` or an
  `attach` that took the phone's size. A session the phone has always shown at
  the desktop's size keeps it. A `click` or `scroll` that takes the size back
  isn't sent, since it was aimed at the desktop's layout; read `screen()` again
  and the next tap lands where the user sees it.

## Scrollback

`screen()` shows only the visible rows. When the user scrolls up and
`screen.historyRows` is above zero, take a `Scrollback`: a fixed copy of the
newest history rows followed by the screen. New output keeps updating the live
screen but never moves the copy.

```swift
let scrollback = try await SDK.run { try terminal.scrollback(maxRows: 200) }
var lines = scrollback.lines()                       // oldest first

let older = try await SDK.run { try scrollback.loadOlder(maxRows: 500) }
lines.insert(contentsOf: older, at: 0)               // empty when nothing older remains
```

```kotlin
val scrollback = withContext(sdk) { terminal.scrollback(200u) }
val lines = scrollback.lines().toMutableList()       // oldest first

val older = withContext(sdk) { scrollback.loadOlder(500u) }
lines.addAll(0, older)                               // empty when nothing older remains
```

- `maxRows` is clamped to 1–500, and a page can hold fewer rows than
  requested.
  Keep the user's place by moving the scroll offset down by the number of rows
  added.
- `loadOlder` also returns nothing once the history is cleared or rewrapped on
  the computer. Take a new scrollback to see it again.
- When the user returns to the bottom, drop the scrollback and show the live
  screen.

## Taps and scrolling

Full-screen programs such as editors, pagers, and `htop` can take mouse input.
`screen()` says when one does. Route gestures the way the desktop does:

| The user | When | Call |
| --- | --- | --- |
| Scrolls | `mouseTracking` or `alternateScroll` is on | `scroll(direction:row:column:)` |
| Scrolls | Both are off | Scroll a [Scrollback](#scrollback) |
| Taps | `mouseTracking` is on | `click(button:row:column:modifiers:)` with `left` |
| Taps | `mouseTracking` is off | Handle the tap in the app |

```swift
let none = Modifiers(shift: false, alt: false, control: false)
try await SDK.run { try terminal.click(button: .left, row: 3, column: 10, modifiers: none) }
try await SDK.run { try terminal.scroll(direction: .up, row: 3, column: 10) }
```

```kotlin
val none = Modifiers(shift = false, alt = false, control = false)
withContext(sdk) {
    terminal.click(MouseButton.LEFT, 3u, 10u, none)
    terminal.scroll(ScrollDirection.UP, 3u, 10u)
}
```

- `mouseTracking` means the program reads the mouse. Otherwise,
  `alternateScroll` means it reads scrolling as arrow keys, as pagers such as
  `less` do.
- `row` and `column` are the cell under the finger, counted from 0 at the top
  left, like `cursor`.
- Each `scroll` is one mouse-wheel step, which most programs treat as about
  three lines. The desktop sends one step per row scrolled. `up` moves toward
  earlier output, as dragging down does.
- `click` sends a press and then a release. Use `right` or `middle` for other
  gestures, such as a long press.
- When either mode turns on while the user is in a scrollback, drop it and
  show the live screen.

## Agent activity

Muxy tracks AI coding agents running in sessions. `activity()` returns each
agent's state and recent notifications.

- `Agent.provider` is a display name such as "Claude Code" or "Codex".
  `blocked` means the agent is waiting for the user.
- An `attention` event means an agent needs the user. A `completed` event
  means it finished.
- `acknowledgeActivity(eventIds:)` marks events as seen on every client,
  including the desktop.
- While the app is away, the server tells the phone about `attention` and
  `completed` events with [push notifications](#push-notifications).

## Push notifications

A paired server tells the phone when an agent needs attention or finishes,
about 20 seconds after it happens, unless someone acknowledged the event by
then or the phone is connected to that server. Notifications go through the
relay at `muxy.app`, which holds the Apple and Google credentials. The relay
is blind: the content is end-to-end encrypted between the server and the
phone, and the phone never talks to `muxy.app`.

- Each server the phone is paired with has its own registration and its own
  32-byte key.
- Only paired connections can register. Over SSH,
  `supportsPushNotifications()` is `false` and `registerPush` fails with
  `Server`.
- Notifications are off on a server until its user turns them on, with
  `muxy mobile push on` or the desktop's **Push notifications** setting, and
  they can turn them off again with `muxy mobile push off`. While they're off,
  `registerPush` answers `disabled`: tell the user to turn them on on the
  computer. A phone that registered while they were on keeps its token and
  key on the server for 90 days after they're turned off, and turning them
  back on in that time resumes it with the same key, without reconnecting.
- The computer can also reset one phone with `muxy mobile push reset`. It
  forgets that phone's key, and the next `registerPush` returns a new one.
- The contract the server, the relay, and the apps share is
  [docs/push-notifications.md](https://github.com/muxy-app/muxy.app/blob/main/docs/push-notifications.md)
  in the `muxy.app` repository.

### Registering

Call `registerPush` on every connect while notifications are on in the app,
and again whenever the OS gives a new token. A `disabled` reply to a phone that
never registered leaves nothing on the server, so offer a retry: the first call
after the computer turns notifications on returns a key with `active`,
`pending`, or `refused`. A phone that registered before the computer turned
them off keeps its registration and key for 90 days. Skip it when
`supportsPushNotifications()` is `false`. It can take up to 20 seconds,
because the server checks the token with the relay first, so call it on the
connection's queue after everything the user is waiting for.

| Argument | iOS | Android |
| --- | --- | --- |
| `platform` | `apns` | `fcm` |
| `token` | The device token bytes as lowercase hex | The FCM registration token |
| `environment` | `sandbox` for Debug builds, `production` for TestFlight and App Store builds | `nil` |

| `status` | Meaning | What to do |
| --- | --- | --- |
| `active` | The relay accepted the token | Keep `key` |
| `pending` | The server couldn't reach the relay yet and keeps trying | Keep `key`; it already works |
| `refused` | Apple or Google rejected the token | Keep `key`, get a fresh token, and check the APNs environment |
| `disabled` | Notifications are off on this server | Tell the user to turn them on on the computer. Keep any stored key: it works again if the server turns them back on. There is no key in the reply |
| `other` | A newer server's status | Keep `key` if there is one |

- Store `key` with the server's credential, replacing the one kept before. It
  stays the same while the server keeps the registration, including while
  notifications are paused, so notifications already on their way still
  decrypt. Replace it only when a reply carries a key.
- A reply with a new key means the registration was recreated: after
  `unregisterPush`, a reset on the computer, or 90 days of being paused.
  Notifications sent with the old key show the fallback text.
- On iOS the Notification Service Extension needs the keys too: keep them in a
  keychain access group shared with the extension. On Android, keep them in the
  Keystore-encrypted store the credentials use.
- When the user turns notifications off for a server, call `unregisterPush()`
  and delete its key. The server deletes the relay registration and forgets the
  key. Revoking the phone on the computer does the same.

```swift
if connection.supportsPushNotifications(), let token = pushToken {
    let registration = try await SDK.run {
        try connection.registerPush(platform: .apns, token: token, environment: isDebug ? .sandbox : .production)
    }
    if let key = registration.key { pushKeys.store(key, for: credential.serverId) }
}
```

```kotlin
if (connection.supportsPushNotifications()) {
    val registration = withContext(sdk) { connection.registerPush(PushPlatform.FCM, token, null) }
    registration.key?.let { pushKeys.store(credential.serverId, it) }
}
```

### What arrives

The relay sends a visible notification with fallback text, "Muxy" and "An
agent needs your attention" or "An agent finished working", plus the
encrypted `payload`:

- **iOS:** an alert with `mutable-content`, and
  `muxy: {v: 1, kind, payload}` in `userInfo`. Ignore silent pushes with no
  `muxy` key; they are the relay checking the token.
- **Android:** a data-only message whose `data` has `muxy_v`, `kind`,
  `payload`, `title`, `body`, and, when set, `collapse_id` and `thread_id`.
  Post it with `collapse_id` as its tag and group it by `thread_id`.

### Decrypting

The SDK doesn't decrypt. The Notification Service Extension and the
`FirebaseMessagingService` do it natively, with CryptoKit `AES.GCM` or
`javax.crypto` `AES/GCM/NoPadding`.

```
bytes      = base64url_decode(payload)          no padding
header     = bytes[0..9]                        0x01 ‖ key_id
key_id     = bytes[1..9]                        first 8 bytes of SHA-256("muxy-push-key-id" ‖ key)
nonce      = bytes[9..21]
ciphertext = bytes[21..len-16]
tag        = bytes[len-16..]
aad        = header ‖ UTF-8(server_id)          server_id is the credential's serverId
plaintext  = AES-256-GCM open(key, nonce, ciphertext, tag, aad)
```

1. If the first byte isn't `1`, show the fallback text.
2. Find the key whose `key_id` matches, among the keys of every paired
   server. Decrypt with that server's `serverId`, exactly as the credential
   holds it.
3. Read the plaintext as JSON. If `v` isn't `1`, or `server_id` isn't that
   server's `serverId`, show the fallback text.
4. Show `title` and `body`. Ignore fields you don't know.

Show decrypted text only when decryption and authentication succeed with a
key the phone holds. Otherwise show the fallback text, never the raw payload.

| Field | Type | Notes |
| --- | --- | --- |
| `v` | number | `1` |
| `server_id` | string | The server's `serverId` |
| `project_id` | string | The session's project when the notification was sent; a hint only |
| `session_id` | number (u64) | The terminal session to open |
| `event_id` | number (u64) | The activity event to acknowledge |
| `kind` | string | `attention` or `completed` |
| `title` | string | `"{provider} · {project name}"`, up to 120 characters |
| `body` | string | `Needs your attention` or `Finished working`, up to 240 characters |
| `ts` | number | Unix seconds when the event happened |

Test vectors, which the server's tests check byte for byte:

| Input | Value |
| --- | --- |
| `key` (hex) | `000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f` |
| `nonce` (hex) | `202122232425262728292a2b` |
| `server_id` | `6b0c7e2a9f1d4c3b8a7e6d5c4b3a2910` |
| `key_id` (hex) | `627df844ff14f4ed` |
| `collapse_id` for `session_id` 42 | `usZ3J1QStv6L6omf` |
| `thread_id` for `project_id` `0f3a5c7e9b1d2f4a6c8e0b2d4f6a8c1e` | `aJnt975IClwhFwRP` |

The plaintext, 249 bytes:

```json
{"v":1,"server_id":"6b0c7e2a9f1d4c3b8a7e6d5c4b3a2910","project_id":"0f3a5c7e9b1d2f4a6c8e0b2d4f6a8c1e","session_id":42,"event_id":1731067200000123,"kind":"attention","title":"Claude Code · muxy-website","body":"Needs your attention","ts":1731067200}
```

The `payload`:

```
AWJ9-ET_FPTtICEiIyQlJicoKSorqRjQUlapNixpGTC4pGqrkLRr1r6x4lONW5Nec3Dsb21B7dZmtkQCvyKZW_Fsayyp0BPdvrgQDxG8DRV4L8ZVtLwE9ymm8db3vgneQoI_CAXn8QdlgZi-e_8t8E4ueqi9OjcfM-povICs79duzJiSehSztXaj8o1oJpdpe6ru5goG1UqtCt41hle_klo-Dy2U5OYJXrr2vqgKKtxb_ra_ubCaUg3w0QPlldusnpwIWMfKxtjhaYCgWQ7gLBPGV6bSmo4Bcxb1rSswP5mcjbzPte8f11CjunfsIcZmKTV0KnlIcQD_9AAR3n9Gr-LLzKEm-U6CvwQ4NQPD2UDfWA59eAGjg59TxG-3fQ
```

The same payload with the server id `other` must fail to authenticate.

```swift
func open(_ payload: String, key: SymmetricKey, serverId: String) throws -> Data {
    let bytes = try base64URLDecoded(payload)
    guard bytes.count > 37, bytes.first == 1 else { throw PushError.unreadable }
    let header = bytes.prefix(9)
    let box = try AES.GCM.SealedBox(
        nonce: AES.GCM.Nonce(data: bytes[9..<21]),
        ciphertext: bytes[21..<(bytes.count - 16)],
        tag: bytes.suffix(16))
    return try AES.GCM.open(box, using: key, authenticating: header + Data(serverId.utf8))
}
```

```kotlin
fun open(payload: String, key: ByteArray, serverId: String): ByteArray {
    val bytes = Base64.decode(payload, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
    require(bytes.size > 37 && bytes[0] == 1.toByte())
    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    cipher.init(Cipher.DECRYPT_MODE, SecretKeySpec(key, "AES"), GCMParameterSpec(128, bytes, 9, 12))
    cipher.updateAAD(bytes.copyOfRange(0, 9) + serverId.toByteArray(Charsets.UTF_8))
    return cipher.doFinal(bytes, 21, bytes.size - 21)
}
```

### Opening the pane on tap

A tap opens the terminal pane the event came from, whether the app was
closed, in the background, or in the foreground. Decrypt the payload again
when the user taps, and hold the target, `server_id`, `session_id`,
`project_id`, and `event_id`, until navigation is ready. If it can't be
decrypted, or `server_id` isn't a paired server, open the home screen.

1. Push that server's project screen with its loading state, and connect.
2. `findSession(sessionId:)` finds the session by id and returns it with the
   project it belongs to now. `session_id` decides; `project_id` is only a
   hint, because sessions can move between projects.
3. If a terminal tab is already attached to that session, select it.
   Otherwise open a tab and `attach` to the existing session. Never call
   `createSession` for a notification. Key the route by `session_id`, since
   tab ids are the app's own.
4. If `findSession` returns `nil`, the terminal has ended. Open the
   `project_id` project and say so.
5. If the server can't be reached, stay on its screen with the usual
   connection error, keep retrying, and open the pane once connected, until
   the user navigates away.
6. Once the pane is on screen, `acknowledgeActivity(eventIds: [eventId])`.
   This clears the event on every client. Also remove delivered
   notifications for that event or session.

```swift
func open(_ target: PushTarget, on connection: Connection) async throws {
    guard let session = try await SDK.run({ try connection.findSession(sessionId: target.sessionId) }) else {
        showProject(target.projectId, notice: "This terminal has ended.")
        return
    }
    let tab = tabs.first { $0.sessionId == session.id }
        ?? openTab(try await SDK.run { try connection.attach(sessionId: session.id, columns: columns, rows: rows) },
                   projectId: session.projectId)
    select(tab)
    try await SDK.run { try connection.acknowledgeActivity(eventIds: [target.eventId]) }
}
```

## Git and files

`git(projectId:)` returns the project's `GitRepository`, and `files(projectId:)`
its `ProjectFiles`. Getting them doesn't talk to the server; their methods do.
Together they do what the desktop does with a project's repository and folder.

```swift
let git = try connection.git(projectId: project.id)
let status = try git.status(includePullRequest: true)
let staged = status.files.filter { $0.file.staged != nil }
let changed = status.files.filter { $0.file.unstaged != nil }
if let file = changed.first?.file {
    show(try git.diff(path: file.path, staged: false, lineLimit: 20_000))
}

let files = try connection.files(projectId: project.id)
let logo = try files.readBytes(path: "assets/logo.png")   // Data
_ = try files.writeText(path: "notes.md", text: text)
```

```kotlin
val git = connection.git(project.id)
val status = git.status(true)
val staged = status.files.filter { it.file.staged != null }
val changed = status.files.filter { it.file.unstaged != null }
changed.firstOrNull()?.let { show(git.diff(it.file.path, false, 20_000u)) }

val files = connection.files(project.id)
val logo = files.readBytes("assets/logo.png")   // ByteArray
files.writeText("notes.md", text)
```

| Area | `GitRepository` methods |
| --- | --- |
| Reading | `summary`, `status`, `changes`, `branches`, `remoteBranches`, `info`, `log` |
| Diffs | `diff`, `rawDiff`, `branchDiff`, `changesPreview` |
| Changes | `stage`, `unstage`, `discard`, `commit`, `commitAll`, `initRepository` |
| Branches and commits | `switchBranch`, `createBranch`, `deleteBranch`, `deleteRemoteBranch`, `checkoutCommit`, `cherryPick`, `revert`, `createTag` |
| Remote | `push`, `pull`, `publishBranch`, `switchToBase` |
| Worktrees | `worktrees`, `createWorktree`, `registerWorktree`, `checkoutPullRequestWorktree`, `hideWorktree`, `unhideWorktree`, `inspectWorktreeRemoval`, `removeWorktree` |
| Pull requests | `pullRequest`, `pullRequestNumber`, `pullRequests`, `pullRequestDiff`, `createPullRequest`, `mergePullRequest`, `closePullRequest`, `checkoutPullRequest`, `updatePullRequestBranch` |
| Events | `watch` |

| Area | `ProjectFiles` methods |
| --- | --- |
| Reading | `list`, `stat`, `readText`, `readBytes` |
| Changes | `writeText`, `writeBytes`, `createDirectory`, `rename`, `moveFiles`, `deleteFiles` |
| Events | `watch`, `unwatch` |

- Run these off the main thread on a queue of their own. A push or pull can
  take minutes, and keystrokes shouldn't wait behind it.
- Each changed file appears once. `file.staged` is the change the next commit
  takes, and `file.unstaged` is the rest, including untracked and conflicted
  files. A file changed in both places shows in both lists. `GitSummary`
  counts the way Git does, so a conflicted file counts as both staged and
  unstaged. To number the lists, count `status.files`.
- A diff stops at its `lineLimit`, or at 1 MiB, and sets `truncated`. A
  `binary` diff has no rows.
- File paths are relative to the project's folder, and `""` is the folder
  itself. Git's file paths are relative to the repository's root, which is the
  same unless the project is a folder inside a repository. Directories, such as
  a worktree's, are absolute paths on the computer.
- `readText` reads UTF-8 text. `readBytes` and `writeBytes` handle any file,
  such as an image. Reads and writes are limited to 5 MiB, and writes replace
  the file but don't create its folder. `createDirectory` and `moveFiles`
  number a name that's taken, and `rename` fails instead. `deleteFiles` moves
  files to the computer's Trash.
- `createWorktree` adds a worktree project under the project, named after the
  branch. `base` creates the branch from a ref such as `HEAD`; `nil` checks
  out an existing branch. Without a `directory`, the worktree goes next to the
  project's folder as `<project>-<branch>`, with slashes turned into dashes; the
  desktop's worktree location setting is not used. The call fails when that
  folder is taken. On a worktree project, the calls that list and add worktrees
  act on its parent.
- `hideWorktree()` and `unhideWorktree()` act on a worktree's own project, for
  every app connected to that computer. `catalogChanged` follows. Other
  projects are refused with `Server`, and so is unhiding a worktree whose
  folder is gone.
- To remove a worktree, call `inspectWorktreeRemoval()` on its project, confirm
  with the user, and warn when `dirty`. Then `removeWorktree(expected:)`
  deletes the folder and the project and ends its terminals.
- Pull requests use the `gh` command on the computer, which must be signed in
  to GitHub.
- `GitRepository.watch` follows one repository per connection; a new watch
  replaces it. A folder without a repository needs a new watch after
  `initRepository`. `ProjectFiles.watch` follows up to 32 projects until
  `unwatch`. Watches end with the connection.
- An older Muxy on the computer fails `readBytes`, `writeBytes`,
  `hideWorktree`, and `unhideWorktree` with `Unsupported`, never marks a diff
  `binary`, and reports a taken worktree folder in the system's words.
- Ids and paths are strings, so names that aren't UTF-8 can't be used. The SDK
  chooses the ids of operations and of new worktree projects.

## Reconnecting

- Connect when the app comes to the foreground, and disconnect when it goes to
  the background.
- After `serverRestarting`, show "Reconnecting…" and try again a second or two
  later.
- After an unexpected `disconnected` while the app is in the foreground, retry
  with backoff: 1 s, 2 s, 5 s, then every 10 s.
- Stop retrying on `Unauthorized`, `IdentityMismatch`, `InvalidCredential`, and
  `IncompatibleVersion`. Only the user can fix those.
- Over SSH, open a new exec channel for each attempt.
- After reconnecting, attach again to the sessions the user had open, watch
  again, and read projects, sessions, activity, and what you show from Git and
  files again.

## Errors

The generated error descriptions aren't meant for users, so write your own text
for each case.

| Case | When | Tell the user | Retry |
| --- | --- | --- | --- |
| `InvalidLink` | The text isn't a Muxy pairing link | "This isn't a Muxy pairing code." | No |
| `InvalidCredential` | The saved credential is damaged | "Pair this phone again." | No |
| `Unreachable(reason)` | No address answered. The computer may be asleep or on another network, mobile access may be off, or a firewall or a declined local network permission blocked it. Over SSH, the bridge didn't start | "Can't reach *serverName*. Check that it's awake and on the same network or VPN." Over SSH, show `reason` | Yes |
| `IdentityMismatch` | A server with a different certificate answered | "This computer's identity changed. Pair again." | No |
| `Unauthorized` | The phone was revoked, or while pairing, the code expired, was used, or was replaced | "This phone isn't paired anymore." or "Show a new code on your computer." | No |
| `IncompatibleVersion` | The app's SDK and the server share no protocol version | "Update Muxy on your phone or computer." | No |
| `Unsupported` | The server is older than the SDK and can't do this, or newer and answered in a form the SDK can't read | "Update Muxy on your phone and computer to use this." | No |
| `Timeout` | The server didn't answer in time | "Muxy isn't responding." | Yes |
| `Disconnected` | The connection closed during the call | Reconnect | Yes |
| `Server(reason)` | The server refused the request; `reason` is readable text | Show `reason` | Depends |

```swift
do {
    connection = try await SDK.run { try Connection.connect(credential: credential, listener: events) }
} catch MobileError.Unreachable(let reason) {
    showOffline(detail: reason)
} catch MobileError.Unauthorized, MobileError.IdentityMismatch, MobileError.InvalidCredential {
    askToPairAgain()
} catch MobileError.IncompatibleVersion {
    askToUpdate()
} catch {
    showRetry(error)
}
```

```kotlin
try {
    connection = withContext(sdk) { Connection.connect(credential, events) }
} catch (error: MobileException) {
    when (error) {
        is MobileException.Unreachable -> showOffline(error.reason)
        is MobileException.Unauthorized,
        is MobileException.IdentityMismatch,
        is MobileException.InvalidCredential -> askToPairAgain()
        is MobileException.IncompatibleVersion -> askToUpdate()
        else -> showRetry(error)
    }
}
```

## Limits

| What | Value |
| --- | --- |
| Default port | 7419, which the user can change |
| Network | Paired: IPv4, on the local network, through a VPN, or at an address added to the pairing code. Over SSH: wherever the app's SSH client reaches |
| Pairing code | Single use, 5 minutes, replaced by a newer code |
| `registerPush` | Answers within 20 s; `pending` if the relay is slow |
| Addresses in a pairing code | Up to 8 |
| Paired devices per computer | 64 |
| Device name | Up to 64 bytes |
| Connect timeout | 4 s to connect per IP address tried, then 4 s for TLS; over SSH, 15 s for the bridge to start |
| Input per call | 1 MiB |
| Upload | 100 MiB per file |
| Scrollback page | 1–500 rows |
| File read or write | 5 MiB |

## Security

- A paired phone can do anything a terminal on that computer can. Treat the
  token like a password, and consider an app lock such as Face ID before
  connecting.
- The SDK talks only to a server whose certificate matches the pairing code,
  so another machine can't pose as the computer.
- Phones can't turn mobile access on or off, pair or revoke devices, stop the
  server, change server settings, or run extension commands. Those stay on the
  computer.
- Revoking a phone in the desktop's Settings → Devices closes its connection and invalidates
  its token at once.
- Over SSH, the app acts as the SSH user, so the limits above for paired
  phones don't apply. Never weaken your SSH layer's host-key checks.
- Push keys decrypt that server's notifications. Keep them as safe as the
  credentials, and never log a key, a token, or a decrypted payload.
- The desktop withdraws a pairing code that was shown but not copied once its
  Devices page leaves the screen. A copied link stays valid until it is used or
  expires. The CLI withdraws its code when `muxy mobile pair` exits.

## Testing against a server

Run a server on a Mac from the same Muxy commit as the SDK. In the desktop
app, use Settings → Devices; **Copy Link** copies the pairing link for pasting
into a simulator. Without the desktop app, use the CLI:

```sh
cargo build -p muxy-server -p muxy-cli
target/debug/muxy mobile enable          # listen on 7419; add --port 7500 to change it
target/debug/muxy mobile pair            # prints the QR code and link, then waits for the phone
target/debug/muxy mobile                 # status and paired devices
target/debug/muxy mobile revoke 3f2a     # revoke a device by the start of its id
target/debug/muxy mobile disable
```

- The first time, macOS asks whether `muxy-server` may accept incoming
  connections. Allow it.
- The iOS Simulator and the Android Emulator reach the Mac through the LAN
  address in the pairing link.
- For SSH, use any computer with Muxy installed and an SSH login. From a Mac,
  `muxy --host you@computer project list` checks that the bridge works there.
- `cargo test -p muxy-mobile` tests the SDK's own conversions. The server's
  tests cover pairing, push registration, and the payload format.
- To test push notifications against a relay on this computer, start the
  server with `MUXY_PUSH_RELAY=http://localhost:8000`, the relay's origin.
  Plain `http://` works only for this computer; anything else needs `https://`.
  Stop a server that is already running first, since it reads the variable
  when it starts.

## Not in this version

- Search
- Mouse drags and inline images
- Push notifications over SSH
- Finding computers automatically; pairing always starts from the QR code
- IPv6
